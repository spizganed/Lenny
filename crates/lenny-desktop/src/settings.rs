//! Settings the way a PC shows them: sections on the left, one page on the
//! right, the name of a setting on the left and what to change on the right.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, SharedString, Stateful, Window, div, px, transparent_black};
use lenny_engine::{CameraStatus, Command, Fit, Output, Snapshot};

use crate::app::{BAR, Lenny};
use crate::assets;
use crate::background;
use crate::look::{Look, Motion, Palette, Theme};
use crate::parts::{col, icon, round_button, row, segments, small, switch, tap, title, txt};
use crate::prefs::Prefs;

const SIZES: [(u32, u32, &str); 3] = [(1280, 720, "720p"), (1920, 1080, "1080p"), (3840, 2160, "4K")];
const KEYS: [(&str, &str); 15] = [
    ("P", "Pause, or go on"),
    ("M", "Mirror"),
    ("R", "Rotate by 90°"),
    ("C", "Pick the part that others see"),
    ("F", "Next camera"),
    ("L", "Light of the phone"),
    ("1 2 3", "Lenses"),
    ("+ −", "Zoom, or the mouse wheel on the picture"),
    ("0", "Everything back to Auto"),
    ("Click", "Focus there"),
    ("T", "Toys for the cat"),
    ("H", "Hide the controls"),
    ("F11", "Full screen"),
    ("Ctrl ,", "Settings"),
    ("Esc", "Close, or back"),
];

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Section {
    #[default]
    General,
    Camera,
    Phones,
    Keys,
    Updates,
    Help,
}

impl Section {
    const ALL: [(Self, &'static str, &'static str); 6] = [
        (Self::General, "General", assets::SLIDERS),
        (Self::Camera, "Camera", assets::VIDEO),
        (Self::Phones, "Devices", assets::PHONE),
        (Self::Keys, "Shortcuts", assets::KEYS),
        (Self::Updates, "Updates", assets::REFRESH),
        (Self::Help, "Help", assets::INFO),
    ];
}

/// One setting. What changes it comes as a child, at the right.
pub fn line(name: impl Into<SharedString>, about: impl Into<SharedString>, p: &Palette) -> Div {
    let about = about.into();
    row().flex_wrap().min_h(px(60.)).py(px(10.)).gap(px(10.)).border_b_1().border_color(p.border).child(
        col()
            .flex_1()
            .min_w(px(180.))
            .gap(px(2.))
            .child(txt(name, 15., 500, p.text))
            .when(!about.is_empty(), |el| el.child(txt(about, 13., 400, p.muted))),
    )
}

impl Lenny {
    /// Choices in a row. `wide`: `None` fills the place.
    #[allow(clippy::too_many_arguments)]
    pub fn pick(
        &mut self,
        id: &'static str,
        items: Vec<SharedString>,
        on: usize,
        wide: Option<f32>,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
    ) -> Div {
        let at = self.springs.to(id, on as f32, Motion::PART, window);
        let this = cx.entity();
        div()
            .p(px(3.))
            .rounded_full()
            .bg(p.control)
            .when_some(wide, |el, w| el.w(px(w)).flex_shrink_0())
            .child(segments(id, items, Some(on), at, 30., p, move |i, _, cx| this.update(cx, |t, cx| choose(t, i, cx))))
    }

    #[allow(clippy::too_many_arguments)]
    fn turn(
        &mut self,
        id: &'static str,
        name: &'static str,
        on: bool,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: fn(&mut Prefs),
    ) -> Stateful<Div> {
        let at = self.springs.to(id, if on { 1. } else { 0. }, Motion::TOUCH, window);
        switch(id, name, on, at, p).on_click(cx.listener(move |this, _, _, cx| {
            change(&mut this.prefs);
            this.save();
            cx.notify();
        }))
    }

