//! The v4l2loopback device: finds or adds it, writes frames, sees readers.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::setup;
use crate::{Error, Format, Frame, frame};

const YUYV: u32 = u32::from_le_bytes(*b"YUYV");
const NV12: u32 = u32::from_le_bytes(*b"NV12");
const OUTPUT: u32 = 2;

#[repr(C)]
#[derive(Default)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

/// `v4l2_format` with its `v4l2_pix_format`.
#[repr(C)]
struct PixFormat {
    kind: u32,
    _pad: u32,
    w: u32,
    h: u32,
    pixels: u32,
    field: u32,
    stride: u32,
    size: u32,
    colorspace: u32,
    private: u32,
    flags: u32,
    encoding: u32,
    range: u32,
    transfer: u32,
    rest: [u32; 38],
}

#[repr(C)]
struct Param {
    kind: u32,
    capability: u32,
    mode: u32,
    numerator: u32,
    denominator: u32,
    rest: [u32; 46],
}

#[repr(C)]
struct Subscription {
    kind: u32,
    id: u32,
    flags: u32,
    reserved: [u32; 5],
}

#[repr(C)]
struct Event {
    kind: u32,
    _pad: u32,
    value: u32,
    data: [u32; 15],
    rest: [u64; 8],
}

/// `v4l2_loopback_config`
#[repr(C)]
#[derive(Default)]
struct NewDevice {
    number: i32,
    unused: i32,
    label: [u8; 32],
    /// Limits of the size, buffers, openers, debug. 0 is the default of the driver.
    limits: [u32; 7],
    all_caps: i32,
}

const READ: u32 = 2;
const WRITE: u32 = 1;

/// Request code of an ioctl for the type `T`.
const fn code<T>(direction: u32, magic: u8, number: u32) -> u32 {
    direction << 30 | (size_of::<T>() as u32) << 16 | (magic as u32) << 8 | number
}

const QUERYCAP: u32 = code::<Capability>(READ, b'V', 0);
const S_FMT: u32 = code::<PixFormat>(READ | WRITE, b'V', 5);
const S_PARM: u32 = code::<Param>(READ | WRITE, b'V', 22);
const DQEVENT: u32 = code::<Event>(READ, b'V', 89);
const SUBSCRIBE_EVENT: u32 = code::<Subscription>(WRITE, b'V', 90);
const CTL_ADD: u32 = code::<NewDevice>(WRITE, b'~', 1);
/// Versions 0.13 and 0.14 know only this number.
const CTL_ADD_OLD: u32 = 0x4C80;

/// The event of the driver that tells whether an app reads.
const CLIENT_USAGE: u32 = 0x0800_0000 + 0x08E0_0000 + 1;
const SEND_INITIAL: u32 = 1;

// The values of the kernel headers. A wrong size would make the kernel write past the struct.
const _: () = {
    assert!(QUERYCAP == 0x8068_5600);
    assert!(S_FMT == 0xC0D0_5605);
    assert!(S_PARM == 0xC0CC_5616);
    assert!(DQEVENT == 0x8088_5659);
    assert!(SUBSCRIBE_EVENT == 0x4020_565A);
    assert!(CTL_ADD == 0x4048_7E01);
};

