//! Phones: the connections, who may come in, the control messages.

use std::io;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use lenny_proto::PROTOCOL;
use lenny_proto::clock::Clock;
use lenny_proto::control::MAX_LEN;
use lenny_proto::message::{ByeReason, Caps, Codec, Hello, Message, Phone, Set, State, Status, Welcome};
use rustls::ServerConnection;

use crate::engine::{Inner, Phase, Shared};
use crate::pair::{self, Verdict};
use crate::tls::{Conn, DEAD, Reader, lock, read_message};
use crate::video::{self, Stats};
use crate::{Link, Live};

/// For the TLS handshake and the first message together.
const HELLO_TIME: Duration = Duration::from_secs(5);
/// A `hello` is a few hundred bytes.
const HELLO_MAX: usize = 16 * 1024;
const MAX_HALF_OPEN: usize = 8;
const ASK_TIME: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_millis(50);

/// Counts connections that have not shown who they are.
#[derive(Default)]
pub struct HalfOpen(Arc<AtomicUsize>);

struct Place(Arc<AtomicUsize>);

impl HalfOpen {
    fn enter(&self) -> Option<Place> {
        let place = Place(self.0.clone());
        (place.0.fetch_add(1, SeqCst) < MAX_HALF_OPEN).then_some(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

pub fn listen(shared: &Arc<Shared>, listener: &TcpListener) {
    while !shared.stopping() {
        let Ok((tcp, from)) = listener.accept() else {
            // Out of file handles, or a peer that left at once.
            shared.sleep(Duration::from_millis(50));
            continue;
        };
        if shared.stopping() {
            return;
        }
        let Some(place) = shared.half_open.enter() else { continue };
        let shared = shared.clone();
        let _ = thread::Builder::new().name("phone".into()).spawn(move || {
            if let Err(e) = first_message(&shared, tcp, from.ip(), place) {
                // A phone near by looks every 3 seconds if Lenny is there. That must not fill the log.
                let level = if e.kind() == io::ErrorKind::UnexpectedEof { log::Level::Debug } else { log::Level::Info };
                log::log!(level, "a connection over {} ended early: {e}", way(from.ip()));
            }
        });
    }
}

fn first_message(shared: &Arc<Shared>, tcp: TcpStream, from: IpAddr, place: Place) -> io::Result<()> {
    let tls = ServerConnection::new(shared.identity.tls.clone()).map_err(io::Error::other)?;
    let conn = Arc::new(Conn::new(tcp, tls)?);
    let mut reader = Reader::new(conn, Instant::now() + HELLO_TIME);
    match read_message(&mut reader, HELLO_MAX)? {
        Some(Message::Hello(hello)) => greet(shared, reader, tidy(hello)?, from, place),
        Some(Message::Video { session }) => {
            let live = shared.with(|i| match &i.phase {
                Phase::Live(s) if pair::same(&s.key, &session) && !s.has_video.swap(true, SeqCst) => Some(s.clone()),
                _ => None,
            });
            drop(place);
            if let Some(session) = live {
                video::receive(shared, &session, reader);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// For the log, which must not have addresses.
fn way(from: IpAddr) -> &'static str {
    if from.is_loopback() { "USB" } else { "the network" }
}

/// The name is for the screen, the id for the file of known phones.
fn tidy(mut hello: Hello) -> io::Result<Hello> {
    if hello.id.is_empty() || hello.id.len() > 128 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    hello.name = short(&hello.name, 64);
    if hello.name.is_empty() {
        hello.name = "Phone".into();
    }
    Ok(hello)
}

fn short(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().into()
}

fn greet(shared: &Arc<Shared>, mut reader: Reader, hello: Hello, from: IpAddr, place: Place) -> io::Result<()> {
    let session = Arc::new(Session::new(reader.conn.clone(), &hello, from));
    log::info!(
        "{session} says hello over {}: app {}, protocol {}, token {}, secret {}",
        if session.usb { "USB" } else { "the network" },
        short(&hello.app, 32),
        hello.proto,
        hello.token.is_some(),
        hello.secret.is_some()
    );
    let verdict = shared.with(|i| {
        // First, so a phone that has to wait does not use up its token.
        if hello.proto == PROTOCOL && i.busy_for(&hello.id) {
            return Verdict::Refuse(ByeReason::Busy);
        }
        let verdict = pair::judge(&hello, &mut i.tokens, &mut i.store.saved.phones, Instant::now());
        if let Verdict::Welcome(_) = verdict {
            i.admit(&session);
        }
        verdict
    });
    let verdict = match verdict {
        Verdict::Ask => {
            drop(place);
            log::info!("{session} is not known, asking the user");
            ask(shared, &mut reader, &hello, &session)?
        }
        other => other,
    };
    match verdict {
        Verdict::Welcome(secret) => {
            shared.renew_link();
            log::info!("{session} is welcome{}", if secret.is_some() { ", newly paired" } else { "" });
            run(shared, &session, reader, secret);
        }
        Verdict::Refuse(reason) => {
            log::info!("{session} refused: {reason:?}");
            reader.conn.send(&Message::Bye { reason })?;
            reader.conn.finish();
            let _ = reader.listen(Duration::from_millis(500));
        }
        Verdict::Ask => {}
    }
    Ok(())
}

/// Asks the user. An error: the phone went away.
fn ask(shared: &Shared, reader: &mut Reader, hello: &Hello, session: &Arc<Session>) -> io::Result<Verdict> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let me = COUNT.fetch_add(1, SeqCst);
    let first = shared.with(|i| {
        let free = match &i.phase {
            Phase::Free => true,
            Phase::Asking { id, .. } => *id == hello.id,
            Phase::Live(_) => false,
        };
        if free {
            i.phase = Phase::Asking { n: me, id: hello.id.clone(), answer: None };
            i.snap.link = Link::Asking { name: hello.name.clone() };
        }
        free
    });
    if !first {
        return Ok(Verdict::Refuse(ByeReason::Busy));
    }
    let end = Instant::now() + ASK_TIME;
    let mut ping = Instant::now();
    let mut sent = reader.conn.send(&Message::Pending);
    loop {
        if ping <= Instant::now() {
            // Without a byte for 3 seconds the phone takes the link for dead.
            sent = sent.and_then(|()| reader.conn.send(&Message::Ping { t1: now_us() }));
            ping += Duration::from_secs(1);
        }
        let heard = std::mem::replace(&mut sent, Ok(())).and_then(|()| reader.listen(Duration::from_millis(100)));
        let done = shared.with(|i| {
            let answer = match &i.phase {
                Phase::Asking { n, answer, .. } if *n == me => *answer,
                // A phone that is known came first.
                _ if shared.stopping() => return Some(Verdict::Refuse(ByeReason::Closing)),
                _ => return Some(Verdict::Refuse(ByeReason::Busy)),
            };
            if heard.is_ok() && answer.is_none() && Instant::now() < end {
                return None;
            }
            i.phase = Phase::Free;
            i.snap.link = Link::Waiting;
            if heard.is_err() || answer != Some(true) {
                return Some(Verdict::Refuse(ByeReason::Denied));
            }
            let secret = pair::pair(hello, &mut i.store.saved.phones);
            i.admit(session);
            Some(Verdict::Welcome(Some(secret)))
        });
        heard?;
        if let Some(verdict) = done {
            return Ok(verdict);
        }
    }
}

impl Inner {
    /// The same phone may always replace its old link, which may be dead.
    fn busy_for(&self, id: &str) -> bool {
        matches!(&self.phase, Phase::Live(s) if s.id != id && !s.closed.load(SeqCst))
    }

    fn admit(&mut self, session: &Arc<Session>) {
        self.save();
        let link = Link::Connecting { name: session.name.clone() };
        self.snap.link = link;
        if let Phase::Live(old) = std::mem::replace(&mut self.phase, Phase::Live(session.clone())) {
            old.close();
        }
    }
}

/// One phone from `welcome` to the end of its link.
pub struct Session {
    /// For the log: "phone 3".
    n: u32,
    pub id: String,
    name: String,
    usb: bool,
    /// Ties the video connection to this one.
    key: String,
    conn: Arc<Conn>,
    has_video: AtomicBool,
    /// Set by the video connection, to end its wait.
    pub video: OnceLock<Arc<Conn>>,
    pub closed: AtomicBool,
    /// Ended by a `bye`, from here or from the phone.
    said_bye: AtomicBool,
    pub clock: Mutex<Clock>,
    pub stats: Mutex<Stats>,
    req: AtomicU32,
}

impl std::fmt::Display for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "phone {}:", self.n)
    }
}

impl Session {
    fn new(conn: Arc<Conn>, hello: &Hello, from: IpAddr) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(1);
        Self {
            n: COUNT.fetch_add(1, SeqCst),
            id: hello.id.clone(),
            name: hello.name.clone(),
            // `adb reverse` arrives from this computer.
            usb: hello.usb || from.is_loopback(),
            key: pair::random(16),
            conn,
            has_video: AtomicBool::new(false),
            video: OnceLock::new(),
            closed: AtomicBool::new(false),
            said_bye: AtomicBool::new(false),
            clock: Mutex::default(),
            stats: Mutex::default(),
            req: AtomicU32::new(0),
        }
    }

    pub fn set(&self, mut set: Set) {
        set.req = self.req.fetch_add(1, SeqCst) + 1;
        let _ = self.conn.send(&Message::Set(set));
    }

    pub fn end(&self, reason: ByeReason) {
        self.said_bye.store(true, SeqCst);
        let _ = self.conn.send(&Message::Bye { reason });
        self.conn.finish();
    }

    pub fn close(&self) {
        self.closed.store(true, SeqCst);
        self.conn.close();
        if let Some(video) = self.video.get() {
            video.close();
        }
    }

    pub fn wait_closed(&self, max: Duration) {
        let end = Instant::now() + max;
        while !self.closed.load(SeqCst) && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        self.close();
    }

    /// Microseconds since the phone took the picture.
    pub fn age_us(&self, pts_us: i64) -> Option<i64> {
        lock(&self.clock).to_local(pts_us).map(|then| now_us().saturating_sub(then).max(0))
    }
}

fn run(shared: &Arc<Shared>, session: &Arc<Session>, mut reader: Reader, secret: Option<String>) {
    shared.stage.change(|s| (s.shot, s.rest) = (None, None));
    // HEVC only with a decoder in hardware: in software it costs far more than H.264.
    let mut codecs = vec![Codec::H264];
    if !shared.decoders().hevc.is_empty() {
        codecs.insert(0, Codec::Hevc);
    }
    let welcome = Message::Welcome(Welcome {
        proto: PROTOCOL,
        name: shared.name.clone(),
        app: shared.app_version.clone(),
        session: session.key.clone(),
        codecs,
        secret,
    });
    if session.conn.send(&welcome).and_then(|()| reader.patience(Some(DEAD))).is_ok() {
        thread::scope(|s| {
            s.spawn(|| tick(shared, session));
            let end = read_control(shared, session, &mut reader);
            log::info!(
                "{session} link ended: {}",
                match end {
                    _ if session.said_bye.load(SeqCst) => "bye".into(),
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                        "silent for 3 seconds".into()
                    }
                    Err(e) => e.to_string(),
                    Ok(()) => "bye".into(),
                }
            );
            session.close();
        });
    }
    session.close();
    let bye = session.said_bye.load(SeqCst);
    shared.with(|i| {
        if i.is_live(session) {
            i.phase = Phase::Free;
            i.lost_at = Some(Instant::now());
            i.snap.link = if bye { Link::Waiting } else { Link::Lost { name: session.name.clone() } };
            if bye {
                shared.stage.change(|s| (s.shot, s.rest) = (None, None));
            }
        }
    });
}

