//! A phone without a phone: speaks the real protocol, sends a moving test
//! picture, does what `set` says.
//!
//! ```text
//! cargo run -p lenny-engine --example fake_phone -- --link 'lenny://c?...'
//!   --link URI        the link of the QR code; without it, discovery on --host
//!   --host IP         default: the first host of the link, or 127.0.0.1
//!   --port N          default: of the link, or 47474
//!   --token T         instead of the token of the link
//!   --usb-like        connect to 127.0.0.1, as adb reverse does
//!   --id ID           default: random
//!   --size WxH --fps N --kbps N --encoder NAME
//!   --portrait        starts upright
//!   --turn-every S    a quarter turn every S seconds
//!   --lose N          every Nth frame is lost on the way
//!   --seconds N       says bye after that
//! ```

// The tests of the engine use this file as a module.
#![allow(dead_code)]

#[path = "../src/tls.rs"]
mod tls;

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use ffmpeg_next as ff;
use lenny_proto::control::MAX_LEN;
use lenny_proto::message::*;
use lenny_proto::{PROBE, PROTOCOL, video};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme};
pub use tls::{Conn, Reader, lock, read_message};

pub struct Options {
    pub address: SocketAddr,
    pub fingerprint: String,
    pub hello: Hello,
    pub mode: Mode,
    pub kbps: u32,
    pub encoder: String,
    pub portrait: bool,
    pub turn_every: Option<Duration>,
    pub lose: Option<u32>,
}

impl Options {
    pub fn new(address: SocketAddr, fingerprint: &str) -> Self {
        Self {
            address,
            fingerprint: fingerprint.into(),
            hello: Hello {
                proto: PROTOCOL,
                id: format!("fake-{}", std::process::id()),
                name: "Fake Phone".into(),
                app: "2.0.0".into(),
                token: None,
                secret: None,
                usb: false,
            },
            mode: Mode { w: 1920, h: 1080, fps: 30 },
            kbps: 12_000,
            encoder: "libx264".into(),
            portrait: false,
            turn_every: None,
            lose: None,
        }
    }
}

/// What the phone has seen, for tests.
#[derive(Default)]
pub struct Seen {
    pub pending: bool,
    pub welcome: Option<Welcome>,
    pub got: Vec<(u32, u32)>,
    pub sets: Vec<Set>,
    pub keyframes_asked: u32,
    pub bye: Option<ByeReason>,
}

pub fn dial(address: SocketAddr, fingerprint: &str) -> io::Result<(Arc<Conn>, Reader)> {
    let config = ClientConfig::builder_with_provider(tls::provider().into())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pin(fingerprint.into(), tls::provider())))
        .with_no_client_auth();
    let name = ServerName::try_from("lenny").map_err(io::Error::other)?;
    let client = ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
    let tcp = TcpStream::connect_timeout(&address, Duration::from_secs(3))?;
    let conn = Arc::new(Conn::new(tcp, client)?);
    conn.write(&[])?;
    let mut reader = Reader::new(conn.clone(), Instant::now() + Duration::from_secs(5));
    while conn.handshaking() {
        reader.listen(Duration::from_secs(5))?;
    }
    reader.patience(Some(tls::DEAD))?;
    Ok((conn, reader))
}

/// Accepts one certificate and no other, as the real phone.
#[derive(Debug)]
struct Pin(String, CryptoProvider);

impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let digest = ring::digest::digest(&ring::digest::SHA256, cert);
        // The tests compare with the encoder of the engine, so this one may be slow and simple.
        if decode_base64url(&self.0) == digest.as_ref() {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("not the certificate of the link".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 only".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, signed, &self.1.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1.signature_verification_algorithms.supported_schemes()
    }
}

