//! The one place that opens the system camera.

use lenny_camera::{Camera, Error, Format};

pub fn open(format: Format) -> Result<Box<dyn Camera>, Error> {
    // The name other apps show.
    lenny_camera::open("Lenny", format)
}