fn read_control(shared: &Shared, session: &Arc<Session>, reader: &mut Reader) -> io::Result<()> {
    let (mut caps, mut state): (Option<Caps>, Option<State>) = (None, None);
    let mut rest = None;
    let (mut status, mut phone, mut notice): (Status, Option<Phone>, Option<String>) = (Status::Live, None, None);
    loop {
        match read_message(reader, MAX_LEN)? {
            Some(Message::Caps(c)) => caps = Some(c),
            Some(Message::State(s)) => {
                if state.as_ref().is_none_or(|old| (old.mode, old.codec) != (s.mode, s.codec)) {
                    log::info!(
                        "{session} sends {}x{} {} fps {:?} {} kbit/s",
                        s.mode.w,
                        s.mode.h,
                        s.mode.fps,
                        s.codec,
                        s.kbps
                    );
                }
                state = Some(s);
            }
            Some(Message::Status(s)) => {
                log::info!("{session} status {s:?}");
                status = s;
            }
            Some(Message::Phone(p)) => phone = Some(p),
            Some(Message::Notice { text, .. }) => notice = Some(short(&text, 200)),
            Some(Message::Pong { t1, t2 }) => {
                // Only times this side can have sent, so the sums stay in range.
                let now = now_us();
                if (0..=now).contains(&t1) && t2.unsigned_abs() < 1 << 60 {
                    lock(&session.clock).add(t1, t2, now);
                }
                continue;
            }
            Some(Message::Bye { .. }) => {
                session.said_bye.store(true, SeqCst);
                return Ok(());
            }
            _ => continue,
        }
        let (Some(caps), Some(state)) = (&caps, &state) else { continue };
        shared.with(|i| {
            if !i.is_live(session) {
                return;
            }
            if !matches!(i.snap.link, Link::Live(_)) {
                let seen = lock(&session.stats);
                i.snap.link = Link::Live(Box::new(Live {
                    name: session.name.clone(),
                    usb: session.usb,
                    caps: caps.clone(),
                    state: state.clone(),
                    status,
                    phone,
                    size: seen.size,
                    fps: 0.,
                    kbps: 0,
                    delay_ms: 0,
                    decoder: seen.decoder.into(),
                    notice: None,
                }));
            }
            let now = state.paused.then_some(state.cat);
            if rest != now {
                rest = now;
                shared.stage.change(|s| s.rest = now);
            }
            if let Link::Live(live) = &mut i.snap.link {
                live.caps.clone_from(caps);
                live.state.clone_from(state);
                (live.status, live.phone) = (status, phone);
                live.notice.clone_from(&notice);
            }
        });
    }
}

