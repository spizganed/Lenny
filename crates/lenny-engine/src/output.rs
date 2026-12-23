//! The one place that opens the system camera.

use lenny_camera::{Camera, Error, Format, Frame};

/// The name other apps show.
const NAME: &str = "Lenny";

pub fn open(format: Format) -> Result<Box<dyn Camera>, Error> {
    // Becomes `lenny_camera::open(NAME, format)` when that exists.
    log::warn!("no system camera in this build, {NAME} {format:?} goes nowhere");
    Ok(Box::new(Null { frames: 0 }))
}

struct Null {
    frames: u64,
}

impl Camera for Null {
    fn write(&mut self, _: &Frame) -> Result<(), Error> {
        self.frames += 1;
        Ok(())
    }

    fn in_use(&mut self) -> bool {
        false
    }
}

impl Drop for Null {
    fn drop(&mut self) {
        log::info!("the null camera got {} frames", self.frames);
    }
}