fn decode_base64url(text: &str) -> Vec<u8> {
    const ABC: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let (mut out, mut bits, mut n) = (vec![], 0_u32, 0);
    for v in text.chars().filter_map(|c| ABC.find(c)) {
        (bits, n) = (bits << 6 | v as u32, n + 6);
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

/// The clock of the phone: not that of the computer.
fn phone_us() -> i64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    1_234_567_890 + START.get_or_init(Instant::now).elapsed().as_micros() as i64
}

/// One link, until it ends or `stop` is set.
pub fn run(o: &Options, seen: &Mutex<Seen>, stop: &AtomicBool) -> io::Result<()> {
    let (conn, mut reader) = dial(o.address, &o.fingerprint)?;
    conn.send(&Message::Hello(o.hello.clone()))?;
    let welcome = loop {
        match read_message(&mut reader, MAX_LEN)? {
            Some(Message::Welcome(w)) => break w,
            Some(Message::Pending) => lock(seen).pending = true,
            Some(Message::Ping { t1 }) => conn.send(&Message::Pong { t1, t2: phone_us() })?,
            Some(Message::Bye { reason }) => {
                lock(seen).bye = Some(reason);
                return Ok(());
            }
            _ => {}
        }
        if stop.load(SeqCst) {
            return Ok(());
        }
    };
    lock(seen).welcome = Some(welcome.clone());
    let (video, _video_reader) = dial(o.address, &o.fingerprint)?;
    video.send(&Message::Video { session: welcome.session })?;

    let state = Mutex::new(first_state(o));
    conn.send(&Message::Caps(caps()))?;
    conn.send(&Message::State(lock(&state).clone()))?;
    conn.send(&Message::Status(Status::Live))?;
    conn.send(&Message::Phone(Phone { battery: 80, charging: true, thermal: 0 }))?;
    let (keyframe, over) = (AtomicBool::new(true), AtomicBool::new(false));
    thread::scope(|s| {
        let sender = s.spawn(|| {
            let result = send_video(o, &video, &state, &keyframe, &|| stop.load(SeqCst) || over.load(SeqCst));
            if stop.load(SeqCst) {
                let _ = conn.send(&Message::Bye { reason: ByeReason::Closing });
            }
            conn.finish();
            result
        });
        let result = obey(&conn, &mut reader, &state, &keyframe, seen);
        over.store(true, SeqCst);
        video.close();
        conn.close();
        let sent = sender.join().expect("the video thread does not panic");
        if stop.load(SeqCst) || lock(seen).bye.is_some() { Ok(()) } else { result.and(sent) }
    })
}

fn obey(
    conn: &Conn,
    reader: &mut Reader,
    state: &Mutex<State>,
    keyframe: &AtomicBool,
    seen: &Mutex<Seen>,
) -> io::Result<()> {
    loop {
        match read_message(reader, MAX_LEN)? {
            Some(Message::Ping { t1 }) => conn.send(&Message::Pong { t1, t2: phone_us() })?,
            Some(Message::Got { seq, delay_ms }) => lock(seen).got.push((seq, delay_ms)),
            Some(Message::Keyframe) => {
                lock(seen).keyframes_asked += 1;
                keyframe.store(true, SeqCst);
            }
            Some(Message::Set(set)) => {
                lock(seen).sets.push(set.clone());
                let mut state = lock(state);
                apply(&mut state, set);
                conn.send(&Message::State(state.clone()))?;
            }
            Some(Message::Bye { reason }) => {
                lock(seen).bye = Some(reason);
                return Ok(());
            }
            _ => {}
        }
    }
}

fn apply(state: &mut State, set: Set) {
    state.ack = set.req;
    if set.reset {
        state.controls.values_mut().for_each(|v| v.auto = true);
        state.point = None;
    }
    if let Some(camera) = set.camera {
        state.camera = camera;
    }
    if let Some(mode) = set.mode {
        (state.mode, state.quality) = (mode, None);
    }
    if let Some(quality) = set.quality {
        let fps = if quality == Quality::Fast { 60 } else { 30 };
        (state.quality, state.mode) = (Some(quality), Mode { w: 1920, h: 1080, fps });
    }
    state.zoom = set.zoom.unwrap_or(state.zoom).clamp(0.6, 8.);
    state.pan = set.pan.unwrap_or(state.pan);
    state.point = set.point.or(state.point);
    if set.controls.get("focus").is_some_and(|f| f.auto) {
        state.point = None;
    }
    for (id, value) in set.controls {
        if let Some(v) = state.controls.get_mut(&id) {
            *v = value;
        }
    }
    state.mirror = set.mirror.unwrap_or(state.mirror);
    state.rotate = set.rotate.unwrap_or(state.rotate) / 90 % 4 * 90;
    state.lock_turn = set.lock_turn.unwrap_or(state.lock_turn);
    state.paused = set.paused.unwrap_or(state.paused);
}

fn caps() -> Caps {
    let modes = [(3840, 2160, 30), (1920, 1080, 60), (1920, 1080, 30), (1280, 720, 60), (1280, 720, 30)];
    let range = |min, max, step, log| Kind::Range { min, max, step, log };
    let white = ["Auto", "Daylight", "Cloudy", "Warm light", "Cool light"].map(String::from).into();
    let all = [
        ("ev", "Brightness", false, range(-4., 4., 1. / 6., false)),
        ("iso", "ISO", true, range(50., 6400., 1., true)),
        ("shutter", "Shutter", true, range(60., 100_000., 1., true)),
        ("focus", "Focus", true, range(0., 10., 0.05, false)),
        ("white", "White balance", true, Kind::Choice { options: white }),
        ("torch", "Light", false, Kind::Toggle),
    ];
    let controls = all.map(|(id, label, auto, kind)| Control { id: id.into(), label: label.into(), auto, kind });
    let back = Camera {
        id: "back".into(),
        label: "Back".into(),
        facing: Facing::Back,
        stops: vec![0.6, 1., 2.],
        zoom: Range { min: 0.6, max: 8. },
        pan: true,
        tap_focus: true,
        modes: modes.map(|(w, h, fps)| Mode { w, h, fps }).into(),
        controls: controls.to_vec(),
    };
    let front = Camera {
        id: "front".into(),
        label: "Front".into(),
        facing: Facing::Front,
        stops: vec![1.],
        zoom: Range { min: 1., max: 4. },
        tap_focus: false,
        modes: back.modes[2..].into(),
        controls: controls[..1].to_vec(),
        ..back.clone()
    };
    Caps { cameras: vec![back, front] }
}

fn first_state(o: &Options) -> State {
    let values = [("ev", 0.), ("iso", 200.), ("shutter", 10_000.), ("focus", 1.), ("white", 0.), ("torch", 0.)];
    State {
        ack: 0,
        camera: "back".into(),
        quality: None,
        mode: o.mode,
        codec: Codec::H264,
        kbps: o.kbps,
        zoom: 1.,
        pan: Point { x: 0.5, y: 0.5 },
        point: None,
        controls: values.map(|(id, value)| (id.into(), Value { auto: id != "ev" && id != "torch", value })).into(),
        off: vec![],
        mirror: false,
        rotate: 0,
        lock_turn: false,
        paused: false,
        cat: true,
    }
}

fn send_video(
    o: &Options,
    conn: &Conn,
    state: &Mutex<State>,
    keyframe: &AtomicBool,
    over: &dyn Fn() -> bool,
) -> io::Result<()> {
    let start = Instant::now();
    let mut encoder: Option<Encoder> = None;
    let (mut seq, mut due) = (0_u32, start);
    while !over() {
        let (mode, mirror, rotate) = {
            let state = lock(state);
            (state.mode, state.mirror, state.rotate)
        };
        if encoder.as_ref().is_none_or(|e| e.mode != mode) {
            encoder = Some(Encoder::new(&o.encoder, mode, o.kbps).map_err(io::Error::other)?);
        }
        let Some(encoder) = &mut encoder else { continue };
        due += Duration::from_secs(1) / mode.fps;
        thread::sleep(due.saturating_duration_since(Instant::now()));
        let turns = o.turn_every.map_or(0, |t| (start.elapsed().as_secs_f64() / t.as_secs_f64()) as u32);
        let rotation = ((o.portrait as u32 + turns + rotate / 90) % 4) as u8;
        let pts_us = phone_us();
        let force = keyframe.swap(false, SeqCst);
        for (key, data) in encoder.encode(pts_us, force).map_err(io::Error::other)? {
            let header = |kind, data: &[u8]| video::Header {
                len: data.len() as u32,
                kind,
                key,
                mirror,
                rotation,
                codec: Codec::H264,
                seq,
                pts_us,
            };
            let mut wire = vec![];
            if key {
                wire.extend(header(video::Kind::Config, &encoder.config).encode());
                wire.extend(&encoder.config);
            }
            wire.extend(header(video::Kind::Frame, &data).encode());
            wire.extend(data);
            seq += 1;
            if o.lose.is_none_or(|n| seq % n != 0) {
                conn.write(&wire)?;
            }
        }
    }
    Ok(())
}

struct Encoder {
    mode: Mode,
    encoder: ff::encoder::Video,
    config: Vec<u8>,
    ground: ff::frame::Video,
    count: usize,
}

impl Encoder {
    fn new(name: &str, mode: Mode, kbps: u32) -> Result<Self, ff::Error> {
        ff::log::set_level(ff::log::Level::Error);
        let codec = ff::encoder::find_by_name(name).ok_or(ff::Error::EncoderNotFound)?;
        let mut e = ff::codec::Context::new_with_codec(codec).encoder().video()?;
        e.set_width(mode.w);
        e.set_height(mode.h);
        e.set_format(ff::format::Pixel::YUV420P);
        e.set_time_base((1, 1_000_000));
        e.set_frame_rate(Some((mode.fps as i32, 1)));
        e.set_bit_rate(kbps as usize * 1000);
        e.set_max_bit_rate(kbps as usize * 1000);
        e.set_gop(1_000_000);
        e.set_max_b_frames(0);
        e.set_colorspace(ff::color::Space::BT709);
        e.set_color_range(ff::color::Range::MPEG);
        e.set_flags(ff::codec::Flags::GLOBAL_HEADER);
        let mut options = ff::Dictionary::new();
        if name == "libx264" {
            options.set("preset", "ultrafast");
            options.set("tune", "zerolatency");
        } else {
            options.set("zerolatency", "1");
        }
        options.set("forced-idr", "1");
        let encoder = e.open_with(options)?;
        let config = encoder.extradata().unwrap_or_default().to_vec();

        let mut ground = ff::frame::Video::new(ff::format::Pixel::YUV420P, mode.w, mode.h);
        for plane in 0..3 {
            let (stride, w, h) = (ground.stride(plane), ground.plane_width(plane) as usize, ground.plane_height(plane));
            for (y, row) in ground.data_mut(plane).chunks_mut(stride).enumerate() {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = match plane {
                        0 => 60 + (x * 100 / w) as u8 + (y * 40 / h as usize) as u8,
                        1 => 100 + (x * 56 / w) as u8,
                        _ => 100 + (y * 56 / h as usize) as u8,
                    };
                }
            }
        }
        Ok(Self { mode, encoder, config, ground, count: 0 })
    }

    fn encode(&mut self, pts: i64, key: bool) -> Result<Vec<(bool, Vec<u8>)>, ff::Error> {
        let mut frame = self.ground.clone();
        let (w, h) = (self.mode.w as usize, self.mode.h as usize);
        // A white box on a round trip of 4 seconds.
        let (side, t) = (h / 5, self.count as f64 / self.mode.fps as f64 * std::f64::consts::FRAC_PI_2);
        let x = ((w - side) as f64 * (0.5 + 0.45 * t.cos())) as usize;
        let y = ((h - side) as f64 * (0.5 + 0.45 * t.sin())) as usize;
        let stride = frame.stride(0);
        for row in frame.data_mut(0).chunks_mut(stride).skip(y).take(side) {
            row[x..x + side].fill(235);
        }
        self.count += 1;
        frame.set_pts(Some(pts));
        frame.set_kind(if key { ff::picture::Type::I } else { ff::picture::Type::None });
        self.encoder.send_frame(&frame)?;
        let (mut out, mut packet) = (vec![], ff::Packet::empty());
        while self.encoder.receive_packet(&mut packet).is_ok() {
            out.push((packet.is_key(), packet.data().unwrap_or_default().to_vec()));
        }
        Ok(out)
    }
}