fn ioctl<T>(file: &File, request: u32, value: &mut T) -> io::Result<i32> {
    // SAFETY: all requests here carry the size of `T`, checked above, and the kernel does not keep the pointer.
    let result = unsafe { libc::ioctl(file.as_raw_fd(), request as _, value as *mut T) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

pub struct Device {
    file: File,
    format: Format,
    /// What the device has. It differs from `format` if an app held the device when Lenny came.
    w: u32,
    h: u32,
    pixels: u32,
    /// The picture for the device.
    out: Vec<u8>,
    /// Between the two, if the size differs.
    scaled: Vec<u8>,
    readers: Readers,
}

enum Readers {
    /// The driver sends events.
    Events { reading: bool },
    /// Driver before 0.13.2: look which processes have the device open.
    Scan { path: PathBuf, next: Instant, reading: bool },
}

pub fn open(name: &str, format: Format) -> Result<Device, Error> {
    let paths = find(Path::new("/sys/class/video4linux"), name);
    let paths = if paths.is_empty() { vec![add(name)?] } else { paths };
    let mut result = Err(Error::Failed(format!("There is no camera device with the name {name}")));
    for path in paths {
        result = Device::open(&path, name, format);
        if result.is_ok() {
            break;
        }
    }
    result
}

/// Devices with exactly this label. Whether they belong to v4l2loopback is checked after opening.
fn find(class: &Path, name: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(class) else { return Vec::new() };
    let mut found: Vec<_> = entries
        .flatten()
        .filter(|entry| fs::read_to_string(entry.path().join("name")).is_ok_and(|label| label.trim_end() == name))
        .map(|entry| Path::new("/dev").join(entry.file_name()))
        .collect();
    found.sort();
    found
}

/// Adds a device, or tells what the system lacks.
fn add(name: &str) -> Result<PathBuf, Error> {
    let control = match OpenOptions::new().read(true).write(true).open("/dev/v4l2loopback") {
        Ok(control) => control,
        Err(e) => return Err(setup::diagnose(&setup::Facts::collect(e.kind()), name)),
    };
    let mut new = NewDevice { number: -1, unused: -1, ..Default::default() };
    new.label[..name.len()].copy_from_slice(name.as_bytes());
    let number = ioctl(&control, CTL_ADD, &mut new)
        .or_else(|_| ioctl(&control, CTL_ADD_OLD, &mut new))
        .map_err(|e| Error::Failed(format!("The v4l2loopback driver did not add a camera: {e}")))?;
    let path = PathBuf::from(format!("/dev/video{number}"));
    // udev gives us the rights to the new device a moment later.
    let end = Instant::now() + Duration::from_secs(2);
    while options().open(&path).is_err() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(path)
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true).custom_flags(libc::O_NONBLOCK);
    options
}

/// What to say if the device with our label does not work.
fn failed(path: &Path, step: &str, e: &io::Error) -> Error {
    match e.raw_os_error() {
        Some(libc::EACCES | libc::EPERM) => setup::no_rights(path),
        // Without a writer the device refuses nobody, so the writer is there or the driver still thinks so.
        Some(libc::EBUSY | libc::EINVAL) => Error::Failed(format!(
            "Another program writes to the camera {}, maybe a second Lenny or OBS. Close it and try again",
            path.display()
        )),
        _ => Error::Failed(format!("The camera {} does not work: {step}: {e}", path.display())),
    }
}

impl Device {
    fn open(path: &Path, name: &str, format: Format) -> Result<Self, Error> {
        let failed = |step| move |e| failed(path, step, &e);
        let file = options().open(path).map_err(failed("open"))?;
        let mut caps = Capability::default();
        ioctl(&file, QUERYCAP, &mut caps).map_err(failed("query"))?;
        if text(&caps.driver) != "v4l2 loopback" || text(&caps.card) != name {
            return Err(Error::Failed(format!("{} belongs to another program", path.display())));
        }
        let mut pix = PixFormat {
            kind: OUTPUT,
            _pad: 0,
            w: format.w,
            h: format.h,
            // Every camera app knows YUYV. NV12 is not proven with Zoom and Discord.
            pixels: YUYV,
            field: 1,
            stride: 0,
            size: 0,
            colorspace: 3,
            private: 0xFEED_CAFE,
            flags: 0,
            encoding: 2,
            range: 2,
            transfer: 1,
            rest: [0; 38],
        };
        ioctl(&file, S_FMT, &mut pix).map_err(failed("format"))?;
        // The driver answers with the old format while an app holds the device.
        let (w, h, pixels) = (pix.w, pix.h, pix.pixels);
        if !matches!(pixels, YUYV | NV12) || w < 2 || h < 2 || !w.is_multiple_of(2) || !h.is_multiple_of(2) {
            return Err(Error::Failed(format!(
                "An app holds the camera {} in a format that Lenny cannot write. Close the apps that use the camera",
                path.display()
            )));
        }
        let rate = Param { kind: OUTPUT, capability: 0, mode: 0, numerator: 1, denominator: format.fps, rest: [0; 46] };
        // Only for information: the rate comes from the times at which Lenny writes.
        let _ = ioctl(&file, S_PARM, &mut { rate });
        let mut events = Subscription { kind: CLIENT_USAGE, id: 0, flags: SEND_INITIAL, reserved: [0; 5] };
        let readers = match ioctl(&file, SUBSCRIBE_EVENT, &mut events) {
            Ok(_) => Readers::Events { reading: false },
            Err(_) => Readers::Scan { path: path.into(), next: Instant::now(), reading: false },
        };
        let pixels_count = w as usize * h as usize;
        let size = if pixels == YUYV { pixels_count * 2 } else { pixels_count * 3 / 2 };
        let mut device = Self { file, format, w, h, pixels, out: vec![0; size], scaled: Vec::new(), readers };
        // Apps list the device as a camera only after the first frame. More than one, because a reader sees old
        // memory in the buffers that were never written.
        let (stride, h) = (format.w as usize, format.h as usize);
        let (y, uv) = (vec![16; stride * h], vec![128; stride * h / 2]);
        for _ in 0..8 {
            device.write(&Frame { y: &y, y_stride: stride, uv: &uv, uv_stride: stride })?;
        }
        Ok(device)
    }

    pub fn write(&mut self, frame: &Frame) -> Result<(), Error> {
        frame.check(self.format.w, self.format.h)?;
        let (from, to) = ((self.format.w, self.format.h), (self.w, self.h));
        let luma = self.w as usize * self.h as usize;
        if self.pixels == NV12 {
            let (y, uv) = self.out.split_at_mut(luma);
            frame::fit(frame, from, to, y, uv);
        } else if from == to {
            frame::yuyv(frame, self.w, &mut self.out);
        } else {
            self.scaled.resize(luma * 3 / 2, 0);
            let (y, uv) = self.scaled.split_at_mut(luma);
            frame::fit(frame, from, to, y, uv);
            let stride = self.w as usize;
            frame::yuyv(&Frame { y, y_stride: stride, uv, uv_stride: stride }, self.w, &mut self.out);
        }
        // The driver overwrites the oldest buffer and never waits for a reader.
        match self.file.write(&self.out) {
            Ok(_) => Ok(()),
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => Ok(()),
            Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {
                Err(Error::Failed("Another program writes to the camera of Lenny. Close it and try again".into()))
            }
            Err(e) => Err(Error::Failed(format!("The camera stopped: {e}"))),
        }
    }

    pub fn in_use(&mut self) -> bool {
        match &mut self.readers {
            Readers::Events { reading } => {
                let mut event = Event { kind: 0, _pad: 0, value: 0, data: [0; 15], rest: [0; 8] };
                while ioctl(&self.file, DQEVENT, &mut event).is_ok() {
                    if event.kind == CLIENT_USAGE {
                        *reading = event.value != 0;
                    }
                }
                *reading
            }
            Readers::Scan { path, next, reading } => {
                if Instant::now() >= *next {
                    *next = Instant::now() + Duration::from_secs(1);
                    *reading = held_by_others(path);
                }
                *reading
            }
        }
    }
}

/// Sees only processes of the same user, which is where the camera apps are.
fn held_by_others(path: &Path) -> bool {
    let me = std::process::id().to_string();
    let Ok(processes) = fs::read_dir("/proc") else { return false };
    processes
        .flatten()
        .filter(|process| process.file_name().to_str().is_some_and(|pid| pid != me && pid.parse::<u32>().is_ok()))
        .filter_map(|process| fs::read_dir(process.path().join("fd")).ok())
        .flat_map(|files| files.flatten())
        .any(|file| fs::read_link(file.path()).is_ok_and(|target| target == path))
}

fn text(bytes: &[u8]) -> &str {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    str::from_utf8(&bytes[..end]).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_label_matches() {
        let class = std::env::temp_dir().join(format!("lenny-labels-{}", std::process::id()));
        for (node, label) in
            [("video7", "Lenny\n"), ("video2", "Lenny\n"), ("video0", "Lenny 2\n"), ("video1", "OBS Virtual Camera\n")]
        {
            fs::create_dir_all(class.join(node)).unwrap();
            fs::write(class.join(node).join("name"), label).unwrap();
        }
        let found = find(&class, "Lenny");
        let none = find(&class, "lenny");
        fs::remove_dir_all(&class).unwrap();
        assert_eq!(found, [Path::new("/dev/video2"), Path::new("/dev/video7")]);
        assert!(none.is_empty());
        assert!(find(&class, "Lenny").is_empty());
    }

    #[test]
    fn errors_of_the_device() {
        let error = |code| failed(Path::new("/dev/video9"), "format", &io::Error::from_raw_os_error(code));
        assert!(matches!(error(libc::EACCES), Error::Missing { fix: Some(_), .. }));
        assert!(error(libc::EBUSY).to_string().contains("Another program"));
        assert!(error(libc::ENODEV).to_string().contains("/dev/video9"));
    }

    /// Needs a v4l2loopback device with the label Lenny that nobody uses, and `v4l2-ctl`.
    #[test]
    #[ignore = "needs a real device"]
    fn a_reader_gets_the_frames() {
        let format = Format { w: 1280, h: 720, fps: 30 };
        let mut device = open("Lenny", format).unwrap();
        let path = find(Path::new("/sys/class/video4linux"), "Lenny").remove(0);
        assert!(!device.in_use());

        let dump = std::env::temp_dir().join(format!("lenny-dump-{}", std::process::id()));
        let mut reader = std::process::Command::new("v4l2-ctl")
            .args(["--stream-mmap", "--stream-count=20", "-d"])
            .arg(&path)
            .arg(format!("--stream-to={}", dump.display()))
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let (y, uv) = (vec![90; 1280 * 720], vec![60; 1280 * 360]);
        let mut seen = false;
        while reader.try_wait().unwrap().is_none() {
            device.write(&Frame { y: &y, y_stride: 1280, uv: &uv, uv_stride: 1280 }).unwrap();
            seen |= device.in_use();
            std::thread::sleep(Duration::from_millis(33));
        }
        let picture = fs::read(&dump).unwrap();
        fs::remove_file(&dump).unwrap();
        assert!(seen, "the reader was not seen");
        assert!(!device.in_use(), "the reader is gone");
        assert_eq!(picture.len(), 20 * 1280 * 720 * 2);
        assert_eq!(picture[picture.len() - 4..], [90, 60, 90, 60]);
    }
}
