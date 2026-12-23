//! Which GPU decoders really work here. A decoder that opens proves nothing:
//! some give green pictures, hold frames back, hang or crash. So each one
//! decodes a short clip in a child process, and the pixels and the time are checked.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant, UNIX_EPOCH};
use std::{env, fs};

use ffmpeg_next::frame::Video;
use lenny_proto::message::Codec;
use lenny_proto::video::{Header, Kind};
use serde::{Deserialize, Serialize};

use crate::decode::{Api, Decoder};
use crate::engine::Shared;
use crate::store::write_private;

const ARGUMENT: &str = "--lenny-test-decoder";
/// Windows can take this long for the first use of a driver.
const CHILD_TIME: Duration = Duration::from_secs(30);
/// Ready for 60 fps with time for the rest. Old GPUs do HEVC half in software.
const SLOW_MS: f32 = 12.;

/// The program can start itself as the child, because it calls [`decoder_test`].
static CHILD: AtomicBool = AtomicBool::new(false);

/// The GPU decoders that passed, best first. The CPU comes after them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tested {
    pub h264: Vec<Api>,
    pub hevc: Vec<Api>,
    /// One line per decoder, for a bug report.
    pub report: Vec<String>,
    /// Drivers and versions. Others need a new test.
    pub system: String,
}

impl Tested {
    pub fn of(&self, codec: Codec) -> &[Api] {
        match codec {
            Codec::H264 => &self.h264,
            Codec::Hevc => &self.hevc,
        }
    }
}

/// Call this first in `main`. The engine starts the program again to test a
/// decoder where a crash does no harm; in that process this does not return.
pub fn decoder_test() {
    CHILD.store(true, SeqCst);
    let mut args = env::args().skip(1);
    if args.next().as_deref() == Some(ARGUMENT) {
        let api = args.next().and_then(|a| serde_json::from_str(&a).ok());
        let result = api.map(|api| [Codec::H264, Codec::Hevc].map(|codec| run_clip(api, codec)));
        println!("{}", serde_json::to_string(&result).unwrap_or_default());
        std::process::exit(0);
    }
}

/// Milliseconds per frame, or what is wrong.
type Outcome = Result<f32, String>;

/// Tests what this system has, or reads the result of the last time.
pub fn test(shared: &Shared, dir: &Path) -> Tested {
    let file = dir.join("decoders.json");
    let system = system();
    let old = fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Tested>(&b).ok());
    if let Some(old) = old.filter(|t| t.system == system) {
        return old;
    }
    let mut tested = Tested { system, ..Tested::default() };
    let mut certain = true;
    for api in Api::here() {
        let [h264, hevc] = if CHILD.load(SeqCst) {
            in_child(shared, *api).unwrap_or_else(|e| {
                certain = false;
                [Err(e.clone()), Err(e)]
            })
        } else {
            [Codec::H264, Codec::Hevc].map(|codec| run_clip(*api, codec))
        };
        if shared.stopping() {
            return tested;
        }
        let word = |o: &Outcome| match o {
            Ok(ms) => format!("{ms:.1} ms"),
            Err(e) => e.clone(),
        };
        tested.report.push(format!("{}: H.264 {}, HEVC {}", api.label(), word(&h264), word(&hevc)));
        let good = |o: &Outcome| o.as_ref().is_ok_and(|ms| *ms <= SLOW_MS);
        if good(&h264) {
            tested.h264.push(*api);
        }
        if good(&hevc) {
            tested.hevc.push(*api);
        }
        if good(&h264) && good(&hevc) {
            // Also keeps away from VA-API on top of NVDEC, which can hang.
            break;
        }
    }
    if certain
        && let Err(e) = serde_json::to_vec_pretty(&tested).map_err(Into::into).and_then(|b| write_private(&file, &b))
    {
        log::warn!("the result of the decoder test is not kept: {e}");
    }
    tested
}

fn in_child(shared: &Shared, api: Api) -> Result<[Outcome; 2], String> {
    let failed = |e: std::io::Error| format!("the test did not start: {e}");
    let mut command = Command::new(env::current_exe().map_err(failed)?);
    command.arg(ARGUMENT).arg(serde_json::to_string(&api).unwrap_or_default());
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    no_window(&mut command);
    let mut child = command.spawn().map_err(failed)?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < CHILD_TIME && !shared.stopping() => shared.sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the test hangs".into());
            }
        }
    };
    let mut answer = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut answer);
    }
    serde_json::from_str::<Option<_>>(&answer).ok().flatten().ok_or(format!("the test crashed, {status}"))
}

/// A console program flashes a window on Windows otherwise.
pub fn no_window(command: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000);
    #[cfg(not(windows))]
    let _ = command;
}

