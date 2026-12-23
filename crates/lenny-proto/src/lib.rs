//! Lenny wire protocol 2. The spec is `docs/protocol.md`; the Kotlin side is
//! `android/app/src/main/kotlin/com/spizganed/lenny/proto`. Both are tested
//! against `protocol/vectors/`.

pub mod clock;
pub mod control;
pub mod link;
pub mod message;
pub mod video;

/// Both sides must have the same number. New optional fields and new message
/// types do not change it.
pub const PROTOCOL: u32 = 2;
/// TCP for the stream, UDP for discovery.
pub const PORT: u16 = 47474;
/// Discovery probe, sent by the phone.
pub const PROBE: &[u8] = b"LENNY?2";
