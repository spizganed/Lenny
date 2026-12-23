//! The camera with the name Lenny that other apps see.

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

pub trait Camera: Send {
    /// Never waits for the apps that read.
    fn write(&mut self, frame: &Frame) -> Result<(), Error>;
    /// An app has the camera open.
    fn in_use(&mut self) -> bool;
}
