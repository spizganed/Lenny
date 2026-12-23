//! The video connection: read a packet, decode it, keep only the newest picture.

use std::sync::Arc;
use std::time::{Duration, Instant};

use lenny_proto::video::{self, Header, Kind};

use crate::Link;
use crate::decode::Decoder;
use crate::engine::Shared;
use crate::server::Session;
use crate::stage::Shot;
use crate::tls::{Reader, lock};

/// The phone sends a keyframe after a gap by itself. Ask when it does not.
const KEYFRAME_WAIT: Duration = Duration::from_millis(300);
const KEYFRAME_AGAIN: Duration = Duration::from_secs(1);

/// What came in. The counters start again with each [`Stats::take`].
#[derive(Default)]
pub struct Stats {
    pub frames: u32,
    pub bytes: u64,
    /// The sum over `frames`.
    pub delay_us: u64,
    /// `seq` of the last frame here, and how old it was in ms.
    pub last: Option<(u32, u32)>,
    pub size: (u32, u32),
    pub decoder: &'static str,
    ask_at: Option<Instant>,
}

impl Stats {
    pub fn take(&mut self) -> Self {
        let rest =
            Self { last: self.last, size: self.size, decoder: self.decoder, ask_at: self.ask_at, ..Self::default() };
        std::mem::replace(self, rest)
    }

    pub fn ask_keyframe(&mut self, now: Instant) -> bool {
        let ask = self.ask_at.is_some_and(|t| t <= now);
        if ask {
            self.ask_at = Some(now + KEYFRAME_AGAIN);
        }
        ask
    }
}

/// Lets a frame through only if everything it refers to went through.
#[derive(Default)]
struct Gate {
    next: Option<u32>,
}

impl Gate {
    fn pass(&mut self, h: &Header) -> bool {
        let pass = h.key || self.next == Some(h.seq);
        self.next = pass.then(|| h.seq.wrapping_add(1));
        pass
    }

    /// After a decoder error.
    fn shut(&mut self) {
        self.next = None;
    }
}

pub fn receive(shared: &Shared, session: &Arc<Session>, mut reader: Reader) {
    let _ = session.video.set(reader.conn.clone());
    // A phone without a picture (camera busy) is silent here. The control
    // connection sees when the link is dead and closes this one.
    if session.closed.load(std::sync::atomic::Ordering::SeqCst) || reader.patience(None).is_err() {
        return;
    }
    let mut decoder = Decoder::new(&shared.decoders());
    log::info!("{session} video connection open");
    let (mut gate, mut config, mut data) = (Gate::default(), vec![], vec![]);
    loop {
        let h = match video::read(&mut reader, &mut data) {
            Ok(h) => h,
            Err(e) => {
                log::info!("{session} video connection ended: {e}");
                break;
            }
        };
        if h.kind == Kind::Config {
            config.clone_from(&data);
            continue;
        }
        let pass = gate.pass(&h);
        {
            let mut stats = lock(&session.stats);
            stats.bytes += (video::HEADER_LEN + data.len()) as u64;
            stats.ask_at = if pass { None } else { stats.ask_at.or(Some(Instant::now() + KEYFRAME_WAIT)) };
        }
        let result = if pass { decoder.decode(&h, &config, &data) } else { Ok(None) };
        // After the decoder, so that a slow computer makes the phone send less.
        let age_ms = session.age_us(h.pts_us).map_or(0, |us| (us / 1000).min(60_000) as u32);
        lock(&session.stats).last = Some((h.seq, age_ms));
        let frame = match result {
            Ok(Some(frame)) => frame,
            Ok(None) => continue,
            Err(e) => {
                log::warn!("{session} {} did not decode frame {}: {e}", decoder.label(), h.seq);
                gate.shut();
                lock(&session.stats).ask_at = Some(Instant::now());
                continue;
            }
        };
        let age = frame.pts().and_then(|pts| session.age_us(pts)).unwrap_or(0);
        let shot = Shot { frame, rotation: h.rotation, mirror: h.mirror, at: Instant::now() };
        let (size, label) = (shot.upright(), decoder.label());
        let changed = {
            let mut stats = lock(&session.stats);
            stats.frames += 1;
            stats.delay_us += age.min(60_000_000) as u64;
            let changed = (stats.size, stats.decoder) != (size, label);
            (stats.size, stats.decoder) = (size, label);
            changed
        };
        if changed {
            let format = shot.frame.format();
            log::info!(
                "{session} picture {}x{} upright, decoder {label}, {format:?}, {} ms old",
                size.0,
                size.1,
                age / 1000
            );
            shared.with(|i| {
                if i.is_live(session)
                    && let Link::Live(live) = &mut i.snap.link
                {
                    live.size = size;
                    live.decoder = label.into();
                }
            });
        }
        if !session.closed.load(std::sync::atomic::Ordering::SeqCst) {
            shared.stage.change(|s| s.shot = Some(Arc::new(shot)));
        }
    }
    // One is of no use without the other. The phone starts both again.
    session.close();
}

#[cfg(test)]
mod tests {
    use lenny_proto::message::Codec;

    use super::*;

    fn frame(seq: u32, key: bool) -> Header {
        Header { len: 0, kind: Kind::Frame, key, mirror: false, rotation: 0, codec: Codec::H264, seq, pts_us: 0 }
    }

    #[test]
    fn nothing_after_a_gap_until_a_keyframe() {
        let mut g = Gate::default();
        let mut pass = |seq, key| g.pass(&frame(seq, key));
        assert!(!pass(5, false), "starts with a keyframe");
        assert!(pass(u32::MAX - 1, true));
        assert!(pass(u32::MAX, false));
        assert!(pass(0, false), "seq wraps");
        assert!(!pass(2, false));
        assert!(!pass(3, false), "in order again, but the reference is gone");
        assert!(pass(9, true));
        assert!(pass(10, false));
        g.shut();
        assert!(!g.pass(&frame(11, false)));
    }

    #[test]
    fn keyframe_is_asked_once_a_second() {
        let t = Instant::now();
        let mut s = Stats { ask_at: Some(t + KEYFRAME_WAIT), ..Stats::default() };
        assert!(!s.ask_keyframe(t));
        assert!(s.ask_keyframe(t + KEYFRAME_WAIT));
        assert!(!s.ask_keyframe(t + KEYFRAME_WAIT * 2));
        assert!(s.take().ask_at.is_some() && s.ask_keyframe(t + KEYFRAME_WAIT + KEYFRAME_AGAIN));
    }
}
