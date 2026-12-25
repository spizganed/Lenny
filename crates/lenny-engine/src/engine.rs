//! The state all threads share, and the life of these threads.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lenny_camera::{Camera, Error, Format};
use lenny_proto::link::Link as Uri;

use crate::pair::Tokens;
use crate::probe::Tested;
use crate::server::{HalfOpen, Session};
use crate::stage::Stage;
use crate::store::{Identity, Store};
use crate::tls::lock;
use crate::{
    ByeReason, Command, Config, Crop, Engine, Known, Link, Output, Picture, Snapshot, Usb, Wake, adb, net, output,
    probe, server, stage, store,
};

/// How long a lost phone may take to come back before the QR code shows again.
const LOST: Duration = Duration::from_secs(30);

pub type OpenCamera = Box<dyn FnMut(Format) -> Result<Box<dyn Camera>, Error> + Send>;

/// What tests replace.
pub struct Parts {
    pub ip: Ipv4Addr,
    pub usb: bool,
    pub camera: OpenCamera,
    /// `None` tests those of this machine.
    pub decoders: Option<Tested>,
}

impl Default for Parts {
    fn default() -> Self {
        Self { ip: Ipv4Addr::UNSPECIFIED, usb: true, camera: Box::new(output::open), decoders: None }
    }
}

pub struct Shared {
    pub name: String,
    pub app_version: String,
    pub identity: Identity,
    pub stage: Stage,
    pub half_open: HalfOpen,
    /// The connection to adb, to end the wait on it.
    pub adb: Mutex<Option<TcpStream>>,
    /// `None` until the test is done.
    decoders: Mutex<Option<Tested>>,
    wake: Wake,
    inner: Mutex<Inner>,
    /// What the UI sees. Apart from `inner`, which may wait for the disk.
    shown: Mutex<Arc<Snapshot>>,
    stop: Mutex<bool>,
    stopped: Condvar,
}

pub struct Inner {
    pub snap: Snapshot,
    pub phase: Phase,
    pub tokens: Tokens,
    pub store: Store,
    pub lost_at: Option<Instant>,
}

/// One phone at a time.
pub enum Phase {
    Free,
    Asking { n: u64, id: String, answer: Option<bool> },
    Live(Arc<Session>),
}

impl Inner {
    pub fn is_live(&self, session: &Arc<Session>) -> bool {
        matches!(&self.phase, Phase::Live(s) if Arc::ptr_eq(s, session))
    }

    /// Writes what changed to disk.
    pub fn save(&mut self) {
        let phones = &self.store.saved.phones;
        self.snap.known = phones.iter().map(|p| Known { id: p.id.clone(), name: p.name.clone() }).collect();
        if let Err(e) = self.store.save() {
            log::error!("settings are not saved: {e}");
            self.snap.problem = Some(format!("Lenny cannot save its settings: {e}"));
        }
    }
}

impl Shared {
    /// Changes the state. The UI hears of it if it looks different after.
    pub fn with<R>(&self, change: impl FnOnce(&mut Inner) -> R) -> R {
        let mut inner = lock(&self.inner);
        let result = change(&mut inner);
        let mut shown = lock(&self.shown);
        let changed = **shown != inner.snap;
        if changed {
            *shown = Arc::new(inner.snap.clone());
        }
        drop((shown, inner));
        if changed {
            self.wake();
        }
        result
    }

    /// Never waits for the disk, as [`Shared::with`] may.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        lock(&self.shown).clone()
    }

    pub fn wake(&self) {
        (self.wake)();
    }

    /// Before the test is done only the CPU, which always works.
    pub fn decoders(&self) -> Tested {
        lock(&self.decoders).clone().unwrap_or_default()
    }

    pub fn stopping(&self) -> bool {
        *lock(&self.stop)
    }

    /// Shorter when the engine stops.
    pub fn sleep(&self, time: Duration) {
        let stop = lock(&self.stop);
        drop(self.stopped.wait_timeout_while(stop, time, |stop| !*stop));
    }

    /// Also needed at once when a token is used.
    pub fn renew_link(&self) {
        let addresses = net::addresses();
        self.with(|i| {
            let token = i.tokens.current(Instant::now());
            let uri = Uri {
                hosts: &addresses,
                port: i.snap.port,
                token: Some(token),
                fingerprint: &self.identity.fingerprint,
                name: &self.name,
            };
            i.snap.pair_uri = uri.to_uri();
            i.snap.addresses = addresses;
            if i.lost_at.is_some_and(|t| t.elapsed() > LOST) {
                i.lost_at = None;
                if matches!(i.snap.link, Link::Lost { .. }) {
                    i.snap.link = Link::Waiting;
                    self.stage.change(|s| s.rest = None);
                }
            }
        });
    }
}

struct Running {
    shared: Arc<Shared>,
    commands: Sender<Option<Command>>,
    threads: Vec<JoinHandle<()>>,
    port: Arc<AtomicU16>,
}