/// Everything the phone gets by the clock.
fn tick(shared: &Shared, session: &Arc<Session>) {
    let mut last = Instant::now();
    for n in 0_u64.. {
        if session.closed.load(SeqCst) || session.said_bye.load(SeqCst) {
            return session.wait_closed(Duration::from_millis(500));
        }
        // The first ones quickly, for a good clock from the start.
        let mut sent = if n < 5 || n % 20 == 0 { session.conn.send(&Message::Ping { t1: now_us() }) } else { Ok(()) };
        let (got, ask) = {
            let mut stats = lock(&session.stats);
            (stats.last, stats.ask_keyframe(Instant::now()))
        };
        if let Some((seq, delay_ms)) = got
            && n % 2 == 0
        {
            sent = sent.and_then(|()| session.conn.send(&Message::Got { seq, delay_ms }));
        }
        if ask {
            sent = sent.and_then(|()| session.conn.send(&Message::Keyframe));
        }
        if sent.is_err() {
            return session.close();
        }
        if n % 20 == 19 {
            let stats = lock(&session.stats).take();
            let seconds = std::mem::replace(&mut last, Instant::now()).elapsed().as_secs_f32();
            shared.with(|i| {
                if i.is_live(session)
                    && let Link::Live(live) = &mut i.snap.link
                {
                    live.fps = (stats.frames as f32 / seconds * 10.).round() / 10.;
                    live.kbps = (stats.bytes as f32 * 8e-3 / seconds) as u32;
                    if stats.frames > 0 {
                        live.delay_ms = (stats.delay_us / stats.frames as u64 / 1000) as u32;
                    }
                }
            });
        }
        thread::sleep(TICK);
    }
}

/// The clock of this side, microseconds from the start of the program.
pub fn now_us() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as i64
}
