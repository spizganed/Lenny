//! The window: the top bar, the picture, and what lies over it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, KeyDownEvent, MouseMoveEvent, Render, Subscription, Window, div, px,
    transparent_black,
};
use lenny_engine::{Camera, Command, Engine, Link, Live, Set, Snapshot, State, Status};

use crate::assets;
use crate::cat::{Cat, Changed, Yard};
use crate::help::Help;
use crate::live::{Do, PANEL, ROOMY};
use crate::look::{Look, Motion, Palette, Springs, TEXT, cobalt, palette, white};
use crate::parts::{Slider, button, col, icon, logo, round_button, row, spinner, tap, title, txt};
use crate::prefs::Prefs;
use crate::puppet::Mood;
use crate::settings::Section;
use crate::stage::{Given, Stage};

/// How long a value of the user stays before the one of the phone shows again.
const MINE: Duration = Duration::from_millis(700);
pub const BAR: f32 = 48.;
/// The bar with the numbers.
pub const STATUS: f32 = 28.;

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
    /// By control, with the values it stands on.
    pub sliders: HashMap<String, (Vec<f64>, Entity<Slider>, Subscription)>,
    /// The controls lie over the picture, in a small window.
    pub over: bool,
    pub settings: bool,
    pub section: Section,
    pub phones_open: Option<bool>,
    /// The first of two clicks on Forget.
    pub sure_phone: Option<String>,
    focus: FocusHandle,
    pub framing: bool,
    pub guide: Option<usize>,
    /// The first of two clicks on Disconnect.
    pub sure: Option<Instant>,
    /// Changes on the way to the phone, drawn at once.
    pub mine: Option<(Set, Instant)>,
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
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
        let cat = cx.new(|cx| Cat::new(engine.clone(), cx));
        cx.subscribe(&cat, |_, _, _: &Changed, cx| cx.notify()).detach();
        let mut this = Self {
            snap: engine.snapshot(),
            stage: cx.new(|_| Stage::new(engine.clone())),
            cat,
            was_usb: false,
            engine,
            springs: Springs::default(),
            guide: (!prefs.guided).then_some(0),
            prefs,
            dir,
            sliders: HashMap::new(),
            over: false,
            settings: false,
            section: Section::default(),
            phones_open: None,
            sure_phone: None,
            focus,
            framing: false,
            sure: None,
            mine: None,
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
            if self.guide.take().is_some() && !self.prefs.guided {
                self.prefs.guided = true;
                self.save();
            }
        } else if matches!(snap.link, Link::Asking { .. }) {
            // Never hide an incoming pairing prompt behind the first-run guide.
            self.guide = None;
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

    fn top_bar(
        &mut self,
        live: Option<&Live>,
        narrow: bool,
        p: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let side = 32.;
        let none = transparent_black();
        let csd = cfg!(windows) || matches!(window.window_decorations(), gpui_kit::Decorations::Client { .. });
        let left = row()
            .gap(px(9.))
            .child(logo(19., *p))
            .when(!narrow || live.is_none(), |el| el.child(title("Lenny", 17., p.text)));
        let right = row()
            .h_full()
            .gap(px(4.))
            .when(!csd, |el| el.pr(px(6.)))
            .when_some(live, |el, live| {
                let paused = self.state(live).paused;
                let (path, name) = if paused { (assets::PLAY, "Go on") } else { (assets::PAUSE, "Pause") };
                let (back, front) = if paused { (cobalt(), white()) } else { (p.control, p.text) };
                el.child(
                    tap(row(), "pause", name, back, p)
                        .occlude()
                        .border_1()
                        .border_color(p.border)
                        .h(px(side))
                        .px(px(12.))
                        .mr(px(4.))
                        .gap(px(8.))
                        .rounded_full()
                        .child(icon(path, 15., front))
                        .when(!narrow, |el| el.child(txt(name, 13., 600, front)))
                        .on_click(cx.listener(|this, _, _, cx| this.act(Do::Pause, cx))),
                )
                .child(
                    round_button("panel", assets::PANEL, "Controls (H)", side, false, none, p)
                        .occlude()
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_panel(window, cx))),
                )
            })
            .child(
                round_button("settings", assets::SETTINGS, "Settings", side, false, none, p)
                    .occlude()
                    .relative()
                    .children(self.dot())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings = true;
                        cx.notify();
                    })),
            )
            .when(live.is_some(), |el| el.child(self.end_button(side, p, cx)))
            .when(csd, |el| el.child(div().w(px(1.)).h(px(18.)).mx(px(4.)).bg(p.border)));
        div().relative().flex_shrink_0().child(
            gpui_kit::component::TitleBar::new()
                .h(px(BAR))
                .pl(px(16.))
                .bg(p.panel)
                .border_color(p.border)
                .text_color(p.text)
                .child(left)
                .child(right),
        )
    }

    pub fn toggle_panel(&mut self, window: &Window, cx: &mut Context<Self>) {
        if f32::from(window.viewport_size().width) < ROOMY {
            self.over = !self.over;
        } else {
            self.prefs.panel = !self.prefs.panel;
            self.save();
        }
        cx.notify();
    }

    /// `KEYS` in settings.rs lists them.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        match key {
            "f11" => return window.toggle_fullscreen(),
            "enter" if matches!(self.snap.link, Link::Asking { .. }) => {
                self.engine.send(Command::Allow);
                return;
            }
            "escape" if matches!(self.snap.link, Link::Asking { .. }) => {
                self.engine.send(Command::Deny);
                return;
            }
            "," if m.control || m.platform => self.settings = !self.settings,
            "escape" if self.leave_help_page() => {}
            "escape" if self.guide.is_some() && self.prefs.guided => self.guide = None,
            "escape" if self.settings => self.settings = false,
            "escape" if self.framing => self.framing = false,
            "escape" if self.cat.update(cx, |c, cx| c.calm(cx)) => {}
            "escape" if self.over => self.over = false,
            "escape" if window.is_fullscreen() => return window.toggle_fullscreen(),
            _ if m.control || m.alt || m.platform || self.settings || self.guide.is_some() => return,
            "+" | "=" => return self.act(Do::Zoom(1.1), cx),
            "-" => return self.act(Do::Zoom(1. / 1.1), cx),
            // The others are switches: a key that is held must not flicker.
            _ if e.is_held => return,
            "h" => return self.toggle_panel(window, cx),
            "t" => return self.cat.update(cx, |c, cx| c.toggle_menu(cx)),
            "p" => return self.act(Do::Pause, cx),
            "m" => return self.act(Do::Mirror, cx),
            "r" => return self.act(Do::Rotate, cx),
            "c" => return self.act(Do::Crop, cx),
            "l" => return self.act(Do::Light, cx),
            "f" => return self.act(Do::Flip, cx),
            "0" => return self.act(Do::Reset, cx),
            _ => match key.parse::<usize>() {
                Ok(n) if n > 0 => return self.act(Do::Lens(n - 1), cx),
                _ => return,
            },
        }
        cx.notify();
    }

    /// Two clicks: one by accident must not end a call.
    fn end_button(&mut self, side: f32, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let sure = self.sure.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        crate::parts::tap(row(), "end", if sure { "Disconnect now" } else { "Disconnect" }, transparent_black(), p)
            .occlude()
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
    fn no_picture(&mut self, live: &Live, right: f32, p: &Palette, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let paused_target = if self.state(live).paused { 1. } else { 0. };
        let paused_t = self.springs.to("paused", paused_target, Motion::FADE, window);
        if paused_t > 0.005 {
            return Some(self.paused(live, right, paused_t, cx));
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
                .right(px(right))
                .items_center()
                .justify_center()
                .gap(px(8.))
                .when(live.status == Status::Live, |el| el.child(spinner(24., p.accent)))
                .child(title(head, 20., crate::look::white()))
                .child(txt(body, 14., 400, crate::look::on_stage().muted))
                .into_any_element(),
        )
    }

    fn paused(&self, live: &Live, right: f32, shown: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::look::on_stage();
        let seen =
            if live.state.cat { "Others see a sleeping cat" } else { "Others see \u{201c}Be right back\u{201d}" };
        if self.prefs.cat {
            self.cat.update(cx, |c, _| c.be(Mood::Sleep, 3.));
        }
        col()
            .absolute()
            .inset_0()
            .right(px(right))
            .mt(px(10. * (1. - shown)))
            .opacity(shown.clamp(0., 1.))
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
            (self.framing, self.over, self.sure, self.mine) = (false, false, None, None);
        }
        // A button that had the focus is gone: the keys must still work.
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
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

        // The controls stand beside the picture. In a small window they lie over it, when asked for.
        let roomy = w >= ROOMY;
        let panel = if live.is_some() && if roomy { self.prefs.panel } else { self.over } { 1. } else { 0. };
        let right = if roomy { PANEL * panel } else { 0. };
        let panel = self.springs.to("panel", panel, Motion::PART, window);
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
                right,
            }
        });
        self.stage.update(cx, |s, cx| {
            if s.given != given {
                s.given = given;
                cx.notify();
            }
        });

        let grow = self.springs.to("grow", if live.is_some() { 1. } else { 0. }, Motion::SCENE, window);
        let is_live_ok = live.is_some_and(|l| l.status == Status::Live && !self.state(l).paused);
        let roams = is_live_ok && self.prefs.cat && !self.framing;
        if !roams {
            self.cat.update(cx, |c, _| c.leave());
        }
        let frame_on = self.framing && is_live_ok;
        let frame_t = self.springs.to("frame-bar", if frame_on { 1. } else { 0. }, Motion::PART, window);
        let hud_on = !self.framing && panel < 0.05 && is_live_ok && w >= 420.;
        let hud_t = self.springs.to("hud", if hud_on { 1. } else { 0. }, Motion::PART, window);
        let badge_on = !self.framing && panel >= 0.05 && snap.crop != lenny_engine::Crop::default() && is_live_ok;
        let badge_t = self.springs.to("crop-badge", if badge_on { 1. } else { 0. }, Motion::PART, window);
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
            .children(live.and_then(|l| self.no_picture(l, right, &p, window, cx)))
            .when(grow < 0.999, |el| el.child(self.connect(&snap, grow, w, h, &p, window, cx)))
            // It runs on the picture, below the controls.
            .when(roams, |el| {
                let stage = self.stage.read(cx);
                let yard = Yard { seen: stage.seen.clone(), laser: stage.laser.clone() };
                self.cat.update(cx, |c, _| c.roam(yard));
                el.child(div().absolute().inset_0().child(self.cat.clone()))
            })
            .when(frame_t > 0.005, |el| el.child(self.frame_bar(&snap, right, frame_t, cx)))
            .when_some(live.filter(|_| hud_t > 0.005), |el, l| el.child(self.quick_hud(l, &snap, hud_t, cx)))
            .when(badge_t > 0.005, |el| el.child(self.crop_badge(right, badge_t, cx)))
            .when_some(live.filter(|_| panel > 0.001), |el, l| el.child(self.side_panel(l, panel, &p, window, cx)));
        let status = live.filter(|_| h > 300.).map(|l| self.status_bar(l, &snap, w, &p, cx));

        let news = if live.is_none() && self.guide.is_none() { self.news(&p, cx) } else { None };
        let bar = self.top_bar(live, narrow, &p, window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(TEXT)
            .bg(p.page)
            .text_color(p.text)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                this.cat.update(cx, |c, _| c.point_at(Some(e.position)));
            }))
            .child(bar)
            .child(body)
            .children(status)
            .children(news)
            .children(self.panels(&snap, &p, window, cx))
            .children(self.help_page(&p, cx))
    }
}