/// Ten frames of 1920x1080, one keyframe. Each quarter has its own colour, and
/// each frame is 4 steps lighter than the one before.
fn run_clip(api: Api, codec: Codec) -> Outcome {
    let mut clip: &[u8] = match codec {
        Codec::H264 => include_bytes!("../assets/h264.clip"),
        Codec::Hevc => include_bytes!("../assets/hevc.clip"),
    };
    let mut decoder = Decoder::only(api, codec).ok_or("not here")?;
    let (mut seq, mut start) = (0, Instant::now());
    while let Some((len, rest)) = clip.split_first_chunk::<4>() {
        let (data, rest) = rest.split_at(u32::from_le_bytes(*len) as usize);
        clip = rest;
        if seq == 2 {
            // The first ones start the hardware.
            start = Instant::now();
        }
        let len = data.len() as u32;
        let h = Header { len, kind: Kind::Frame, key: seq == 0, mirror: false, rotation: 0, codec, seq, pts_us: 0 };
        let frame = decoder.decode(&h, data).map_err(|e| e.to_string())?.ok_or("holds frames back")?;
        check(&frame, seq as u8)?;
        seq += 1;
    }
    Ok(start.elapsed().as_secs_f32() * 1000. / (seq - 2) as f32)
}

fn check(frame: &Video, n: u8) -> Result<(), String> {
    const QUARTERS: [[u8; 3]; 4] = [[60, 90, 200], [120, 200, 90], [180, 60, 128], [90, 128, 60]];
    if (frame.width(), frame.height(), frame.format()) != (1920, 1080, ffmpeg_next::format::Pixel::NV12) {
        return Err(format!("gives {:?} {}x{}", frame.format(), frame.width(), frame.height()));
    }
    for (i, [y, u, v]) in QUARTERS.into_iter().enumerate() {
        let (cx, cy) = (480 + i % 2 * 960, 270 + i / 2 * 540);
        let uv = cy / 2 * frame.stride(1) + cx;
        let got = [frame.data(0)[cy * frame.stride(0) + cx], frame.data(1)[uv], frame.data(1)[uv + 1]];
        let want = [y + 4 * n, u, v];
        if got.iter().zip(want).any(|(a, b)| a.abs_diff(b) > 3) {
            return Err(format!("wrong colours in frame {n}: {got:?}, not {want:?}"));
        }
    }
    Ok(())
}

/// Changes when a driver, a GPU, Lenny or FFmpeg does.
fn system() -> String {
    let text = |path: &str| fs::read_to_string(path).unwrap_or_default().trim().to_owned();
    // Installing a driver touches these folders.
    let folders = [
        "/usr/lib/dri",
        "/usr/lib64/dri",
        "/usr/lib/x86_64-linux-gnu/dri",
        "/usr/lib/aarch64-linux-gnu/dri",
        "C:/Windows/System32/DriverStore/FileRepository",
    ];
    let mut parts = vec![
        env!("CARGO_PKG_VERSION").into(),
        ffmpeg_next::codec::version().to_string(),
        text("/proc/sys/kernel/osrelease"),
        text("/sys/module/nvidia/version"),
    ];
    parts.extend((0..4).map(|n| text(&format!("/sys/class/drm/card{n}/device/device"))));
    parts.extend(folders.map(|folder| {
        let time = fs::metadata(folder).and_then(|m| m.modified()).ok();
        time.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(String::new(), |t| t.as_secs().to_string())
    }));
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clips_are_what_the_check_expects() {
        for codec in [Codec::H264, Codec::Hevc] {
            // On the CPU, turned into the format a GPU gives.
            let mut clip: &[u8] = match codec {
                Codec::H264 => include_bytes!("../assets/h264.clip"),
                Codec::Hevc => include_bytes!("../assets/hevc.clip"),
            };
            let mut decoder = Decoder::new(&Tested::default());
            let mut n = 0;
            while let Some((len, rest)) = clip.split_first_chunk::<4>() {
                let (data, rest) = rest.split_at(u32::from_le_bytes(*len) as usize);
                clip = rest;
                let h = Header {
                    len: 0,
                    kind: Kind::Frame,
                    key: n == 0,
                    mirror: false,
                    rotation: 0,
                    codec,
                    seq: 0,
                    pts_us: 0,
                };
                let from = decoder.decode(&h, &[], data).unwrap().expect("one in, one out");
                let mut nv12 = Video::new(ffmpeg_next::format::Pixel::NV12, 1920, 1080);
                for y in 0..1080 {
                    let (a, b) = (y * nv12.stride(0), y * from.stride(0));
                    nv12.data_mut(0)[a..a + 1920].copy_from_slice(&from.data(0)[b..b + 1920]);
                }
                for y in 0..540 {
                    for x in 0..960 {
                        let at = y * nv12.stride(1) + x * 2;
                        nv12.data_mut(1)[at] = from.data(1)[y * from.stride(1) + x];
                        nv12.data_mut(1)[at + 1] = from.data(2)[y * from.stride(2) + x];
                    }
                }
                check(&nv12, n).unwrap();
                assert!(check(&nv12, n + 1).is_err(), "an old frame is seen");
                n += 1;
            }
            assert_eq!(n, 10);
        }
    }
}
