//! The engine and a phone in one process, over real TLS on 127.0.0.1.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lenny_camera::{Camera, Error, Format, Frame};
use lenny_proto::control::MAX_LEN;
use lenny_proto::message::{Hello, Message};

use crate::decode::Api;
use crate::engine::{self, Parts};
use crate::probe::Tested;
use crate::tls::lock;
use crate::{ByeReason, Command, Config, Crop, Engine, Fit, Link, Live, Output, Set, Snapshot, Sprite};

// It brings its own copy of `tls.rs`, to work as an example too.
#[allow(clippy::duplicate_mod)]
#[path = "../examples/fake_phone.rs"]
mod fake_phone;

use fake_phone::{Options, Seen, dial, parse_link, read_message};

/// What reached the camera.
#[derive(Default)]
struct Tape {
    opened: Vec<Format>,
    /// Sizes of every plane written, without repeats.
    sizes: Vec<(usize, usize)>,
    writes: Vec<Instant>,
    y: Vec<u8>,
}

struct Recorder(Arc<Mutex<Tape>>);

impl Camera for Recorder {
    fn write(&mut self, f: &Frame) -> Result<(), Error> {
        let mut tape = lock(&self.0);
        let size = (f.y.len(), f.uv.len());
        if tape.sizes.last() != Some(&size) {
            tape.sizes.push(size);
        }
        tape.writes.push(Instant::now());
        tape.y = f.y.to_vec();
        Ok(())
    }

    fn in_use(&mut self) -> bool {
        true
    }
}

struct Rig {
    engine: Option<Arc<dyn Engine>>,
    tape: Arc<Mutex<Tape>>,
    dir: PathBuf,
}

impl Rig {
    fn new() -> Self {
        // One decoder thread per core on a shared machine is enough of a load.
        Self::with(Some(Tested::default()))
    }

    fn with(decoders: Option<Tested>) -> Self {
        let dir = std::env::temp_dir().join(format!("lenny-test-{}", crate::pair::random(6)));
        let mut rig = Self { engine: None, tape: Arc::default(), dir };
        rig.start(decoders);
        rig
    }

    fn start(&mut self, decoders: Option<Tested>) {
        let config = Config { data_dir: self.dir.clone(), name: "PC".into(), app_version: "2".into(), port: 0 };
        let tape = self.tape.clone();
        let camera = Box::new(move |format| {
            lock(&tape).opened.push(format);
            Ok(Box::new(Recorder(tape.clone())) as Box<dyn Camera>)
        });
        let parts = Parts { ip: Ipv4Addr::LOCALHOST, usb: false, camera, decoders };
        self.engine = Some(engine::start(config, Arc::new(|| {}), parts));
        self.wait("a port", |s| s.port != 0 && s.pair_uri.contains(&format!("p={}&", s.port)));
    }

    fn engine(&self) -> &Arc<dyn Engine> {
        self.engine.as_ref().unwrap()
    }

