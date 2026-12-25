//! The window: the top bar, the picture, and what lies over it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, MouseMoveEvent, Render, Subscription, Window, div, px, transparent_black};
use lenny_engine::{Camera, Command, Crop, Engine, Link, Live, Set, Snapshot, State, Status};

use crate::assets;
use crate::cat::Cat;
use crate::help::Help;
use crate::look::{Look, Motion, Palette, Springs, TEXT, palette};
use crate::parts::{Dial, button, col, icon, logo, round_button, row, spinner, title, txt};
use crate::prefs::Prefs;
use crate::puppet::Mood;
use crate::stage::{Given, Stage};

/// Controls over the picture hide after this time without a move of the pointer.
const HIDE: Duration = Duration::from_secs(3);
/// How long a value of the user stays before the one of the phone shows again.
const MINE: Duration = Duration::from_millis(700);
pub const BAR: f32 = 48.;
/// Width of the controls.
pub const DOCK: f32 = 400.;

pub struct Lenny {
    pub engine: Arc<dyn Engine>,
    pub snap: Arc<Snapshot>,
    pub stage: Entity<Stage>,
    pub cat: Entity<Cat>,
    /// The last link was over USB, to know what to show when it is lost.
    pub was_usb: bool,
    pub springs: Springs,
    pub prefs: Prefs,
    pub dir: PathBuf,
    /// The control with the open dial.
    pub open: Option<String>,
    pub dial: Option<(String, Entity<Dial>, Subscription)>,
    pub settings: bool,
    pub details: bool,
    pub framing: bool,
    pub guide: Option<usize>,
    /// The first of two clicks on Disconnect.
    pub sure: Option<Instant>,
    /// Changes on the way to the phone, drawn at once.
    pub mine: Option<(Set, Instant)>,
    moved: Instant,
    /// A command with admin rights runs.
    pub fixing: bool,
    pub help: Help,
}

