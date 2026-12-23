//! Linux: a v4l2loopback device and a PipeWire camera, because no app reads both and no single one reaches all apps.

mod pipewire;
mod setup;
mod v4l2;

use crate::{Camera, Error, Format, Frame};

struct Outputs {
    device: Option<v4l2::Device>,
    node: Option<pipewire::Node>,
    /// Why one of the two is missing.
    problem: Option<Error>,
}

pub fn open(name: &str, format: Format) -> Result<Box<dyn Camera>, Error> {
    let device = v4l2::open(name, format);
    let node = pipewire::Node::open(name, format);
    match (device, node) {
        // The device matters more: most apps read only that.
        (Err(e), Err(_)) => Err(e),
        (device, node) => {
            let problem = device.as_ref().err().or(node.as_ref().err()).cloned();
            Ok(Box::new(Outputs { device: device.ok(), node: node.ok(), problem }))
        }
    }
}

impl Camera for Outputs {
    fn write(&mut self, frame: &Frame) -> Result<(), Error> {
        if let Some(Err(e)) = self.device.as_mut().map(|device| device.write(frame)) {
            self.device = None;
            self.problem = Some(e);
        }
        if let Some(Err(e)) = self.node.as_mut().map(|node| node.write(frame)) {
            self.node = None;
            self.problem.get_or_insert(e);
        }
        match (&self.device, &self.node, &self.problem) {
            (None, None, Some(e)) => Err(e.clone()),
            _ => Ok(()),
        }
    }

    fn in_use(&mut self) -> bool {
        // Both always run: the device empties its event queue.
        let device = self.device.as_mut().is_some_and(v4l2::Device::in_use);
        device | self.node.as_ref().is_some_and(pipewire::Node::in_use)
    }

    fn problem(&self) -> Option<&Error> {
        self.problem.as_ref()
    }
}