    fn wait(&self, what: &str, ready: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let snap = self.engine().snapshot();
            if ready(&snap) {
                return snap;
            }
            assert!(Instant::now() < end, "no {what}: {snap:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn address(&self) -> SocketAddr {
        (Ipv4Addr::LOCALHOST, self.engine().snapshot().port).into()
    }

    fn link(&self, key: &str) -> String {
        parse_link(&self.engine().snapshot().pair_uri)[key].clone()
    }

    /// A phone that has scanned the QR code.
    fn phone(&self, id: &str) -> Options {
        let mut o = Options::new(self.address(), &self.link("f"));
        o.hello.id = id.into();
        o.hello.token = Some(self.link("t"));
        (o.mode.w, o.mode.h, o.mode.fps) = (640, 360, 30);
        o.kbps = 2000;
        o
    }

    /// Only the first messages, no video.
    fn greet(&self, hello: Hello) -> (Arc<fake_phone::Conn>, fake_phone::Reader, Message) {
        let (conn, mut reader) = dial(self.address(), &self.link("f")).unwrap();
        conn.send(&Message::Hello(hello)).unwrap();
        let first = next(&mut reader);
        (conn, reader, first)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.engine = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The next message that is not a ping.
fn next(reader: &mut fake_phone::Reader) -> Message {
    loop {
        match read_message(reader, MAX_LEN).expect("a message") {
            Some(Message::Ping { .. } | Message::Got { .. }) | None => {}
            Some(m) => return m,
        }
    }
}

struct Running {
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<std::io::Result<()>>>,
}

fn run(o: Options) -> Running {
    let (seen, stop) = (Arc::<Mutex<Seen>>::default(), Arc::<AtomicBool>::default());
    let (s, t) = (seen.clone(), stop.clone());
    Running { seen, stop, thread: Some(thread::spawn(move || fake_phone::run(&o, &s, &t))) }
}

impl Running {
    fn end(&mut self) {
        self.stop.store(true, SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap().unwrap();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
    }
}

fn live(s: &Snapshot) -> Option<&Live> {
    match &s.link {
        Link::Live(l) => Some(l),
        _ => None,
    }
}

fn bye(reason: ByeReason) -> Message {
    Message::Bye { reason }
}

/// Frames arrive, on time, at a size that never changes, whatever the phone does.
fn end_to_end(decoders: Option<Tested>) {
    let rig = Rig::with(decoders);
    let end = Instant::now() + Duration::from_secs(20);
    while rig.engine().facts().iter().any(|(_, v)| v == "test still runs") {
        assert!(Instant::now() < end, "the decoder test ends");
        thread::sleep(Duration::from_millis(20));
    }
    let mut o = rig.phone("a");
    (o.mode.w, o.mode.h) = (1280, 720);
    // Small, because tests are not optimized and run side by side.
    let output = Output { w: 960, h: 540, fps: 30, fit: Fit::Bars };
    rig.engine().send(Command::Output(output));
    let small = [Format { w: 960, h: 540, fps: 30 }];
    rig.wait("small output", |_| lock(&rig.tape).opened.last() == small.last());
    *lock(&rig.tape) = Tape::default();
    o.turn_every = Some(Duration::from_millis(1500));
    rig.engine().send(Command::Preview(Some((320, 320))));
    let mut phone = run(o);
    rig.wait("live picture", |s| live(s).is_some_and(|l| l.fps > 20. && l.size == (1280, 720)));
    let snap = rig.wait("turned picture", |s| live(s).is_some_and(|l| l.size == (720, 1280)));
    let l = live(&snap).unwrap();
    assert!(l.usb && !l.decoder.is_empty(), "{l:?}");
    println!("{} {} fps {} ms", l.decoder, l.fps, l.delay_ms);

    thread::sleep(Duration::from_millis(300));
    {
        let tape = lock(&rig.tape);
        let row = &tape.y[270 * 960..271 * 960];
        assert_eq!((row[50], row[900]), (16, 16), "bars beside the upright picture");
        assert!(row[480] > 40, "the picture is in the middle");
    }
    let picture = rig.engine().picture().unwrap();
    assert_eq!((picture.w, picture.h), (180, 320));

    thread::sleep(Duration::from_secs(2));
    let delays: Vec<u32> = lock(&phone.seen).got.iter().map(|g| g.1).collect();
    assert!(delays.len() > 20);
    // The machine is shared: single frames may be late, but nothing may pile up.
    let last = &delays[delays.len() - 10..];
    assert!(last.iter().sum::<u32>() < 10 * 100, "{delays:?}");
    let snap = rig.engine().snapshot();
    assert!(live(&snap).unwrap().delay_ms < 100, "{snap:?}");
    let facts = format!("{:?}", rig.engine().facts());
    println!("{facts}");
    for private in ["127.0.0.1", "Fake", &rig.link("f"), &rig.link("t")] {
        assert!(!facts.contains(private), "{private} in {facts}");
    }

    phone.end();
    rig.wait("waiting", |s| s.link == Link::Waiting);
    thread::sleep(Duration::from_millis(200));
    let tape = lock(&rig.tape);
    assert_eq!(tape.y[0], 26, "the card follows");
    assert_eq!(tape.opened, [], "never opened again");
    assert_eq!(tape.sizes, [(960 * 540, 960 * 270)], "the size stays");
    // Exact in `steady_rate_without_waiting`; here other programs run too.
    let time = tape.writes[tape.writes.len() - 1] - tape.writes[0];
    let rate = (tape.writes.len() - 1) as f64 / time.as_secs_f64();
    assert!((22. ..32.).contains(&rate), "{rate} fps");
}

#[test]
fn end_to_end_with_the_decoder_of_this_machine() {
    end_to_end(None);
}

#[test]
fn end_to_end_in_software() {
    end_to_end(Some(Tested::default()));
}

/// The frames of the phone still come here, but nobody may see them.
#[test]
fn a_pause_hides_the_picture() {
    let rig = Rig::new();
    let _phone = run(rig.phone("a"));
    rig.wait("picture", |s| live(s).is_some_and(|l| l.fps > 20.));
    let corner = || lock(&rig.tape).y[0];
    let pause = |on| rig.engine().send(Command::Set(Set { paused: Some(on), ..Default::default() }));
    pause(true);
    rig.wait("pause", |s| live(s).is_some_and(|l| l.state.paused));
    thread::sleep(Duration::from_millis(200));
    let card = corner();
    for _ in 0..20 {
        assert_eq!(corner(), card, "the card stays");
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(card, 55, "the ground of the card with the cat");
    pause(false);
    rig.wait("picture again", |s| live(s).is_some_and(|l| !l.state.paused));
    thread::sleep(Duration::from_millis(200));
    assert_ne!(corner(), card);
}

/// The cat on the picture of the other apps, and away again.
#[test]
fn sprites_reach_the_camera() {
    let rig = Rig::new();
    let _phone = run(rig.phone("a"));
    rig.wait("picture", |s| live(s).is_some_and(|l| l.fps > 20.));
    // The left lower corner, 1920 x 1080.
    let corner = || {
        let tape = lock(&rig.tape);
        (tape.y[1079 * 1920], tape.y[1079 * 1920 + 1919])
    };
    let blue = Sprite { x: 0., y: 1., cell: 0.05, columns: 4, cells: vec![Some([0, 0, 255]); 8] };
    rig.engine().send(Command::Sprites(vec![blue]));
    thread::sleep(Duration::from_millis(400));
    let (left, right) = corner();
    assert_eq!(left, 32, "blue");
    assert_ne!(right, 32, "only there");
    rig.engine().send(Command::Sprites(vec![]));
    thread::sleep(Duration::from_millis(400));
    assert_ne!(corner().0, 32, "gone");
}

#[test]
fn a_decoder_that_fails_does_not_end_the_link() {
    // D3D11 on Linux and VA-API on Windows never open.
    let broken = if cfg!(windows) { Api::Vaapi } else { Api::D3d11 };
    let rig = Rig::with(Some(Tested { h264: vec![broken], ..Tested::default() }));
    let _phone = run(rig.phone("a"));
    let snap = rig.wait("picture", |s| live(s).is_some_and(|l| l.fps > 20.));
    assert_eq!(live(&snap).unwrap().decoder, "CPU");
}

#[test]
fn lost_frames_bring_a_keyframe() {
    let rig = Rig::new();
    let mut o = rig.phone("a");
    o.lose = Some(20);
    let phone = run(o);
    thread::sleep(Duration::from_secs(4));
    let snap = rig.engine().snapshot();
    let l = live(&snap).expect("still live");
    assert!(l.fps > 5. && l.fps < 29., "{}", l.fps);
    assert!(lock(&phone.seen).keyframes_asked >= 3);
}

#[test]
fn reconnects_with_its_secret_and_replaces_the_old_link() {
    let mut rig = Rig::new();
    let mut o = rig.phone("a");
    let hello = o.hello.clone();
    let (_conn, _reader, first) = rig.greet(hello);
    let Message::Welcome(welcome) = first else { panic!("{first:?}") };
    o.hello.token = None;
    o.hello.secret = welcome.secret;
    assert!(o.hello.secret.is_some());

    // The first link still looks alive here.
    let mut phone = run(o);
    rig.wait("live", |s| live(s).is_some_and(|l| l.fps > 0.));
    assert_eq!(lock(&phone.seen).welcome.as_ref().unwrap().secret, None);
    assert_eq!(rig.engine().snapshot().known[0].id, "a");

    // Without a word: it comes back by itself. With one: the engine closes.
    rig.engine = None;
    phone.thread.take().unwrap().join().unwrap().unwrap();
    assert_eq!(lock(&phone.seen).bye, Some(ByeReason::Closing));
    rig.start(Some(Tested::default()));
    assert_eq!(rig.engine().snapshot().known.len(), 1, "known after a restart");
}

#[test]
fn a_cut_link_is_lost_and_comes_back() {
    let rig = Rig::new();
    let o = rig.phone("a");
    let (conn, _reader, first) = rig.greet(o.hello.clone());
    assert!(matches!(first, Message::Welcome(_)));
    conn.close();
    rig.wait("lost", |s| matches!(s.link, Link::Lost { .. }));

    // Silence is as good as a cut after 3 seconds.
    let Message::Welcome(w) = first else { unreachable!() };
    let hello = Hello { token: None, secret: w.secret, ..o.hello };
    let start = Instant::now();
    let (_silent, _reader, _) = rig.greet(hello);
    rig.wait("connecting", |s| matches!(s.link, Link::Connecting { .. }));
    rig.wait("lost again", |s| matches!(s.link, Link::Lost { .. }));
    assert!((2.5..4.5).contains(&start.elapsed().as_secs_f32()), "{:?}", start.elapsed());
}

#[test]
fn unknown_phones_wait_for_the_user() {
    let rig = Rig::new();
    let hello = |id: &str| Hello { token: None, id: id.into(), ..rig.phone("").hello };

    let (_c, mut reader, first) = rig.greet(hello("a"));
    assert_eq!(first, Message::Pending);
    rig.wait("question", |s| s.link == Link::Asking { name: "Fake Phone".into() });
    // One question at a time. The first phone still waits.
    let (_c2, _r2, other) = rig.greet(hello("b"));
    assert_eq!(other, bye(ByeReason::Busy));
    assert!(matches!(rig.engine().snapshot().link, Link::Asking { .. }));

    // A phone with a token does not have to stand in line.
    let (_c3, _r3, scanned) = rig.greet(rig.phone("c").hello);
    assert!(matches!(scanned, Message::Welcome(_)));
    assert_eq!(next(&mut reader), bye(ByeReason::Busy));
}

#[test]
fn deny_allow_busy_and_disconnect() {
    let rig = Rig::new();
    let hello = |id: &str| Hello { token: None, id: id.into(), ..rig.phone("").hello };

    let (_c, mut reader, _) = rig.greet(hello("a"));
    rig.engine().send(Command::Deny);
    assert_eq!(next(&mut reader), bye(ByeReason::Denied));
    rig.wait("waiting", |s| s.link == Link::Waiting && s.known.is_empty());

    let (_c, mut reader, _) = rig.greet(Hello { secret: Some("wrong".into()), ..hello("a") });
    rig.engine().send(Command::Allow);
    let Message::Welcome(w) = next(&mut reader) else { panic!("not allowed") };
    assert!(w.secret.is_some());

    let token = rig.link("t");
    let (_c2, _r2, first) = rig.greet(Hello { token: Some(token.clone()), ..hello("b") });
    assert_eq!(first, bye(ByeReason::Busy));
    assert_eq!(rig.link("t"), token, "a busy answer does not use the token");

    rig.engine().send(Command::Disconnect);
    assert_eq!(next(&mut reader), bye(ByeReason::User));
    rig.wait("waiting", |s| s.link == Link::Waiting);
    let (_c3, _r3, first) = rig.greet(Hello { token: Some(token), ..hello("b") });
    assert!(matches!(first, Message::Welcome(_)));

    rig.engine().send(Command::Forget("b".into()));
    rig.wait("forgotten", |s| s.known.len() == 1 && s.link == Link::Waiting);
}

#[test]
fn version_and_expired_token() {
    let rig = Rig::new();
    let hello = rig.phone("a").hello;
    let (_c, _r, first) = rig.greet(Hello { proto: 99, ..hello.clone() });
    assert_eq!(first, bye(ByeReason::Version));
    let (_c, _r, first) = rig.greet(Hello { token: Some("old".into()), ..hello });
    assert_eq!(first, bye(ByeReason::Expired));
}

#[test]
fn set_goes_out_and_its_state_comes_back() {
    let rig = Rig::new();
    let phone = run(rig.phone("a"));
    rig.wait("live", |s| live(s).is_some());
    for zoom in [2., 3.] {
        rig.engine().send(Command::Set(Set { req: 77, zoom: Some(zoom), ..Set::default() }));
    }
    let snap = rig.wait("zoom", |s| live(s).is_some_and(|l| l.state.zoom == 3.));
    assert_eq!(live(&snap).unwrap().state.ack, 2, "the engine counts");
    assert_eq!(lock(&phone.seen).sets.len(), 2);
}

#[test]
fn output_and_crop() {
    let mut rig = Rig::new();
    let output = Output { w: 1281, h: 720, fps: 30, fit: Fit::Fill };
    rig.engine().send(Command::Output(output));
    let snap = rig.wait("output", |s| s.output.fit == Fit::Fill);
    assert_eq!(snap.output.w, 1280, "even");
    rig.engine().send(Command::Crop(Crop { x: 0.9, y: f64::NAN, w: 0.5, h: 0.5 }));
    rig.engine().send(Command::Crop(Crop { x: 0.9, y: 0., w: 0.5, h: 0.5 }));
    rig.wait("crop", |s| s.crop == Crop { x: 0.5, y: 0., w: 0.5, h: 0.5 });
    thread::sleep(Duration::from_millis(300));
    assert_eq!(lock(&rig.tape).opened.last(), Some(&Format { w: 1280, h: 720, fps: 30 }));
    assert_eq!(lock(&rig.tape).sizes.last(), Some(&(1280 * 720, 1280 * 360)));
    rig.engine = None;
    rig.start(Some(Tested::default()));
    assert_eq!(rig.engine().snapshot().output, snap.output, "kept");
}

#[test]
fn hostile_bytes() {
    let rig = Rig::new();
    let send_raw = |bytes: &[u8]| {
        let mut tcp = TcpStream::connect(rig.address()).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(7))).unwrap();
        let _ = tcp.write_all(bytes);
        let _ = tcp.shutdown(std::net::Shutdown::Write);
        let _ = tcp.read_to_end(&mut vec![]);
    };
    send_raw(b"GET / HTTP/1.1\r\n\r\n");
    send_raw(&[0xff; 5000]);
    send_raw(&[]);

    // Inside TLS.
    let mut seed = 1_u32;
    let mut noise = |n: usize| -> Vec<u8> {
        std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .take(n)
        .collect()
    };
    let deep = [b"\x00\x20\x00\x00".to_vec(), vec![b'['; 0x2000]].concat();
    let wrong = Message::Video { session: "guess".into() };
    let wrong = lenny_proto::control::frame(&wrong);
    for bytes in [noise(10), noise(20_000), vec![0; 4000], vec![0xff; 4], deep, wrong] {
        let (conn, mut reader) = dial(rig.address(), &rig.link("f")).unwrap();
        let _ = conn.write(&bytes);
        assert!(read_message(&mut reader, MAX_LEN).is_err(), "closed without an answer");
    }

    // A paired phone that sends nonsense as control messages and as video.
    let (conn, _reader, first) = rig.greet(rig.phone("a").hello);
    let Message::Welcome(w) = first else { panic!("{first:?}") };
    for json in
        [&b"{}"[..], b"null", b"{\"t\":\"state\"}", b"{\"t\":\"pong\",\"t1\":-9223372036854775808,\"t2\":1}", b"\xff"]
    {
        conn.write(&[&(json.len() as u32).to_le_bytes(), json].concat()).unwrap();
    }
    let (video, mut reader) = dial(rig.address(), &rig.link("f")).unwrap();
    video.send(&Message::Video { session: w.session.clone() }).unwrap();
    for seq in 0..20 {
        let data = noise(3000);
        let h = lenny_proto::video::Header {
            len: 3000,
            kind: if seq % 4 == 0 { lenny_proto::video::Kind::Config } else { lenny_proto::video::Kind::Frame },
            key: true,
            mirror: false,
            rotation: 3,
            codec: if seq % 2 == 0 { lenny_proto::message::Codec::H264 } else { lenny_proto::message::Codec::Hevc },
            seq,
            pts_us: i64::MIN + seq as i64,
        };
        video.write(&[&h.encode()[..], &data].concat()).unwrap();
    }
    // The session works once.
    let (second, mut second_reader) = dial(rig.address(), &rig.link("f")).unwrap();
    second.send(&Message::Video { session: w.session }).unwrap();
    assert!(read_message(&mut second_reader, MAX_LEN).is_err());
    video.write(&[0xff; 20]).unwrap();
    assert!(read_message(&mut reader, MAX_LEN).is_err(), "a bad header ends the video");

    rig.wait("lost", |s| matches!(s.link, Link::Lost { .. }));
    let _phone = run(rig.phone("b"));
    rig.wait("a good phone", |s| live(s).is_some_and(|l| l.fps > 0.));
}

#[test]
fn half_open_connections_are_few() {
    let rig = Rig::new();
    let mut open: Vec<TcpStream> = (0..12).map(|_| TcpStream::connect(rig.address()).unwrap()).collect();
    let closed = open
        .iter_mut()
        .filter_map(|tcp| {
            tcp.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
            matches!(tcp.read(&mut [0]), Ok(0)).then_some(())
        })
        .count();
    assert_eq!(closed, 4);
    // Those that say nothing go after 5 seconds, then there is room.
    thread::sleep(Duration::from_millis(5200));
    let (_c, _r, first) = rig.greet(rig.phone("a").hello);
    assert!(matches!(first, Message::Welcome(_)));
}