pub fn start(config: Config, wake: Wake, parts: Parts) -> Arc<dyn Engine> {
    let (identity, unsaved) = store::identity(&config.data_dir);
    let store = Store::open(&config.data_dir);
    let output = tidy_output(store.saved.output);
    let snap = Snapshot {
        output,
        port: config.port,
        problem: unsaved.map(|e| format!("Lenny cannot save its settings: {e}")),
        ..Snapshot::default()
    };
    let mut inner = Inner { snap, phase: Phase::Free, tokens: Tokens::default(), store, lost_at: None };
    inner.save();
    let shared = Arc::new(Shared {
        name: config.name,
        app_version: config.app_version,
        identity,
        stage: Stage::new(output),
        half_open: HalfOpen::default(),
        adb: Mutex::new(None),
        decoders: Mutex::new(parts.decoders),
        wake,
        shown: Mutex::new(Arc::new(inner.snap.clone())),
        inner: Mutex::new(inner),
        stop: Mutex::new(false),
        stopped: Condvar::new(),
    });
    shared.renew_link();
    log::info!(
        "Lenny {} on {} {}, FFmpeg {}, {} known phones, output {output:?}",
        shared.app_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        ffmpeg_version(),
        shared.with(|i| i.snap.known.len())
    );

    let (commands, inbox) = mpsc::channel::<Option<Command>>();
    let port = Arc::new(AtomicU16::new(0));
    let mut threads = vec![];
    type Work = Box<dyn FnOnce(&Arc<Shared>) + Send>;
    let mut run = |name: &str, work: Work| {
        let shared = shared.clone();
        let thread = thread::Builder::new().name(name.into()).spawn(move || work(&shared));
        threads.push(thread.expect("the system can start a thread"));
    };
    run(
        "commands",
        Box::new(move |shared| {
            while let Ok(Some(command)) = inbox.recv() {
                obey(shared, command);
            }
        }),
    );
    run("camera", Box::new(move |shared| stage::feed_camera(shared, parts.camera)));
    run("obs", Box::new(|shared| stage::feed_obs(shared)));
    run("preview", Box::new(|shared| stage::draw_preview(shared)));
    let dir = config.data_dir;
    run(
        "decoders",
        Box::new(move |shared| {
            if lock(&shared.decoders).is_none() {
                let tested = probe::test(shared, &dir);
                tested.report.iter().for_each(|line| log::info!("decoder {line}"));
                *lock(&shared.decoders) = Some(tested);
            }
        }),
    );
    run(
        "upkeep",
        Box::new(|shared| {
            while !shared.stopping() {
                shared.renew_link();
                shared.sleep(Duration::from_secs(2));
            }
        }),
    );
    let bound = port.clone();
    run(
        "listen",
        Box::new(move |shared| {
            let Some(listener) = bind(shared, SocketAddr::from((parts.ip, config.port))) else { return };
            let port = listener.local_addr().map_or(config.port, |a| a.port());
            log::info!("listening on port {port}");
            bound.store(port, Ordering::SeqCst);
            shared.with(|i| i.snap.port = port);
            shared.renew_link();
            thread::scope(|s| {
                match UdpSocket::bind((parts.ip, port)) {
                    Ok(socket) => drop(s.spawn(move || net::answer(shared, &socket, port))),
                    Err(e) => log::warn!("phones cannot find this computer by themselves: {e}"),
                }
                if parts.usb {
                    s.spawn(move || adb::watch(shared, port));
                }
                server::listen(shared, &listener);
            });
        }),
    );
    Arc::new(Running { shared, commands, threads, port })
}

/// Waits while another program has the port.
fn bind(shared: &Shared, address: SocketAddr) -> Option<TcpListener> {
    let mut problem = None;
    while !shared.stopping() {
        match TcpListener::bind(address) {
            Ok(listener) => {
                shared.with(|i| {
                    if i.snap.problem == problem {
                        i.snap.problem = None;
                    }
                });
                return Some(listener);
            }
            Err(e) => {
                let text = match e.kind() {
                    std::io::ErrorKind::AddrInUse => {
                        format!("Port {} is in use. Is Lenny open twice?", address.port())
                    }
                    _ => format!("Lenny cannot listen on port {}: {e}", address.port()),
                };
                if problem.as_ref() != Some(&text) {
                    log::error!("{text}");
                }
                problem = Some(text);
                shared.with(|i| i.snap.problem.clone_from(&problem));
                shared.sleep(Duration::from_secs(2));
            }
        }
    }
    None
}