/// The parameters of a `lenny://` link.
pub fn parse_link(link: &str) -> BTreeMap<String, String> {
    let query = link.split_once('?').map_or("", |(_, q)| q);
    query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect()
}

fn discover(address: SocketAddr) -> io::Result<String> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.send_to(PROBE, address)?;
    let mut buf = [0; 2048];
    let (n, _) = socket.recv_from(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf[..n]).into())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let number = |name: &str| value(name).map(|v| v.parse::<f64>().unwrap_or_else(|_| panic!("{name} needs a number")));

    let given = value("--link").map(|l| parse_link(&l));
    let host = value("--host")
        .or_else(|| given.as_ref()?.get("h")?.split(',').next().map(Into::into))
        .filter(|_| !flag("--usb-like"))
        .unwrap_or_else(|| "127.0.0.1".into());
    let host: IpAddr = host.parse().expect("--host needs an IP address");
    let port =
        value("--port").or_else(|| given.as_ref()?.get("p").cloned()).map_or(47474, |p| p.parse().expect("port"));
    let address = SocketAddr::new(host, port);
    let link = given.unwrap_or_else(|| parse_link(&discover(address).expect("no computer answers")));

    let mut o = Options::new(address, link.get("f").expect("the link has a fingerprint"));
    o.hello.token = value("--token").or_else(|| link.get("t").cloned());
    if let Some(id) = value("--id") {
        o.hello.id = id;
    }
    if let Some((w, h)) = value("--size").and_then(|s| s.split_once('x').map(|(w, h)| (w.parse(), h.parse()))) {
        (o.mode.w, o.mode.h) = (w.expect("--size WxH"), h.expect("--size WxH"));
    }
    o.mode.fps = number("--fps").map_or(o.mode.fps, |n| n as u32);
    o.kbps = number("--kbps").map_or(o.kbps, |n| n as u32);
    o.encoder = value("--encoder").unwrap_or(o.encoder);
    o.portrait = flag("--portrait");
    o.turn_every = number("--turn-every").map(Duration::from_secs_f64);
    o.lose = number("--lose").map(|n| n as u32);

    let stop = Arc::new(AtomicBool::new(false));
    if let Some(seconds) = number("--seconds") {
        let stop = stop.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs_f64(seconds));
            stop.store(true, SeqCst);
        });
    }
    static WAIT: AtomicU32 = AtomicU32::new(0);
    while !stop.load(SeqCst) {
        println!("connecting to {address}");
        let seen = Mutex::new(Seen::default());
        let result = run(&o, &seen, &stop);
        let seen = lock(&seen);
        let delays: Vec<u32> = seen.got.iter().map(|g| g.1).collect();
        println!(
            "ended: {result:?} bye {:?}, {} got, longest delay {:?} ms, {} keyframes asked",
            seen.bye,
            delays.len(),
            delays.iter().max(),
            seen.keyframes_asked
        );
        if let Some(welcome) = &seen.welcome {
            o.hello.token = None;
            o.hello.secret = welcome.secret.clone().or(o.hello.secret);
            WAIT.store(0, SeqCst);
        }
        if seen.bye.is_some_and(|r| r != ByeReason::Closing) {
            return;
        }
        let steps = [0, 250, 500, 1000, 2000];
        thread::sleep(Duration::from_millis(steps[WAIT.fetch_add(1, SeqCst).min(4) as usize]));
    }
}
