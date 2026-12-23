//! The video connection: a 20-byte header, then the encoder's bytes.
//!
//! ```text
//! 0   u32  length of the data after the header
//! 4   u8   kind      0 config (parameter sets), 1 frame
//! 5   u8   flags     bit 0 keyframe, bit 1 mirror
//! 6   u8   rotation  quarter turns clockwise to upright
//! 7   u8   codec     0 H.264, 1 HEVC
//! 8   u32  seq       +1 per encoded frame, sent or dropped, wraps
//! 12  i64  capture time, microseconds of the phone clock (`pong.t2`)
//! ```
//!
//! A config goes before every keyframe. A gap in `seq` means a missing
//! reference: decode nothing until the next keyframe.

use std::io::{self, Read};

use crate::message::Codec;

pub const HEADER_LEN: usize = 20;
pub const MAX_LEN: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Config,
    Frame,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub len: u32,
    pub kind: Kind,
    pub key: bool,
    pub mirror: bool,
    pub rotation: u8,
    pub codec: Codec,
    pub seq: u32,
    pub pts_us: i64,
}

impl Header {
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0; HEADER_LEN];
        b[..4].copy_from_slice(&self.len.to_le_bytes());
        b[4] = (self.kind == Kind::Frame) as u8;
        b[5] = self.key as u8 | (self.mirror as u8) << 1;
        b[6] = self.rotation;
        b[7] = (self.codec == Codec::Hevc) as u8;
        b[8..12].copy_from_slice(&self.seq.to_le_bytes());
        b[12..].copy_from_slice(&self.pts_us.to_le_bytes());
        b
    }

    /// `None`: not a valid header. The stream is lost, close the connection.
    pub fn decode(b: &[u8; HEADER_LEN]) -> Option<Self> {
        let [l0, l1, l2, l3, kind, flags, rotation, codec, s0, s1, s2, s3, pts @ ..] = *b;
        let len = u32::from_le_bytes([l0, l1, l2, l3]);
        (len as usize <= MAX_LEN && rotation < 4).then_some(())?;
        Some(Self {
            len,
            kind: match kind {
                0 => Kind::Config,
                1 => Kind::Frame,
                _ => return None,
            },
            key: flags & 1 != 0,
            mirror: flags & 2 != 0,
            rotation,
            codec: match codec {
                0 => Codec::H264,
                1 => Codec::Hevc,
                _ => return None,
            },
            seq: u32::from_le_bytes([s0, s1, s2, s3]),
            pts_us: i64::from_le_bytes(pts),
        })
    }
}

/// Reads one packet. `data` is reused between calls.
pub fn read(from: &mut impl Read, data: &mut Vec<u8>) -> io::Result<Header> {
    let mut head = [0; HEADER_LEN];
    from.read_exact(&mut head)?;
    let header = Header::decode(&head).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad video header"))?;
    data.resize(header.len as usize, 0);
    from.read_exact(data)?;
    Ok(header)
}
