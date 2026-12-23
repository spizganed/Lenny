//! The camera with the name Lenny that other apps see.

mod frame;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
/// The memory that the app shares with the camera DLL. Only `lenny-camera-win` needs it.
#[doc(hidden)]
pub mod shared;

#[cfg(windows)]
pub use platform::remove;
#[cfg(windows)]
#[doc(hidden)]
pub use platform::{connect, user};

/// Size and rate stay the same while the camera is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
}

/// One NV12 frame, BT.709 limited range, of the size in [`Format`].
pub struct Frame<'a> {
    pub y: &'a [u8],
    pub y_stride: usize,
    pub uv: &'a [u8],
    pub uv_stride: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The system lacks something. `fix` is a command to run with admin rights.
    Missing {
        why: String,
        fix: Option<Vec<String>>,
    },
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Missing { why, .. } | Self::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

pub trait Camera: Send {
    /// Never waits for the apps that read.
    fn write(&mut self, frame: &Frame) -> Result<(), Error>;
    /// An app has the camera open.
    fn in_use(&mut self) -> bool;
    /// The camera works, but some apps cannot see it, for this reason.
    fn problem(&self) -> Option<&Error> {
        None
    }
}

/// Opens the camera, and creates it if it does not exist. Can take a few seconds.
/// Apps see the camera from now on, also before the first frame.
pub fn open(name: &str, format: Format) -> Result<Box<dyn Camera>, Error> {
    // The name goes into a file of modprobe and into the 32 bytes of the Linux driver.
    let plain = |c: char| c.is_ascii_alphanumeric() || " -_".contains(c);
    if name.trim() != name || name.is_empty() || name.len() > 31 || !name.chars().all(plain) {
        return Err(Error::Failed(format!("{name:?} cannot be the name of a camera")));
    }
    let Format { w, h, fps } = format;
    if !(2..=8192).contains(&w)
        || !(2..=8192).contains(&h)
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
        || !(1..=240).contains(&fps)
    {
        return Err(Error::Failed(format!("A camera cannot have the format {w}x{h} at {fps}")));
    }
    platform::open(name, format)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_names_and_formats_are_refused() {
        let good = Format { w: 1280, h: 720, fps: 30 };
        for name in ["", " Lenny", "Len\"ny", "a\nb", &"x".repeat(32)] {
            assert!(matches!(open(name, good), Err(Error::Failed(_))), "{name:?}");
        }
        for (w, h, fps) in [(0, 720, 30), (1281, 720, 30), (1280, 720, 0), (100_000, 720, 30)] {
            assert!(matches!(open("Lenny", Format { w, h, fps }), Err(Error::Failed(_))));
        }
    }
}
