//! A made-up phone, to try the window without one: `lenny --demo`,
//! `--demo=portrait`, `--demo=turn` (turns every few seconds), `--demo=ask`,
//! `--demo=wait`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lenny_engine::*;

pub struct Demo {
    shared: Arc<Shared>,
}

struct Shared {
    snap: Mutex<Arc<Snapshot>>,
    picture: Mutex<Option<Arc<Picture>>>,
    preview: Mutex<Option<(u32, u32)>>,
    wake: Wake,
    kind: String,
}

fn control(id: &str, label: &str, auto: bool, kind: Kind) -> Control {
    Control { id: id.into(), label: label.into(), auto, kind }
}

fn live(portrait: bool) -> Live {
    let range = |min, max, step, log| Kind::Range { min, max, step, log };
    let back = Camera {
        id: "4".into(),
        label: "Back".into(),
        facing: Facing::Back,
        stops: vec![0.6, 1., 2.],
        zoom: Range { min: 0.6, max: 10. },
        pan: false,
        tap_focus: true,
        modes: vec![],
        controls: vec![
            control("ev", "Brightness", true, range(-2., 2., 1. / 6., false)),
            control("iso", "ISO", true, range(50., 12800., 1., true)),
            control("shutter", "Shutter", true, range(125., 33333., 1., true)),
            control("focus", "Focus", true, range(0., 10., 0.25, false)),
            control(
                "white",
                "Colour",
                true,
                Kind::Choice { options: ["Bulb", "Tube", "Daylight", "Cloudy", "Shade"].map(String::from).into() },
            ),
            control("torch", "Light", false, Kind::Toggle),
        ],
    };
    let front =
        Camera { id: "1".into(), label: "Front".into(), facing: Facing::Front, stops: vec![1.], ..back.clone() };
    let auto = |value| Value { auto: true, value };
    Live {
        name: "Phone (3a)".into(),
        usb: false,
        caps: Caps { cameras: vec![back, front] },
        state: State {
            ack: 0,
            camera: "4".into(),
            quality: Some(Quality::Balanced),
            mode: Mode { w: 1920, h: 1080, fps: 30 },
            codec: Codec::Hevc,
            kbps: 10_000,
            zoom: 1.,
            pan: Point { x: 0.5, y: 0.5 },
            point: None,
            controls: BTreeMap::from([
                ("ev".into(), auto(0.)),
                ("iso".into(), auto(400.)),
                ("shutter".into(), auto(10_000.)),
                ("focus".into(), auto(2.)),
                ("white".into(), auto(2.)),
                ("torch".into(), Value { auto: false, value: 0. }),
            ]),
            off: vec![],
            mirror: false,
            rotate: 0,
            lock_turn: false,
            paused: false,
            cat: true,
        },
        status: Status::Live,
        phone: Some(Phone { battery: 81, charging: false, thermal: 0 }),
        size: if portrait { (1080, 1920) } else { (1920, 1080) },
        fps: 30.,
        kbps: 9_600,
        delay_ms: 24,
        decoder: "NVDEC".into(),
        notice: None,
    }
}