fn obey(shared: &Arc<Shared>, command: Command) {
    let live = || {
        shared.with(|i| match &i.phase {
            Phase::Live(session) => Some(session.clone()),
            _ => None,
        })
    };
    let answer = |allow| {
        shared.with(|i| {
            if let Phase::Asking { answer, .. } = &mut i.phase {
                *answer = Some(allow);
            }
        });
    };
    match command {
        Command::Allow => answer(true),
        Command::Deny => answer(false),
        Command::Disconnect => {
            if let Some(session) = live() {
                session.end(ByeReason::User);
            }
        }
        Command::Set(set) => {
            if let Some(session) = live() {
                session.set(set);
            }
        }
        Command::Forget(id) => {
            shared.with(|i| {
                i.store.saved.phones.retain(|p| p.id != id);
                i.save();
            });
            if let Some(session) = live().filter(|s| s.id == id) {
                session.end(ByeReason::User);
            }
        }
        Command::Output(output) => {
            let output = tidy_output(output);
            log::info!("output {output:?}");
            shared.with(|i| {
                i.snap.output = output;
                i.store.saved.output = output;
                i.save();
            });
            shared.stage.change(|s| s.output = output);
        }
        Command::Crop(crop) => {
            let crop = tidy_crop(crop);
            shared.with(|i| i.snap.crop = crop);
            shared.stage.change(|s| s.crop = crop);
        }
        Command::Sprites(sprites) => shared.stage.change(|s| s.sprites = sprites.into()),
        Command::Preview(size) => {
            shared.stage.change(|s| s.preview = size.map(|(w, h)| (w.clamp(16, 4096), h.clamp(16, 4096))));
        }
        Command::CheckCamera => shared.stage.change(|s| s.check = true),
    }
}

/// NV12 needs even sizes.
fn tidy_output(o: Output) -> Output {
    Output { w: o.w.clamp(160, 3840) & !1, h: o.h.clamp(160, 3840) & !1, fps: o.fps.clamp(5, 120), fit: o.fit }
}

pub fn tidy_crop(c: Crop) -> Crop {
    if ![c.x, c.y, c.w, c.h].iter().all(|v| v.is_finite()) {
        return Crop::default();
    }
    let (w, h) = (c.w.clamp(0.05, 1.), c.h.clamp(0.05, 1.));
    Crop { x: c.x.clamp(0., 1. - w), y: c.y.clamp(0., 1. - h), w, h }
}

fn ffmpeg_version() -> String {
    let v = ffmpeg_next::codec::version();
    format!("libavcodec {}.{}.{}", v >> 16, v >> 8 & 0xff, v & 0xff)
}

impl Engine for Running {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.shared.snapshot()
    }

    fn picture(&self) -> Option<Arc<Picture>> {
        self.shared.stage.picture()
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(Some(command));
    }

    fn facts(&self) -> Vec<(String, String)> {
        let s = self.snapshot();
        let mut facts = vec![
            ("Lenny", self.shared.app_version.clone()),
            ("System", format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)),
            ("FFmpeg", ffmpeg_version()),
            ("Port", s.port.to_string()),
            ("Local addresses", s.addresses.len().to_string()),
            ("Known phones", s.known.len().to_string()),
            ("Camera", format!("{:?}", s.camera)),
            ("Output", format!("{:?}", s.output)),
            ("Problem", s.problem.clone().unwrap_or("none".into())),
        ];
        let usb = match &s.usb {
            Usb::Ready { .. } => "Ready".into(),
            other => format!("{other:?}"),
        };
        facts.push(("USB", usb));
        match lock(&self.shared.decoders).as_ref() {
            None => facts.push(("Decoder", "test still runs".into())),
            Some(tested) => facts.extend(tested.report.iter().map(|line| ("Decoder", line.clone()))),
        }
        match &s.link {
            Link::Waiting => facts.push(("Phone", "none".into())),
            Link::Asking { .. } => facts.push(("Phone", "asks".into())),
            Link::Connecting { .. } => facts.push(("Phone", "connecting".into())),
            Link::Lost { .. } => facts.push(("Phone", "lost".into())),
            Link::Live(l) => {
                let (m, way) = (l.state.mode, if l.usb { "USB" } else { "network" });
                facts.push(("Phone", format!("live over {way}, {:?}, {:?}", l.status, l.phone)));
                facts.push(("Mode", format!("{}x{} {} fps {:?}", m.w, m.h, m.fps, l.state.codec)));
                facts.push(("Picture", format!("{:?} {} fps {} kbit/s", l.size, l.fps, l.kbps)));
                facts.push(("Delay", format!("{} ms, {}", l.delay_ms, l.decoder)));
            }
        }
        facts.into_iter().map(|(name, value)| (name.into(), value)).collect()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        *lock(&self.shared.stop) = true;
        self.shared.stopped.notify_all();
        let live = self.shared.with(|i| match std::mem::replace(&mut i.phase, Phase::Free) {
            Phase::Live(session) => Some(session),
            _ => None,
        });
        let _ = self.commands.send(None);
        self.shared.stage.change(|s| s.stop = true);
        if let Some(adb) = lock(&self.shared.adb).take() {
            let _ = adb.shutdown(std::net::Shutdown::Both);
        }
        // Ends the waits of the two sockets.
        let port = self.port.load(Ordering::SeqCst);
        if port != 0 {
            let here = SocketAddr::from((IpAddr::from(Ipv4Addr::LOCALHOST), port));
            let _ = TcpStream::connect_timeout(&here, Duration::from_millis(500));
            let _ = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|s| s.send_to(b"", here));
        }
        if let Some(session) = live {
            session.end(ByeReason::Closing);
            session.wait_closed(Duration::from_millis(500));
        }
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
