//! Framing of the control connection: `u32` little-endian length, then JSON.

use crate::message::Message;

pub const MAX_LEN: usize = 256 * 1024;

pub fn frame(message: &Message) -> Vec<u8> {
    let json = message.encode();
    let mut out = Vec::with_capacity(4 + json.len());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out
}

/// The peer does not speak this protocol. Close the connection.
#[derive(Debug, PartialEq, Eq)]
pub struct TooLong;

/// Collects bytes as they come and gives out whole messages.
#[derive(Default)]
pub struct Decoder {
    buf: Vec<u8>,
}

impl Decoder {
    pub fn feed(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next known message, or `None` until more bytes come.
    pub fn next_message(&mut self) -> Result<Option<Message>, TooLong> {
        loop {
            let Some(head) = self.buf.first_chunk::<4>() else {
                return Ok(None);
            };
            let len = u32::from_le_bytes(*head) as usize;
            if len > MAX_LEN {
                return Err(TooLong);
            }
            if self.buf.len() < 4 + len {
                return Ok(None);
            }
            let message = Message::decode(&self.buf[4..4 + len]);
            self.buf.drain(..4 + len);
            if message.is_some() {
                return Ok(message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_by_byte_and_unknown_types_skipped() {
        let mut wire = Vec::new();
        let unknown = br#"{"t":"from_the_future","x":1}"#;
        wire.extend_from_slice(&(unknown.len() as u32).to_le_bytes());
        wire.extend_from_slice(unknown);
        wire.extend_from_slice(&frame(&Message::Ping { t1: 7 }));
        wire.extend_from_slice(&frame(&Message::Keyframe));

        let (mut d, mut got) = (Decoder::default(), Vec::new());
        for b in wire {
            d.feed(&[b]);
            while let Some(m) = d.next_message().unwrap() {
                got.push(m);
            }
        }
        assert_eq!(got, [Message::Ping { t1: 7 }, Message::Keyframe]);
    }

    #[test]
    fn too_long_is_an_error_before_the_body_comes() {
        let mut d = Decoder::default();
        d.feed(&(MAX_LEN as u32 + 1).to_le_bytes());
        assert_eq!(d.next_message(), Err(TooLong));
    }
}