impl Lenny {
    pub fn new(
        engine: Arc<dyn Engine>,
        wakes: Receiver<()>,
        dir: PathBuf,
        // A demo has no log and asks nobody for updates.
        real: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prefs = Prefs::load(&dir);
        cx.set_global(Look(prefs.theme.palette()));
        cx.spawn(async move |this, cx| {
            while wakes.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            snap: engine.snapshot(),
            stage: cx.new(|_| Stage::new(engine.clone())),
            cat: cx.new(Cat::new),
            was_usb: false,
            engine,
            springs: Springs::default(),
            guide: (!prefs.guided).then_some(0),
            prefs,
            dir,
            open: None,
            dial: None,
            settings: false,
            details: false,
            framing: false,
            sure: None,
            mine: None,
            moved: Instant::now(),
            fixing: false,
            help: Help::default(),
        };
        if real {
            this.start_help(cx);
        }
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let snap = self.engine.snapshot();
        if let Link::Live(live) = &snap.link {
            self.was_usb = live.usb;
        }
        if !Arc::ptr_eq(&snap, &self.snap) {
            self.snap = snap;
            cx.notify();
        }
        let picture = self.engine.picture();
        self.stage.update(cx, |s, cx| {
            if picture.as_ref().map(|p| p.n) != s.picture.as_ref().map(|p| p.n) {
                s.picture = picture;
                cx.notify();
            }
        });
    }

    /// Send a change and draw it now: the phone answers a moment later.
    pub fn set(&mut self, set: Set, cx: &mut Context<Self>) {
        self.engine.send(Command::Set(set.clone()));
        let now = Instant::now();
        let mut all = match self.mine.take() {
            Some((old, when)) if now - when < MINE => old,
            _ => Set::default(),
        };
        if set.reset {
            all = Set::default();
        }
        all.zoom = set.zoom.or(all.zoom);
        all.quality = set.quality.or(all.quality);
        all.mirror = set.mirror.or(all.mirror);
        all.paused = set.paused.or(all.paused);
        all.controls.extend(set.controls);
        self.mine = Some((all, now));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MINE + Duration::from_millis(20)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// The state of the phone, with the newest changes of this window in it.
    pub fn state(&self, live: &Live) -> State {
        let mut s = live.state.clone();
        if let Some((m, when)) = &self.mine
            && when.elapsed() < MINE
        {
            s.zoom = m.zoom.unwrap_or(s.zoom);
            s.quality = m.quality.or(s.quality);
            s.mirror = m.mirror.unwrap_or(s.mirror);
            s.paused = m.paused.unwrap_or(s.paused);
            s.controls.extend(m.controls.clone());
        }
        s
    }

    pub fn save(&self) {
        self.prefs.save(&self.dir);
    }

    fn top_bar(&mut self, live: Option<&Live>, narrow: bool, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let side = 34.;
        let none = transparent_black();
        let left = row()
            .gap(px(9.))
            .child(logo(19., *p))
            .when(!narrow || live.is_none(), |el| el.child(title("Lenny", 18., p.text)));
        let right = row()
            .h_full()
            .gap(px(4.))
            .pr(px(6.))
            .when_some(live, |el, live| {
                let state = self.state(live);
                let (path, name) = if state.paused {
                    (assets::PLAY, "Show my camera again")
                } else {
                    (assets::PAUSE, "Pause, camera off")
                };
                el.child(round_button("pause", path, name, side, state.paused, none, p).on_click(cx.listener(
                    move |this, _, _, cx| this.set(Set { paused: Some(!state.paused), ..Default::default() }, cx),
                )))
                .child(
                    round_button("frame", assets::FRAME, "Frame a part of the picture", side, self.framing, none, p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.framing = !this.framing;
                            cx.notify();
                        })),
                )
                .when(!narrow, |el| {
                    el.child(round_button("mirror", assets::MIRROR, "Mirror", side, state.mirror, none, p).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.set(Set { mirror: Some(!state.mirror), ..Default::default() }, cx)
                        }),
                    ))
                    .child(
                        round_button("turn", assets::TURN, "Turn the picture", side, false, none, p).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.set(Set { rotate: Some((state.rotate + 90) % 360), ..Default::default() }, cx)
                            }),
                        ),
                    )
                })
            })
            .child(
                round_button("settings", assets::SETTINGS, "Settings", side, false, none, p)
                    .relative()
                    .children(self.dot())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings = true;
                        cx.notify();
                    })),
            )
            .when(live.is_some(), |el| el.child(self.end_button(side, p, cx)));
        let middle = row().absolute().inset_0().justify_center().children(live.map(|l| self.pill(l, narrow, p, cx)));
        div()
            .relative()
            .flex_shrink_0()
            .child(
                gpui_kit::component::TitleBar::new()
                    .h(px(BAR))
                    .pl(px(16.))
                    .bg(p.page)
                    .border_color(none)
                    .text_color(p.text)
                    .child(left)
                    .child(right),
            )
            .child(middle)
    }

    /// Two clicks: one by accident must not end a call.
    fn end_button(&mut self, side: f32, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let sure = self.sure.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        crate::parts::tap(row(), "end", if sure { "Disconnect now" } else { "Disconnect" }, transparent_black(), p)
            .h(px(side))
            .px(px(9.5))
            .gap(px(8.))
            .rounded_full()
            .child(icon(assets::POWER, side * 0.45, if sure { p.danger } else { p.text }))
            .when(sure, |el| el.child(txt("Disconnect", 13., 600, p.danger)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if sure {
                    this.sure = None;
                    this.engine.send(Command::Disconnect);
                } else {
                    this.sure = Some(Instant::now());
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(3050)).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                }
                cx.notify();
            }))
    }

    /// What stands in place of the picture.
    fn no_picture(&self, live: &Live, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.state(live).paused {
            return Some(self.paused(live, cx));
        }
        let (head, body) = match live.status {
            Status::Live if self.stage_empty(live) => ("Starting the camera", ""),
            Status::Live => return None,
            Status::CameraBusy => ("Another app has the camera", "It comes back when that app is done."),
            Status::CameraFailed => {
                ("The camera does not start", "Close other camera apps on the phone, or restart it.")
            }
            Status::TooHot => ("The phone is too hot", "Take it out of the sun or off the charger for a while."),
        };
        Some(
            col()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .when(live.status == Status::Live, |el| el.child(spinner(24., p.accent)))
                .child(title(head, 20., crate::look::white()))
                .child(txt(body, 14., 400, crate::look::on_stage().muted))
                .into_any_element(),
        )
    }

    fn paused(&self, live: &Live, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::look::on_stage();
        let seen =
            if live.state.cat { "Others see a sleeping cat" } else { "Others see \u{201c}Be right back\u{201d}" };
        if self.prefs.cat {
            self.cat.update(cx, |c, _| c.be(Mood::Sleep, 3.));
        }
        col()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .when(self.prefs.cat, |el| el.child(self.cat.clone()))
            .child(title("Your camera is off", 20., crate::look::white()))
            .child(txt(seen, 14., 400, p.muted))
            .child(button("go-on", "Go on", true, &p).mt(px(10.)).on_click(
                cx.listener(|this, _, _, cx| this.set(Set { paused: Some(false), ..Default::default() }, cx)),
            ))
            .into_any_element()
    }

    fn stage_empty(&self, _: &Live) -> bool {
        self.engine.picture().is_none()
    }

    pub fn camera<'a>(&self, live: &'a Live) -> Option<&'a Camera> {
        live.caps.cameras.iter().find(|c| c.id == live.state.camera).or(live.caps.cameras.first())
    }
}