impl Demo {
    pub fn start(kind: &str, wake: Wake) -> Arc<dyn Engine> {
        let snap = Snapshot {
            link: match kind {
                "ask" => Link::Asking { name: "Phone (3a)".into() },
                "wait" | "many" => Link::Waiting,
                _ => Link::Live(Box::new(live(kind == "portrait"))),
            },
            pair_uri: "lenny://c?v=2&p=47474&f=47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU&h=192.0.2.20&t=q80AAAAAAAAAAAAAAAAAAA&n=demo".into(),
            addresses: vec!["192.0.2.20".parse().unwrap()],
            port: 47474,
            usb: Usb::Ready { name: "Phone (3a)".into() },
            known: (0..if kind == "many" { 14 } else { 1 })
                .map(|i| Known {
                    id: i.to_string(),
                    name: if i == 0 { "Phone (3a)".into() } else { format!("Phone {i}") },
                })
                .collect(),
            camera: CameraStatus::Ready,
            ..Default::default()
        };
        let shared = Arc::new(Shared {
            snap: Mutex::new(Arc::new(snap)),
            picture: Mutex::default(),
            preview: Mutex::default(),
            wake,
            kind: kind.into(),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::spawn(move || {
            let start = Instant::now();
            let mut n = 0;
            while let Some(s) = weak.upgrade() {
                n += 1;
                s.tick(n, start.elapsed().as_secs_f32());
                std::thread::sleep(Duration::from_millis(33));
            }
        });
        Arc::new(Self { shared })
    }
}

impl Shared {
    fn change(&self, f: impl FnOnce(&mut Snapshot)) {
        let mut snap = self.snap.lock().unwrap();
        let mut new = (**snap).clone();
        f(&mut new);
        *snap = Arc::new(new);
        drop(snap);
        (self.wake)();
    }

    fn tick(&self, n: u64, t: f32) {
        if n.is_multiple_of(30) {
            self.change(|s| {
                if let Link::Live(l) = &mut s.link {
                    l.delay_ms = 22 + (n / 30 % 5) as u32;
                }
            });
        }
        if self.kind == "turn" && n.is_multiple_of(120) {
            self.change(|s| {
                if let Link::Live(l) = &mut s.link {
                    l.size = (l.size.1, l.size.0);
                }
            });
        }
        let snap = self.snap.lock().unwrap().clone();
        let (Link::Live(live), Some(room)) = (&snap.link, *self.preview.lock().unwrap()) else { return };
        let fit = (room.0 as f32 / live.size.0 as f32).min(room.1 as f32 / live.size.1 as f32).min(0.5);
        let (w, h) = ((live.size.0 as f32 * fit) as u32, (live.size.1 as f32 * fit) as u32);
        *self.picture.lock().unwrap() = Some(Arc::new(Picture { w, h, bgra: scene(w, h, t), n }));
        (self.wake)();
    }
}

/// Somebody at sunset, waving slowly.
fn scene(w: u32, h: u32, t: f32) -> Vec<u8> {
    let (fw, fh) = (w as f32, h as f32);
    let unit = fw.min(fh);
    let sway = (t * 0.8).sin() * unit * 0.03;
    let head = (fw / 2. + sway, fh * 0.52, unit * 0.2);
    let sun = (fw * 0.76, fh * 0.24, unit * 0.12);
    let inside = |(cx, cy, r): (f32, f32, f32), x: f32, y: f32| (x - cx).powi(2) + (y - cy).powi(2) < r * r;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (x, y) = (x as f32, y as f32);
            let v = y / fh;
            let body = (fw / 2. + sway * 0.5, fh * 1.12, unit * 0.46);
            let rgb = if inside(head, x, y) {
                [217., 169., 138.]
            } else if inside(body, x, y) {
                [62., 74., 89.]
            } else if inside(sun, x, y) {
                [255., 244., 220.]
            } else {
                [191. - 40. * v, 212. - 90. * v, 230. - 130. * v]
            };
            out.extend_from_slice(&[rgb[2] as u8, rgb[1] as u8, rgb[0] as u8, 255]);
        }
    }
    out
}

impl Engine for Demo {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.shared.snap.lock().unwrap().clone()
    }

    fn picture(&self) -> Option<Arc<Picture>> {
        self.shared.picture.lock().unwrap().clone()
    }

    fn send(&self, command: Command) {
        let portrait = self.shared.kind == "portrait";
        match command {
            Command::Preview(size) => *self.shared.preview.lock().unwrap() = size,
            Command::Allow => self.shared.change(|s| s.link = Link::Live(Box::new(live(portrait)))),
            Command::Deny | Command::Disconnect => self.shared.change(|s| s.link = Link::Waiting),
            Command::Output(o) => self.shared.change(|s| s.output = o),
            Command::Crop(c) => self.shared.change(|s| s.crop = c),
            Command::Forget(id) => self.shared.change(|s| s.known.retain(|k| k.id != id)),
            Command::CheckCamera | Command::Sprites(_) => {}
            Command::Set(set) => self.shared.change(|s| {
                let Link::Live(l) = &mut s.link else { return };
                let st = &mut l.state;
                if set.reset {
                    st.point = None;
                    for (id, v) in &mut st.controls {
                        v.auto = id != "torch";
                    }
                }
                if let Some(z) = set.zoom {
                    st.zoom = z;
                }
                if let Some(c) = set.camera {
                    (st.camera, st.zoom, st.point) = (c, 1., None);
                }
                if let Some(q) = set.quality {
                    st.quality = Some(q);
                    (st.mode, st.kbps) = match q {
                        Quality::Fast => (Mode { w: 1280, h: 720, fps: 30 }, 5_000),
                        Quality::Balanced => (Mode { w: 1920, h: 1080, fps: 30 }, 10_000),
                        Quality::Best => (Mode { w: 3840, h: 2160, fps: 30 }, 35_000),
                    };
                }
                if set.point.is_some() {
                    st.point = set.point;
                }
                if set.controls.get("focus").is_some_and(|f| f.auto) {
                    st.point = None;
                }
                st.controls.extend(set.controls);
                st.mirror = set.mirror.unwrap_or(st.mirror);
                st.lock_turn = set.lock_turn.unwrap_or(st.lock_turn);
                st.paused = set.paused.unwrap_or(st.paused);
                if let Some(r) = set.rotate {
                    if (r / 90) % 2 != (st.rotate / 90) % 2 {
                        l.size = (l.size.1, l.size.0);
                    }
                    st.rotate = r;
                }
            }),
        }
    }
}
