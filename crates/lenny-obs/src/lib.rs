//! An OBS source with the name Lenny. It shows the picture of the phone in its own size, straight from the memory of
//! `lenny-frames`. Without a phone or without Lenny it is empty.
//!
//! OBS must live on whatever happens here: no panic leaves this library, and nothing waits longer than [`WAIT`].

#![cfg(any(target_os = "linux", windows))]

mod obs;

use std::ffi::{CStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use lenny_frames::{Picture, Reader, fresh, now};

/// Between two signs of life for Lenny. Also the longest time to remove the source.
const WAIT: Duration = Duration::from_millis(250);

struct Lenny {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// Where the pictures go.
struct Output {
    source: *mut obs::Source,
    /// All that stays the same.
    frame: obs::Frame,
}

// SAFETY: OBS lets any thread output video, and the source lives until `destroy` has joined the thread.
unsafe impl Send for Output {}

impl Output {
    fn new(source: *mut obs::Source) -> Self {
        let mut frame = obs::Frame {
            data: [std::ptr::null(); 8],
            linesize: [0; 8],
            width: 0,
            height: 0,
            timestamp: 0,
            format: obs::FORMAT_NV12,
            range: obs::RANGE_LIMITED,
            color_matrix: [0.; 16],
            color_range_min: [0.; 3],
            color_range_max: [0.; 3],
            flip: false,
            flags: 0,
            trc: 0,
        };
        let (matrix, min, max) = (&mut frame.color_matrix, &mut frame.color_range_min, &mut frame.color_range_max);
        // SAFETY: the arrays have the sizes that OBS asks for: 16, 3 and 3. The source is alive.
        unsafe {
            obs::video_format_get_parameters(
                obs::COLOUR_709,
                obs::RANGE_LIMITED,
                matrix.as_mut_ptr(),
                min.as_mut_ptr(),
                max.as_mut_ptr(),
            );
            // The newest picture at once, without a queue.
            obs::obs_source_set_async_unbuffered(source, true);
        }
        Self { source, frame }
    }

    fn show(&mut self, picture: &Picture) {
        let (y, uv) = picture.planes();
        self.frame.data[..2].copy_from_slice(&[y.as_ptr(), uv.as_ptr()]);
        self.frame.linesize[..2].fill(picture.w);
        (self.frame.width, self.frame.height, self.frame.timestamp) = (picture.w, picture.h, picture.time);
        // SAFETY: the planes have `h` and `h / 2` rows of `w` bytes. OBS copies them before it returns.
        unsafe { obs::obs_source_output_video2(self.source, &self.frame) };
    }

    fn clear(&self) {
        // SAFETY: OBS takes null for "no picture".
        unsafe { obs::obs_source_output_video2(self.source, std::ptr::null()) };
    }
}

fn run(output: &mut Output, reader: &mut Reader, stop: &AtomicBool) {
    let mut picture = Picture::default();
    let mut shown = None;
    while !stop.load(Relaxed) {
        if reader.next(&mut picture, WAIT) && fresh(picture.time, now()) {
            output.show(&picture);
            shown = Some(picture.time);
        } else if shown.is_some_and(|time| !fresh(time, now())) {
            output.clear();
            shown = None;
        }
    }
}

fn start(source: *mut obs::Source) -> std::io::Result<Lenny> {
    let mut reader = Reader::new()?;
    let mut output = Output::new(source);
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let work = move || {
        if catch_unwind(AssertUnwindSafe(|| run(&mut output, &mut reader, &stopped))).is_err() {
            output.clear();
        }
    };
    Ok(Lenny { stop, thread: thread::Builder::new().name("lenny".into()).spawn(work)? })
}

fn log(level: i32, text: &str) {
    let text = format!("[lenny] {text}\0");
    // SAFETY: both texts end with a zero, and the format takes one text.
    unsafe { obs::blog(level, c"%s".as_ptr(), text.as_ptr()) };
}

/// Runs something that OBS called. A panic must not go up into OBS.
fn guard<T>(otherwise: T, work: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(otherwise)
}

const NAME: &CStr = c"Lenny";

extern "C" fn get_name(_: *mut c_void) -> *const c_char {
    NAME.as_ptr()
}

extern "C" fn create(_settings: *mut c_void, source: *mut obs::Source) -> *mut c_void {
    guard(null_mut(), || match start(source) {
        Ok(lenny) => Box::into_raw(Box::new(lenny)).cast(),
        Err(e) => {
            log(obs::LOG_WARNING, &format!("no memory to share with Lenny: {e}"));
            null_mut()
        }
    })
}

extern "C" fn destroy(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    guard((), || {
        // SAFETY: `create` made it, and OBS destroys a source once.
        let lenny = unsafe { Box::from_raw(data.cast::<Lenny>()) };
        lenny.stop.store(true, Relaxed);
        let _ = lenny.thread.join();
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_module_load() -> bool {
    let info = obs::SourceInfo {
        id: c"lenny_source".as_ptr(),
        kind: obs::INPUT,
        flags: obs::ASYNC_VIDEO | obs::DO_NOT_DUPLICATE | obs::DONT_SHOW_PROPERTIES,
        get_name,
        create,
        destroy,
        other: [0; 31],
        icon: obs::ICON_CAMERA,
    };
    // SAFETY: OBS copies the struct. The texts and functions stay as long as the library.
    unsafe { obs::obs_register_source_s(&info, size_of::<obs::SourceInfo>()) };
    guard((), || log(obs::LOG_INFO, concat!("version ", env!("CARGO_PKG_VERSION"))));
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_module_set_pointer(_module: *mut c_void) {}

/// The oldest libobs that has all of this. OBS refuses plugins that are newer than itself.
#[unsafe(no_mangle)]
pub extern "C" fn obs_module_ver() -> u32 {
    30 << 24
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_module_name() -> *const c_char {
    NAME.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn obs_module_description() -> *const c_char {
    c"The phone as a camera, straight from the Lenny app".as_ptr()
}