impl Render for Lenny {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let snap = self.snap.clone();
        let live = match &snap.link {
            Link::Live(live) => Some(&**live),
            _ => None,
        };
        if live.is_none() {
            (self.framing, self.details, self.open, self.sure, self.mine) = (false, false, None, None, None);
        }
        // A window that draws its own frame has a clear border for the shadow.
        let edge = match window.window_decorations() {
            gpui_kit::Decorations::Client { .. } if !window.is_maximized() && !window.is_fullscreen() => {
                2. * window.client_inset().map_or(0., f32::from)
            }
            _ => 0.,
        };
        let room = window.viewport_size();
        let (w, h) = (f32::from(room.width) - edge, f32::from(room.height) - edge - BAR);
        let narrow = w < 620.;

        // Room next to the picture: the controls stand there. Else they lie
        // over it, and hide while the pointer rests.
        let shape = live.map_or(1., |l| {
            let c = if self.framing { Crop::default() } else { snap.crop };
            l.size.0.max(1) as f32 / l.size.1.max(1) as f32 * (c.w / c.h) as f32
        });
        let beside = w - (h * shape).min(w) >= DOCK + 48.;
        let tiny = w < 480. || h < 360.;
        let awake = self.moved.elapsed() < HIDE || self.open.is_some() || self.details;
        let given = live.map_or(Given::default(), |l| {
            let state = self.state(l);
            let camera = self.camera(l);
            Given {
                live: true,
                hidden: l.status != Status::Live || state.paused,
                size: l.size,
                crop: snap.crop,
                framing: self.framing,
                zoom: state.zoom,
                zooms: camera.map_or((1., 1.), |c| (c.zoom.min, c.zoom.max)),
                tap_focus: camera.is_some_and(|c| c.tap_focus),
                point: state.point.map(|p| (p.x, p.y)),
                out: snap.output.w as f32 / snap.output.h.max(1) as f32,
                right: if beside && !tiny { DOCK + 32. } else { 0. },
            }
        });
        self.stage.update(cx, |s, cx| {
            if s.given != given {
                s.given = given;
                cx.notify();
            }
        });

        let grow = self.springs.to("grow", if live.is_some() { 1. } else { 0. }, Motion::SCENE, window);
        let shown = self.springs.to(
            "controls",
            if live.is_some_and(|l| !self.state(l).paused) && !tiny && (awake || beside) && !self.framing {
                1.
            } else {
                0.
            },
            Motion::PART,
            window,
        );
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(grow.clamp(0., 1.))
                    .when(grow > 0.001, |el| el.child(self.stage.clone())),
            )
            .children(live.and_then(|l| self.no_picture(l, &p, cx)))
            .when(grow < 0.999, |el| el.child(self.connect(&snap, grow, w, h, &p, window, cx)))
            .when_some(live.filter(|_| shown > 0.001), |el, l| el.child(self.dock(l, beside, shown, window, cx)))
            .when(self.framing, |el| el.child(self.frame_bar(&snap, cx)))
            .when_some(live.filter(|_| self.details), |el, l| el.child(self.details_card(l, window, cx)));

        let news = if live.is_none() && self.guide.is_none() { self.news(&p, cx) } else { None };
        let bar = self.top_bar(live, narrow, &p, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(TEXT)
            .bg(p.page)
            .text_color(p.text)
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                this.cat.update(cx, |c, _| c.point_at(Some(e.position)));
                let was = this.moved.elapsed();
                this.moved = Instant::now();
                if was >= HIDE {
                    cx.notify();
                }
                // One timer at a time is enough.
                if was > Duration::from_millis(500) {
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor().timer(HIDE + Duration::from_millis(50)).await;
                            let rests = this.update(cx, |this, cx| {
                                cx.notify();
                                this.moved.elapsed() >= HIDE
                            });
                            if rests.unwrap_or(true) {
                                break;
                            }
                        }
                    })
                    .detach();
                }
            }))
            .child(bar)
            .child(body)
            .children(news)
            .children(self.panels(&snap, &p, window, cx))
            .children(self.help_page(&p, cx))
    }
}
