//! The same files are read by `VectorsTest.kt` on the phone side.

use lenny_proto::link::Link;
use lenny_proto::message::{Codec, Message};
use lenny_proto::video::{self, Header, Kind};
use serde_json::Value;

fn vectors(name: &str) -> Vec<Value> {
    let path = format!("{}/../../protocol/vectors/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn decode(v: &Value) -> Option<Message> {
    Message::decode(v.to_string().as_bytes())
}

#[test]
fn messages_come_back_the_same() {
    for v in vectors("messages") {
        let message = decode(&v).unwrap_or_else(|| panic!("does not decode: {v}"));
        assert_eq!(serde_json::from_slice::<Value>(&message.encode()).unwrap(), v);
    }
}

#[test]
fn bad_messages_are_ignored() {
    for v in vectors("ignored") {
        assert_eq!(decode(&v), None, "{v}");
    }
}

#[test]
fn unknown_fields_are_skipped() {
    for v in vectors("extra_fields") {
        let message = decode(&v["got"]);
        assert!(message.is_some(), "{v}");
        assert_eq!(message, decode(&v["same_as"]));
    }
}

#[test]
fn video_headers() {
    for v in vectors("video") {
        let hex = v["hex"].as_str().unwrap();
        let bytes: Vec<u8> =
            (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let bytes: [u8; video::HEADER_LEN] = bytes.try_into().unwrap();
        let header = Header {
            len: v["len"].as_u64().unwrap() as u32,
            kind: if v["kind"] == "frame" { Kind::Frame } else { Kind::Config },
            key: v["key"] == true,
            mirror: v["mirror"] == true,
            rotation: v["rotation"].as_u64().unwrap() as u8,
            codec: if v["codec"] == "hevc" { Codec::Hevc } else { Codec::H264 },
            seq: v["seq"].as_u64().unwrap() as u32,
            pts_us: v["pts_us"].as_i64().unwrap(),
        };
        assert_eq!(Header::decode(&bytes), Some(header));
        assert_eq!(header.encode(), bytes);
    }
}

#[test]
fn bad_video_headers_are_refused() {
    let good = Header::decode(&[0; video::HEADER_LEN]).unwrap().encode();
    for (at, value) in [(3, 1), (4, 2), (6, 4), (7, 2)] {
        let mut bad = good;
        bad[at] = value;
        assert_eq!(Header::decode(&bad), None, "byte {at}");
    }
    assert!(video::read(&mut &good[..10], &mut Vec::new()).is_err());
}

#[test]
fn links() {
    for v in vectors("links") {
        let hosts: Vec<_> =
            v["hosts"].as_array().unwrap().iter().map(|h| h.as_str().unwrap().parse().unwrap()).collect();
        let link = Link {
            hosts: &hosts,
            port: v["port"].as_u64().unwrap() as u16,
            token: v["token"].as_str(),
            fingerprint: v["fingerprint"].as_str().unwrap(),
            name: v["name"].as_str().unwrap(),
        };
        assert_eq!(link.to_uri(), v["link"].as_str().unwrap());
    }
}
