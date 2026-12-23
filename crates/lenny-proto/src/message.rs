//! Control messages: JSON objects with the type in `t`.
//!
//! A message that does not decode (unknown type, missing field, wrong value)
//! is ignored, never fatal. Unknown fields are skipped.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Message {
    // Phone to PC.
    Hello(Hello),
    /// First and only message on the video connection.
    Video {
        session: String,
    },
    Caps(Caps),
    State(State),
    Status(Status),
    Phone(Phone),
    Notice {
        code: String,
        text: String,
    },
    /// `t1` from the ping, `t2` the phone's clock. Microseconds.
    Pong {
        t1: i64,
        t2: i64,
    },

    // PC to phone.
    /// The user has to allow this phone on the PC.
    Pending,
    Welcome(Welcome),
    Set(Set),
    Keyframe,
    Ping {
        t1: i64,
    },
    Stats(Stats),

    // Both ways.
    Bye {
        reason: ByeReason,
    },
}

impl Message {
    pub fn decode(json: &[u8]) -> Option<Self> {
        serde_json::from_slice(json).ok()
    }

    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("messages have string keys only")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub proto: u32,
    /// Random per install.
    pub id: String,
    pub name: String,
    pub app: String,
    /// From the QR code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// From the `welcome` of the first pairing with this PC.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    pub proto: u32,
    pub name: String,
    /// Ties the video connection to this one.
    pub session: String,
    /// Codecs this PC can decode, best first.
    pub codecs: Vec<Codec>,
    /// Only after a new pairing. The phone keeps it for the next connect.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ByeReason {
    /// The app closes. The phone connects again.
    Closing,
    /// The user disconnected. The phone does not connect again.
    User,
    Version,
    Denied,
    /// The token of the QR code is used or too old.
    Expired,
    /// Another phone is live.
    Busy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    Hevc,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Caps {
    pub lenses: Vec<Lens>,
    pub codecs: Vec<Codec>,
}

/// One lens and all it can do. An absent range means: no such control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lens {
    pub id: String,
    pub label: String,
    pub facing: Facing,
    pub modes: Vec<Mode>,
    /// Relative to this lens: 1.0 is the lens as it is.
    pub zoom: Range,
    pub pan: bool,
    pub torch: bool,
    pub tap_focus: bool,
    /// Manual focus in diopters: 0 is infinity, max is the closest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ev: Option<Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iso: Option<Range>,
    /// Microseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shutter: Option<Range>,
    /// Manual white balance in kelvin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kelvin: Option<Range>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facing {
    Back,
    Front,
    External,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
}

/// The whole camera state. The phone owns it; both UIs draw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// `req` of the last `set` from this PC that is in this state.
    pub ack: u32,
    pub lens: String,
    pub mode: Mode,
    pub codec: Codec,
    pub kbps: u32,
    pub zoom: f64,
    /// Centre of the visible part, 0 to 1 over the room to move. 0.5 is the middle.
    pub pan: Point,
    pub focus: Focus,
    pub exposure: Exposure,
    pub wb: WhiteBalance,
    pub torch: bool,
    pub mirror: bool,
    /// Extra clockwise turn by the user: 0, 90, 180, 270.
    pub rotate: u32,
}

/// Points are in the upright picture, 0 to 1 from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "m", rename_all = "snake_case")]
pub enum Focus {
    Auto,
    /// Focus here once and hold.
    Point {
        x: f64,
        y: f64,
    },
    Manual {
        diopters: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "m", rename_all = "snake_case")]
pub enum Exposure {
    Auto { ev: f64, lock: bool },
    Manual { iso: u32, shutter: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "m", rename_all = "snake_case")]
pub enum WhiteBalance {
    Auto { lock: bool },
    Manual { kelvin: u32 },
}

/// A change to the state: only the fields that change.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub req: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lens: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<Codec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kbps: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pan: Option<Point>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exposure: Option<Exposure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wb: Option<WhiteBalance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torch: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate: Option<u32>,
}

/// Anything but live: the PC shows the reason in place of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Status {
    Live,
    /// Another app has the camera.
    CameraBusy,
    CameraFailed,
    TooHot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phone {
    pub battery: u32,
    pub charging: bool,
    /// Android thermal status, 0 (none) to 6 (shutdown).
    pub thermal: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub fps: f64,
    pub kbps: u32,
    pub latency_ms: u32,
}
