//! Everything Lenny does on a computer besides drawing: finding and pairing
//! phones, receiving and decoding video, feeding the system camera.
//!
//! A UI reads [`Engine::snapshot`] after each wake and sends [`Command`]s.
//! Nothing here blocks the caller.

mod adb;
mod decode;
mod engine;
mod net;
mod output;
mod pair;
mod picture;
mod probe;
mod server;
mod stage;
mod store;
#[cfg(test)]
mod tests;
mod tls;
mod video;

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use lenny_proto::message::{
    ByeReason, Camera, Caps, Codec, Control, Facing, Kind, Mode, Phone, Point, Quality, Range, Set, State, Status,
    Value,
};

pub struct Config {
    /// Certificate, paired phones.
    pub data_dir: PathBuf,
    /// The name phones show for this computer.
    pub name: String,
    pub app_version: String,
    pub port: u16,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub link: Link,
    /// For the QR code. Renewed before its token expires.
    pub pair_uri: String,
    pub addresses: Vec<IpAddr>,
    pub port: u16,
    pub usb: Usb,
    pub known: Vec<Known>,
    /// The system camera other apps see.
    pub camera: CameraStatus,
    pub output: Output,
    pub crop: Crop,
    /// Something the user should read, as "Port 47474 is in use".
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Link {
    #[default]
    Waiting,
    /// A new phone asks. Answer with `Allow` or `Deny`.
    Asking {
        name: String,
    },
    Connecting {
        name: String,
    },
    /// Was live, comes back by itself.
    Lost {
        name: String,
    },
    Live(Box<Live>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Live {
    pub name: String,
    pub usb: bool,
    pub caps: Caps,
    pub state: State,
    pub status: Status,
    pub phone: Option<Phone>,
    /// Size of the upright picture.
    pub size: (u32, u32),
    pub fps: f32,
    pub kbps: u32,
    /// From the sensor to a decoded picture.
    pub delay_ms: u32,
    /// As "NVDEC" or "CPU".
    pub decoder: String,
    /// The last notice of the phone.
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Usb {
    #[default]
    Nothing,
    NoAdb,
    /// The phone shows "Allow USB debugging?".
    Unauthorized,
    Ready {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum CameraStatus {
    #[default]
    Off,
    Ready,
    /// An app has it open.
    InUse,
    /// With what the user can do about it.
    Missing {
        why: String,
        /// Argument lists of a command that fixes it, run with admin rights.
        fix: Option<Vec<String>>,
    },
}

/// The picture other apps get. Its size stays the same when the phone turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    pub fit: Fit,
}

impl Default for Output {
    fn default() -> Self {
        Self { w: 1920, h: 1080, fps: 30, fit: Fit::Bars }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    /// The whole picture with bars.
    Bars,
    /// No bars, the edges are cut.
    Fill,
}

/// The part of the upright picture that other apps get, 0 to 1 from the top
/// left. The computer cuts it, so it works with every phone. The engine glides
/// from one crop to the next in about 300 ms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Default for Crop {
    fn default() -> Self {
        Self { x: 0., y: 0., w: 1., h: 1. }
    }
}

/// Pixel art over the picture that other apps get, as the cat. It never leaves the picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Sprite {
    /// The middle of its lower edge, 0 to 1 from the top left of the part others see.
    pub x: f64,
    pub y: f64,
    /// Size of one of its pixels, in heights of that part.
    pub cell: f64,
    /// Pixels in a row.
    pub columns: usize,
    /// Red, green, blue. `None`: the camera shows through.
    pub cells: Vec<Option<[u8; 3]>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Allow,
    Deny,
    Disconnect,
    /// `req` is filled in by the engine.
    Set(Set),
    Forget(String),
    Output(Output),
    Crop(Crop),
    /// All of them, the last one on top. Empty: only the camera.
    Sprites(Vec<Sprite>),
    /// Size of the preview on screen in pixels. `None` stops all preview work.
    Preview(Option<(u32, u32)>),
    /// Look for the system camera again, after a fix.
    CheckCamera,
}

/// One preview picture, upright, without the crop, already scaled to fit the asked size.
pub struct Picture {
    pub w: u32,
    pub h: u32,
    /// Tightly packed, opaque.
    pub bgra: Vec<u8>,
    /// Counts up, to see a new one.
    pub n: u64,
}

static BGRA_POOL: std::sync::Mutex<Vec<Vec<u8>>> = std::sync::Mutex::new(Vec::new());

/// Reuses a preview buffer from the pool so 60 fps preview does not page-fault every frame.
pub(crate) fn take_bgra(len: usize) -> Vec<u8> {
    if let Ok(mut pool) = BGRA_POOL.lock()
        && let Some(i) = pool.iter().position(|b| b.capacity() >= len)
    {
        let mut buf = pool.swap_remove(i);
        buf.resize(len, 0);
        return buf;
    }
    vec![0; len]
}

impl Drop for Picture {
    fn drop(&mut self) {
        let buf = std::mem::take(&mut self.bgra);
        if buf.capacity() > 0
            && let Ok(mut pool) = BGRA_POOL.lock()
            && pool.len() < 3
        {
            pool.push(buf);
        }
    }
}

pub trait Engine: Send + Sync {
    fn snapshot(&self) -> Arc<Snapshot>;
    /// The newest picture. Older ones are gone.
    fn picture(&self) -> Option<Arc<Picture>>;
    fn send(&self, command: Command);
    /// Names and values for a bug report. Nothing private: no names of phones,
    /// no addresses, no keys.
    fn facts(&self) -> Vec<(String, String)> {
        vec![]
    }
}

/// Called from engine threads when the snapshot or the picture changed.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub use probe::decoder_test;

/// Starts the engine. It stops when the last `Arc` is dropped: a live phone
/// gets `bye` and connects again later.
///
/// This never fails. What goes wrong is in [`Snapshot::problem`].
pub fn start(config: Config, wake: Wake) -> Arc<dyn Engine> {
    engine::start(config, wake, engine::Parts::default())
}
