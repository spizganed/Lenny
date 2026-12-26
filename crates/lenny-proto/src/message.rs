//! Control messages: JSON objects with the type in `t`.
//!
//! A message that does not decode (unknown type, missing field, wrong value)
//! is ignored, never fatal. Unknown fields are skipped.

use std::collections::BTreeMap;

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
    /// `t1` from the ping, `t2` the phone's clock (`System.nanoTime() / 1000`,
    /// the clock of the frame times too).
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
    /// Every 100 ms while frames come: the last frame here, and how old it was
    /// when it was decoded.
    /// The phone sets its bitrate by this.
    Got {
        seq: u32,
        delay_ms: u32,
    },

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
    /// Over a cable that this PC sees as a network: USB tethering.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub usb: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    pub proto: u32,
    pub name: String,
    pub app: String,
    /// Ties the video connection to this one.
    pub session: String,
    /// Codecs this PC can decode, best first. A newer one is skipped.
    #[serde(deserialize_with = "known")]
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
    /// Another phone is live. The same phone replaces its old connection.
    Busy,
    /// A newer reason. The phone connects again.
    #[serde(other)]
    Unknown,
}

fn known<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Codec>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(all.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    Hevc,
}

/// What matters more. The phone picks size, rate, codec and bitrate for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Fast,
    Balanced,
    Best,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Caps {
    pub cameras: Vec<Camera>,
}

/// One side of the phone, or a lens that cannot join a zoom range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub id: String,
    pub label: String,
    pub facing: Facing,
    /// Zoom values worth a button: the lenses, as 0.6, 1, 2.
    pub stops: Vec<f64>,
    pub zoom: Range,
    /// The zoomed part can move.
    pub pan: bool,
    pub tap_focus: bool,
    pub modes: Vec<Mode>,
    pub controls: Vec<Control>,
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

/// Anything the phone can set. The PC draws an id it does not know from the
/// kind and the label, so a new phone app works with an old PC app.
///
/// Known ids: `ev` (stops), `iso`, `shutter` (microseconds), `focus`
/// (diopters, 0 is far), `white` (choice), `kelvin`, `torch`, `stabilize`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub id: String,
    pub label: String,
    /// The phone can set it by itself.
    pub auto: bool,
    #[serde(flatten)]
    pub kind: Kind,
}

/// Every value is a number: on is 1, a choice is its place in the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    /// `log`: equal steps multiply, as for ISO.
    Range {
        min: f64,
        max: f64,
        step: f64,
        log: bool,
    },
    Choice {
        options: Vec<String>,
    },
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Value {
    pub auto: bool,
    /// Also on Auto: what the camera uses now, where the phone knows it.
    pub value: f64,
}

/// The whole camera state. The phone owns it; both UIs draw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// `req` of the last `set` from this PC that is in this state.
    pub ack: u32,
    pub camera: String,
    /// Absent: the user picked a mode by hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    pub mode: Mode,
    pub codec: Codec,
    pub kbps: u32,
    pub zoom: f64,
    /// Centre of the visible part, 0 to 1 over the room to move. 0.5 is the middle.
    pub pan: Point,
    /// Focus is held here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<Point>,
    pub controls: BTreeMap<String, Value>,
    /// Controls that do nothing in this mode. The PC greys them out.
    pub off: Vec<String>,
    pub mirror: bool,
    /// Extra clockwise turn by the user: 0, 90, 180, 270.
    pub rotate: u32,
    /// The picture does not turn with the phone.
    pub lock_turn: bool,
    /// The camera is off on purpose. The PC shows a card, with the cat when `cat` is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cat: bool,
}

/// In the upright picture, 0 to 1 from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A change to the state: only the fields that change.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub req: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pan: Option<Point>,
    /// Focus here once and hold. `focus` back on Auto lets go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<Point>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub controls: BTreeMap<String, Value>,
    /// Every control back to Auto, before the other fields.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reset: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_turn: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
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