    pub fn settings_page(
        &mut self,
        snap: &Snapshot,
        t: f32,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let slim = f32::from(window.viewport_size().width) < 640.;
        let sections = Section::ALL.into_iter().map(|(section, name, path)| {
            let on = section == self.section;
            let color = if on { p.text } else { p.muted };
            tap(row(), name, name, if on { p.border } else { transparent_black() }, p)
                .aria_toggled(on.into())
                .h(px(38.))
                .px(px(11.))
                .gap(px(11.))
                .rounded(px(10.))
                .child(icon(path, 17., if on { p.accent } else { p.muted }))
                .when(!slim, |el| el.child(txt(name, 14., if on { 600 } else { 500 }, color)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    (this.section, this.sure_phone) = (section, None);
                    cx.notify();
                }))
        });
        let sidebar = col()
            .w(px(if slim { 60. } else { 200. }))
            .flex_shrink_0()
            .h_full()
            .p(px(10.))
            .gap(px(2.))
            .border_r_1()
            .border_color(p.border)
            .bg(p.page)
            .children(sections.collect::<Vec<_>>());
        let name = Section::ALL.iter().find(|s| s.0 == self.section).map_or("", |s| s.1);
        let page = match self.section {
            Section::General => self.general(p, window, cx),
            Section::Camera => self.camera_lines(snap, p, window, cx),
            Section::Phones => self.phones(snap, p, cx),
            Section::Keys => keys(p),
            Section::Updates => {
                let on = self.prefs.updates;
                let daily = self.turn("updates", "Check every day", on, p, window, cx, |p| p.updates = !p.updates);
                self.update_lines(daily.into_any_element(), p, cx)
            }
            Section::Help => self.help_lines(p, cx),
        };
        let head = row().h(px(44.)).justify_between().child(title(name, 22., p.text)).child(
            round_button("close", assets::CLOSE, "Close (Esc)", 34., false, transparent_black(), p).on_click(
                cx.listener(|this, _, _, cx| {
                    this.settings = false;
                    cx.notify();
                }),
            ),
        );
        row()
            .items_start()
            .absolute()
            .top(px(BAR))
            .left_0()
            .right_0()
            .bottom_0()
            .opacity(t.clamp(0., 1.))
            .occlude()
            // Not the page: in the light theme the controls would have its colour.
            .bg(p.panel)
            .border_t_1()
            .border_color(p.border)
            .child(sidebar)
            .child(
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .px(px(if slim { 16. } else { 32. }))
                    .py(px(14.))
                    .overflow_y_scroll()
                    // Not the scrolling box itself: that one would squeeze its rows instead of scrolling.
                    .child(col().mt(px(12. * (1. - t))).max_w(px(680.)).child(head).child(page)),
            )
            .into_any_element()
    }

    fn general(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let names = Theme::ALL.map(|t| match t {
            Theme::Oled => "OLED".into(),
            Theme::Dark => "Dark".into(),
            Theme::Light => "Light".into(),
        });
        let on = Theme::ALL.iter().position(|t| *t == self.prefs.theme).unwrap_or(0);
        let theme = self.pick("theme", names.into(), on, Some(240.), p, window, cx, |this, i, cx| {
            this.prefs.theme = Theme::ALL[i];
            cx.set_global(Look(this.prefs.theme.palette()));
            this.save();
            cx.refresh_windows();
        });
        let on = self.prefs.cat;
        let cat = self.turn("the-cat", "The cat", on, p, window, cx, |p| p.cat = !p.cat);
        let on = self.prefs.autostart;
        let autostart = self.turn("autostart", "Start with the computer", on, p, window, cx, |p| {
            p.autostart = !p.autostart;
            if let Err(e) = background::autostart(p.autostart) {
                log::warn!("start with the computer: {e}");
                p.autostart = !p.autostart;
            }
        });
        let on = self.prefs.stay;
        let stay = background::has_tray()
            .then(|| self.turn("stay", "Keep running when closed", on, p, window, cx, |p| p.stay = !p.stay));
        let obs = self.obs_line(p, cx);
        col()
            .child(line("Theme", "", p).child(theme))
            .child(
                line("The cat", "Stroke it, drag it, click it for toys, or let it walk through your call", p)
                    .child(cat),
            )
            .child(line("Start with the computer", "In the background, ready for your phone", p).child(autostart))
            .children(stay.map(|s| line("Keep running when closed", "Lenny stays in the tray", p).child(s)))
            .children(obs)
    }

    fn camera_lines(&mut self, snap: &Snapshot, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let out = snap.output;
        let send = |this: &mut Self, o: Output| this.engine.send(Command::Output(o));
        let upright = out.h > out.w;
        let turned = move |(w, h): (u32, u32), upright| if upright { (w.min(h), w.max(h)) } else { (w.max(h), w.min(h)) };
        let on = SIZES.iter().position(|s| (s.0, s.1) == turned((out.w, out.h), false)).unwrap_or(1);
        let names = SIZES.map(|s| s.2.into()).into();
        let sizes = self.pick("size", names, on, Some(240.), p, window, cx, move |this, i, _| {
            let (w, h) = turned((SIZES[i].0, SIZES[i].1), upright);
            send(this, Output { w, h, ..out })
        });
        let names = vec!["Wide".into(), "Upright".into()];
        let ways = self.pick("way", names, usize::from(upright), Some(240.), p, window, cx, move |this, i, _| {
            let (w, h) = turned((out.w, out.h), i == 1);
            send(this, Output { w, h, ..out })
        });
        let names = vec!["30 fps".into(), "60 fps".into()];
        let rate = self.pick("rate", names, usize::from(out.fps > 30), Some(240.), p, window, cx, move |this, i, _| {
            send(this, Output { fps: [30, 60][i], ..out })
        });
        let names = vec!["Black bars".into(), "Fill".into()];
        let fill = usize::from(out.fit == Fit::Fill);
        let shape = self.pick("fit", names, fill, Some(240.), p, window, cx, move |this, i, _| {
            send(this, Output { fit: [Fit::Bars, Fit::Fill][i], ..out })
        });
        let (about, fix) = match &snap.camera {
            CameraStatus::Off => ("Starting".into(), None),
            CameraStatus::Ready => ("Ready. Pick Lenny in Zoom, Discord or your browser".into(), None),
            CameraStatus::InUse => ("An app uses it now".into(), None),
            CameraStatus::Missing { why, fix } => (why.clone(), fix.clone()),
        };
        let state = line("Lenny camera", about, p);
        let state = if fix.is_some() { state.child(self.fix_button(fix, p, cx)) } else { state };
        col()
            .child(state)
            .child(line("Size", "What other apps get, whatever the phone sends", p).child(sizes))
            .child(line("Frame rate", "", p).child(rate))
            .child(line("Shape", "Calls want wide. Upright is 9:16, for TikTok, Reels and Shorts", p).child(ways))
            .child(line(if upright { "Sideways phone" } else { "Upright phone" }, "Black bars show all of the picture. Fill cuts it", p).child(shape))
    }

    /// Some people have many: a list that opens, and scrolls by itself.
    fn phones(&mut self, snap: &Snapshot, p: &Palette, cx: &mut Context<Self>) -> Div {
        let n = snap.known.len();
        if n == 0 {
            return col().child(line("No devices yet", "Scan the code on the main view with Lenny on your phone", p));
        }
        let open = self.phones_open.unwrap_or(n <= 5);
        let count = if n == 1 { "1 device".into() } else { format!("{n} devices") };
        let head = tap(line("Saved devices", "They connect without asking", p), "phones", "Saved devices", p.panel, p)
            .mx(px(-10.))
            .px(px(10.))
            .aria_toggled(open.into())
            .child(txt(count, 13., 500, p.muted))
            .child(icon(if open { assets::UP } else { assets::DOWN }, 18., p.muted))
            .on_click(cx.listener(move |this, _, _, cx| {
                (this.phones_open, this.sure_phone) = (Some(!open), None);
                cx.notify();
            }));
        let rows = snap.known.iter().map(|k| {
            let sure = self.sure_phone.as_ref() == Some(&k.id);
            let id = k.id.clone();
            let label = if sure { "Forget it?" } else { "Forget" };
            row()
                .h(px(48.))
                .pl(px(12.))
                .pr(px(7.))
                .gap(px(12.))
                .flex_shrink_0()
                .child(icon(assets::PHONE, 17., p.muted))
                .child(txt(k.name.clone(), 14., 500, p.text).flex_1().truncate())
                .child(
                    small(SharedString::from(format!("forget-{id}")), label, if sure { p.danger } else { p.text }, p)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.sure_phone.as_ref() == Some(&id) {
                                this.sure_phone = None;
                                this.engine.send(Command::Forget(id.clone()));
                            } else {
                                this.sure_phone = Some(id.clone());
                            }
                            cx.notify();
                        })),
                )
        });
        let list = div()
            .id("phone-list")
            .mt(px(10.))
            .max_h(px(364.))
            .overflow_y_scroll()
            .rounded(px(14.))
            .border_1()
            .border_color(p.border)
            .child(col().children(rows.collect::<Vec<_>>()));
        col().child(head).when(open, |el| el.child(list))
    }
}

fn keys(p: &Palette) -> Div {
    let all = KEYS.iter().map(|(key, what)| {
        row()
            .h(px(36.))
            .gap(px(14.))
            .child(
                row().w(px(72.)).flex_shrink_0().child(
                    row()
                        .h(px(24.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .bg(p.control)
                        .border_1()
                        .border_color(p.border)
                        .child(txt(*key, 12., 600, p.text)),
                ),
            )
            .child(txt(*what, 14., 400, p.text))
    });
    col().pt(px(4.)).children(all)
}
