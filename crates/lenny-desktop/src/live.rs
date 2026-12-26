//! The controls of a live phone: a panel beside the picture, and the bar with the numbers under it.

use std::collections::BTreeMap;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, SharedString, Window, div, px, transparent_black};
use lenny_engine::{CameraStatus, Command, Crop, Link, Live, Quality, Set, Snapshot, Value};

use crate::app::{Lenny, STATUS};
use crate::assets;
use crate::look::{Palette, cobalt, on_stage, white};
use crate::parts::{Slider, Turned, col, icon, round_button, row, small, tap, txt};
use crate::settings::Section;
use crate::tools::{Tool, times, tool};

const QUALITY: [(Quality, &str, &str); 3] = [
    (Quality::Fast, "Fast", "The lowest delay, also on weak Wi-Fi"),
    (Quality::Balanced, "Balanced", "Sharp and quick. Right for calls"),
    (Quality::Best, "Best", "The finest picture, a little more delay"),
];

fn one(id: &str, value: Value) -> Set {
    Set { controls: BTreeMap::from([(id.to_string(), value)]), ..Default::default() }
}

/// See [`Lenny::act`].
#[derive(Clone, Copy)]
pub enum Do {
    Pause,
    Mirror,
    Rotate,
    Hold,
    Crop,
    Light,
    Flip,
    Reset,
    Lens(usize),
    Zoom(f64),
}

fn panel(p: &Palette) -> Div {
    div().bg(p.panel).border_1().border_color(p.border).occlude()
}

/// Width of the controls beside the picture.
pub const PANEL: f32 = 300.;
/// In a window that is not as wide, they lie over it, and only when asked for.
pub const ROOMY: f32 = 760.;

impl Lenny {
    /// A slider that stays the same one between two draws.
    fn slider(
        &mut self,
        id: &str,
        marks: Vec<f64>,
        index: usize,
        quiet: bool,
        cx: &mut Context<Self>,
        send: impl Fn(&mut Self, f64, &mut Context<Self>) + 'static,
    ) -> Entity<Slider> {
        // Another camera can have other marks.
        let count = marks.len();
        if self.sliders.get(id).is_none_or(|s| s.0 != marks) {
            let slider = cx.new(|_| Slider::new(count, index));
            let all = marks.clone();
            let turned = cx.subscribe(&slider, move |this, _, Turned(i), cx| {
                if let Some(value) = all.get(*i) {
                    send(this, *value, cx);
                }
            });
            self.sliders.insert(id.into(), (marks, slider, turned));
        }
        let slider = self.sliders[id].1.clone();
        slider.update(cx, |s, cx| s.follow(index, quiet, cx));
        slider
    }

    /// Everything about the picture, beside it.
    pub fn side_panel(
        &mut self,
        live: &Live,
        shown: f32,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.state(live);
        let Some(camera) = self.camera(live).cloned() else { return div().into_any_element() };
        let head = |text: &'static str| txt(text, 12., 600, p.muted);

        // ---- Camera ----
        let cameras = &live.caps.cameras;
        let which = (cameras.len() > 1).then(|| {
            let ids: Vec<String> = cameras.iter().map(|c| c.id.clone()).collect();
            let names = cameras.iter().map(|c| c.label.clone().into()).collect();
            let on = cameras.iter().position(|c| c.id == camera.id).unwrap_or(0);
            self.pick("camera", names, on, None, p, window, cx, move |this, i, cx| {
                this.set(Set { camera: Some(ids[i].clone()), ..Default::default() }, cx)
            })
        });
        let stops = camera.stops.clone();
        let lens = (stops.len() > 1).then(|| {
            let names = stops.iter().map(|s| format!("{}×", times(*s)).into()).collect();
            let on = stops.iter().rposition(|s| *s <= state.zoom + 0.01).unwrap_or(0);
            self.pick("lens", names, on, None, p, window, cx, move |this, i, cx| {
                this.set(Set { zoom: Some(stops[i]), ..Default::default() }, cx)
            })
        });
        // Equal steps multiply: the zoom feels even.
        let (min, max) = (camera.zoom.min.max(0.01), camera.zoom.max.max(camera.zoom.min + 0.01));
        let zooms: Vec<f64> = (0..=80).map(|i| min * (max / min).powf(i as f64 / 80.)).collect();
        let near = |a: &f64| (a / state.zoom).ln().abs();
        let at = (0..zooms.len()).min_by(|a, b| near(&zooms[*a]).total_cmp(&near(&zooms[*b]))).unwrap_or(0);
        let zoom = self.slider("zoom", zooms, at, false, cx, |this, zoom, cx| {
            this.set(Set { zoom: Some(zoom), ..Default::default() }, cx)
        });
        let line = |name: SharedString, value: SharedString, active: bool| {
            row()
                .h(px(24.))
                .gap(px(8.))
                .child(txt(name, 13., 500, p.text).flex_1())
                .child(txt(value, 13., 600, if active { p.text } else { p.muted }))
        };
        let zoom = col().child(line("Zoom".into(), format!("{}×", times(state.zoom)).into(), (state.zoom - 1.).abs() > 0.05)).child(zoom);

        // ---- Picture ----
        // The presets are points on the scale of the colour temperature: one of the two is enough.
        let kelvin = camera.controls.iter().any(|c| c.id == "kelvin");
        let tools: Vec<Tool> = camera
            .controls
            .iter()
            .filter(|c| c.id != "torch" && !(kelvin && c.id == "white"))
            .filter_map(|c| tool(c, &state))
            .collect();
        let changed = tools.iter().any(|t| !t.auto && !t.toggle);
        let tools: Vec<Div> = tools
            .into_iter()
            .map(|t| {
                let (id, rest, value) = (t.id.clone(), t.rest(), t.marks[t.index]);
                if t.toggle {
                    let on = value > 0.5;
                    let to = Value { auto: false, value: if on { 0. } else { 1. } };
                    let label = if on { "On" } else { "Off" };
                    return row().h(px(34.)).child(txt(t.name, 13., 500, p.text).flex_1()).child(
                        small(SharedString::from(format!("toggle-{id}")), label, p.text, p)
                            .h(px(26.))
                            .on_click(cx.listener(move |this, _, _, cx| this.set(one(&id, to), cx))),
                    );
                }
                // Few enough for one button each.
                if (1..=3).contains(&t.words.len()) && rest.auto {
                    let names = std::iter::once("Auto".into()).chain(t.words).collect();
                    let on = if t.auto { 0 } else { t.index + 1 };
                    let picks = self.pick("choice", names, on, None, p, window, cx, move |this, i, cx| {
                        let to = Value { auto: i == 0, value: i.saturating_sub(1) as f64 };
                        this.set(one(&id, to), cx)
                    });
                    return col()
                        .when(t.off, |el| el.opacity(0.35))
                        .gap(px(4.))
                        .py(px(4.))
                        .child(txt(t.name, 13., 500, p.text))
                        .child(picks);
                }
                // The brightness has no Auto of its own, only a middle.
                let auto = (!t.auto || rest.auto && t.id != "ev").then(|| {
                    let next = if t.auto { Value { auto: false, value } } else { rest };
                    let (back, front) = if t.auto { (cobalt(), white()) } else { (p.control, p.text) };
                    let label = if t.id == "ev" { "Reset" } else { "Auto" };
                    let id = id.clone();
                    tap(row(), SharedString::from(format!("auto-{id}")), label, back, p)
                        .h(px(20.))
                        .px(px(9.))
                        .rounded_full()
                        .child(txt(label, 11., 600, front))
                        .on_click(cx.listener(move |this, _, _, cx| this.set(one(&id, next), cx)))
                });
                // On Auto the button says it already.
                let shown = if t.shown.as_ref() == "Auto" { SharedString::default() } else { t.shown.clone() };
                let slider = self.slider(&t.id, t.marks, t.index, t.auto && t.id != "ev", cx, {
                    let id = id.clone();
                    move |this, value, cx| this.set(one(&id, Value { auto: false, value }), cx)
                });
                col().when(t.off, |el| el.opacity(0.35)).child(line(t.name, shown, !t.auto).children(auto)).child(slider)
            })
            .collect();
        let undo = changed.then(|| {
            tap(row(), "undo", "Everything back to Auto", transparent_black(), p)
                .h(px(22.))
                .px(px(8.))
                .rounded_full()
                .child(txt("All to Auto", 12., 600, p.accent))
                .on_click(cx.listener(|this, _, _, cx| this.set(Set { reset: true, ..Default::default() }, cx)))
        });

        // ---- View ----
        let torch = camera.controls.iter().any(|c| c.id == "torch");
        let lit = state.controls.get("torch").is_some_and(|v| v.value > 0.5);
        let mut views: Vec<(&'static str, &'static str, &'static str, bool, Do)> = vec![
            (assets::MIRROR, "Mirror", "Mirror (M)", state.mirror, Do::Mirror),
            (assets::TURN, "Rotate", "Rotate by 90° (R)", false, Do::Rotate),
            (assets::LOCK, "Hold", "Do not turn with the phone", state.lock_turn, Do::Hold),
            (assets::FRAME, "Crop", "Pick the part that others see (C)", self.framing, Do::Crop),
        ];
        if torch {
            views.push((assets::LIGHT, "Light", "Light of the phone (L)", lit, Do::Light));
        }
        let views = views.into_iter().map(|(path, label, tip, on, what)| {
            col()
                .flex_1()
                .items_center()
                .gap(px(4.))
                .child(
                    round_button(label, path, tip, 38., on, p.control, p)
                        .on_click(cx.listener(move |this, _, _, cx| this.act(what, cx))),
                )
                .child(txt(label, 11., 500, p.muted))
        });
        let views = row().children(views.collect::<Vec<_>>());

        // ---- Quality ----
        let picked = QUALITY.iter().position(|q| Some(q.0) == state.quality);
        let names = QUALITY.iter().map(|q| q.1.into()).collect();
        let quality = self.pick("quality", names, picked.unwrap_or(1), None, p, window, cx, |this, i, cx| {
            this.set(Set { quality: Some(QUALITY[i].0), ..Default::default() }, cx)
        });
        let about = picked.map_or("Set by hand on the phone", |i| QUALITY[i].2);

        let card = || {
            col().gap(px(5.)).px(px(10.)).py(px(7.)).rounded(px(12.)).bg(p.page).border_1().border_color(p.border)
        };
        // Not the scrolling box itself: that one would squeeze its rows instead of scrolling.
        let all = col()
            .gap(px(6.))
            .child(card().child(head("Camera")).children(which).children(lens).child(zoom))
            .child(
                card()
                    .gap(px(2.))
                    .child(row().h(px(20.)).justify_between().child(head("Picture")).children(undo))
                    .children(tools),
            )
            .child(card().gap(px(6.)).child(head("View")).child(views))
            .child(card().gap(px(6.)).child(head("Quality")).child(quality).child(txt(about, 12., 400, p.muted)));
        div()
            .id("side-panel")
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-PANEL * (1. - shown)))
            .opacity(shown.clamp(0., 1.))
            .w(px(PANEL))
            .px(px(10.))
            .py(px(8.))
            .overflow_y_scroll()
            .occlude()
            .bg(p.panel)
            .border_l_1()
            .border_color(p.border)
            .child(all)
            .into_any_element()
    }

    /// Compact floating HUD at the bottom of the stage when the side panel is hidden.
    pub fn quick_hud(&mut self, live: &Live, snap: &Snapshot, shown: f32, cx: &mut Context<Self>) -> Div {
        let p = on_stage();
        let state = self.state(live);
        let camera = self.camera(live).cloned();
        let stops = camera.as_ref().map(|c| c.stops.clone()).unwrap_or_default();
        let active_stop = stops.iter().rposition(|s| *s <= state.zoom + 0.01);
        let torch = camera.as_ref().is_some_and(|c| c.controls.iter().any(|c| c.id == "torch"));
        let lit = state.controls.get("torch").is_some_and(|v| v.value > 0.5);
        let cut = snap.crop != Crop::default();
        let sep = || div().w(px(1.)).h(px(20.)).mx(px(4.)).bg(p.border);
        let mut bar = panel(&p).rounded_full().p(px(5.)).flex().flex_row().items_center().gap(px(4.));
        if stops.len() > 1 {
            for (i, stop) in stops.iter().enumerate() {
                let on = active_stop == Some(i);
                let (bg, fg) = if on { (cobalt(), white()) } else { (transparent_black(), p.text) };
                let val = *stop;
                bar = bar.child(
                    tap(row(), SharedString::from(format!("hud-lens-{i}")), "Switch lens", bg, &p)
                        .h(px(30.))
                        .px(px(10.))
                        .rounded_full()
                        .child(txt(format!("{}×", times(val)), 12., 600, fg))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set(Set { zoom: Some(val), ..Default::default() }, cx);
                        })),
                );
            }
            bar = bar.child(sep());
        }
        bar = bar
            .child(
                round_button("hud-mirror", assets::MIRROR, "Mirror (M)", 30., state.mirror, transparent_black(), &p)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Do::Mirror, cx))),
            )
            .child(
                round_button("hud-rotate", assets::TURN, "Rotate 90° (R)", 30., false, transparent_black(), &p)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Do::Rotate, cx))),
            )
            .child(
                round_button("hud-crop", assets::FRAME, "Crop (C)", 30., cut, transparent_black(), &p)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Do::Crop, cx))),
            );
        if torch {
            bar = bar.child(
                round_button("hud-light", assets::LIGHT, "Light (L)", 30., lit, transparent_black(), &p)
                    .on_click(cx.listener(|this, _, _, cx| this.act(Do::Light, cx))),
            );
        }
        if cut {
            bar = bar.child(
                tap(row(), "hud-reset-crop", "Reset crop", p.control, &p)
                    .h(px(28.))
                    .px(px(10.))
                    .rounded_full()
                    .child(txt("Reset crop", 12., 600, p.text))
                    .on_click(cx.listener(|this, _, _, _| this.engine.send(Command::Crop(Crop::default())))),
            );
        }
        bar = bar.child(sep()).child(
            tap(row(), "hud-panel", "Open controls (H)", transparent_black(), &p)
                .h(px(30.))
                .px(px(10.))
                .gap(px(6.))
                .rounded_full()
                .child(icon(assets::PANEL, 14., p.text))
                .child(txt("Controls", 12., 600, p.text))
                .on_click(cx.listener(|this, _, window, cx| this.toggle_panel(window, cx))),
        );
        row()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(14. - 18. * (1. - shown)))
            .opacity(shown.clamp(0., 1.))
            .justify_center()
            .child(bar)
    }

    /// Small corner badge when a crop is active outside framing mode.
    pub fn crop_badge(&mut self, right: f32, shown: f32, cx: &mut Context<Self>) -> Div {
        let p = on_stage();
        row()
            .absolute()
            .top(px(12. - 10. * (1. - shown)))
            .right(px(right + 12.))
            .opacity(shown.clamp(0., 1.))
            .child(
                panel(&p)
                    .rounded_full()
                    .p(px(4.))
                    .pl(px(12.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(txt("Cropped", 12., 600, p.text))
                    .child(
                        tap(row(), "badge-reset-crop", "Whole picture", p.control, &p)
                            .h(px(24.))
                            .px(px(10.))
                            .rounded_full()
                            .child(txt("Reset", 11., 600, p.text))
                            .on_click(cx.listener(|this, _, _, _| this.engine.send(Command::Crop(Crop::default())))),
                    ),
            )
    }

    /// The numbers of the stream, always in sight.
    pub fn status_bar(&mut self, live: &Live, snap: &Snapshot, w: f32, p: &Palette, cx: &mut Context<Self>) -> Div {
        let state = self.state(live);
        let say = |text: String| txt(text, 12., 500, p.muted).whitespace_nowrap();
        let slow = live.delay_ms > 250;
        let codec = match state.codec {
            lenny_engine::Codec::H264 => "H.264",
            lenny_engine::Codec::Hevc => "HEVC",
        };
        let (camera, color) = match &snap.camera {
            CameraStatus::InUse => ("An app uses the camera", p.live),
            CameraStatus::Ready => ("Camera ready", p.muted),
            CameraStatus::Off => ("Camera is starting", p.muted),
            CameraStatus::Missing { .. } => ("Camera not set up", p.warn),
        };
        let battery = live.phone.map(|phone| {
            let low = phone.battery <= 15 && !phone.charging;
            let color = if low { p.warn } else { p.muted };
            let path = if phone.charging { assets::CHARGING } else { assets::BATTERY };
            row().gap(px(4.)).child(icon(path, 14., color)).child(txt(format!("{} %", phone.battery), 12., 500, color))
        });
        row()
            .h(px(STATUS))
            .flex_shrink_0()
            .px(px(14.))
            .gap(px(16.))
            .overflow_hidden()
            .bg(p.panel)
            .border_t_1()
            .border_color(p.border)
            .child(
                row()
                    .gap(px(7.))
                    .child(div().size(px(7.)).rounded_full().bg(if slow { p.warn } else { p.live }))
                    .child(txt(live.name.clone(), 12., 600, p.text).whitespace_nowrap()),
            )
            .children(battery)
            .child(say(if live.usb { "USB" } else { "Wi-Fi" }.into()))
            .map(|el| {
                if state.paused {
                    return el.child(say("Paused".into()));
                }
                el.child(txt(format!("{} ms", live.delay_ms), 12., 500, if slow { p.warn } else { p.muted }))
                    .child(say(format!("{} × {}, {:.0} fps", state.mode.w, state.mode.h, live.fps)))
                    .when(w > 560., |el| el.child(say(format!("{:.1} Mbit/s", live.kbps as f32 / 1000.))))
                    .when(w > 860., |el| el.child(say(format!("{codec}, {}", live.decoder))))
            })
            .child(div().flex_1())
            .when(self.cat.read(cx).in_call && self.prefs.cat, |el| {
                el.child(
                    tap(row(), "cat-in-call", "Hide the cat in the call", transparent_black(), p)
                        .h(px(22.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .child(txt("Others see the cat", 12., 600, p.accent).whitespace_nowrap())
                        .on_click(cx.listener(|this, _, _, cx| this.cat.update(cx, |c, cx| c.show_in_call(false, cx)))),
                )
            })
            .when(w > 700., |el| {
                el.child(
                    tap(row(), "camera-state", "Camera settings", transparent_black(), p)
                        .h(px(22.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .child(txt(camera, 12., 500, color).whitespace_nowrap())
                        .on_click(cx.listener(|this, _, _, cx| {
                            (this.settings, this.section) = (true, Section::Camera);
                            cx.notify();
                        })),
                )
            })
    }

    /// What a button and its key do to a live phone.
    pub fn act(&mut self, what: Do, cx: &mut Context<Self>) {
        let snap = self.snap.clone();
        let Link::Live(live) = &snap.link else { return };
        let state = self.state(live);
        let mut set = Set::default();
        match what {
            Do::Pause => set.paused = Some(!state.paused),
            Do::Mirror => set.mirror = Some(!state.mirror),
            Do::Rotate => set.rotate = Some((state.rotate + 90) % 360),
            Do::Hold => set.lock_turn = Some(!state.lock_turn),
            Do::Reset => set.reset = true,
            Do::Light => match state.controls.get("torch") {
                Some(v) => set = one("torch", Value { auto: false, value: if v.value > 0.5 { 0. } else { 1. } }),
                None => return,
            },
            Do::Crop => {
                self.framing = !self.framing;
                return cx.notify();
            }
            Do::Flip => {
                let all = &live.caps.cameras;
                let now = all.iter().position(|c| c.id == state.camera).unwrap_or(0);
                match all.get((now + 1) % all.len().max(1)) {
                    Some(next) if next.id != state.camera => set.camera = Some(next.id.clone()),
                    _ => return,
                }
            }
            Do::Lens(i) => match self.camera(live).and_then(|c| c.stops.get(i)) {
                Some(stop) => set.zoom = Some(*stop),
                None => return,
            },
            Do::Zoom(by) => match self.camera(live) {
                Some(c) if c.zoom.max >= c.zoom.min => set.zoom = Some((state.zoom * by).clamp(c.zoom.min, c.zoom.max)),
                _ => return,
            },
        }
        self.set(set, cx);
    }

    /// While a part of the picture is picked.
    pub fn frame_bar(&mut self, snap: &Snapshot, right: f32, shown: f32, cx: &mut Context<Self>) -> Div {
        let p = on_stage();
        let cut = snap.crop != Crop::default();
        row()
            .absolute()
            .left_0()
            .right(px(right))
            .bottom(px(16. - 18. * (1. - shown)))
            .opacity(shown.clamp(0., 1.))
            .justify_center()
            .child(
            panel(&p)
                .rounded_full()
                .p(px(6.))
                .pl(px(18.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(txt("Drag over the part that others see", 14., 500, p.text))
                .when(cut, |el| {
                    el.child(
                        tap(row(), "whole", "Whole picture", p.control, &p)
                            .h(px(36.))
                            .px(px(16.))
                            .rounded_full()
                            .child(txt("Whole picture", 13., 600, p.text))
                            .on_click(cx.listener(|this, _, _, _| this.engine.send(Command::Crop(Crop::default())))),
                    )
                })
                .child(
                    tap(row(), "done", "Done", cobalt(), &p)
                        .h(px(36.))
                        .px(px(18.))
                        .rounded_full()
                        .child(txt("Done", 13., 600, white()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.framing = false;
                            cx.notify();
                        })),
                ),
        )
    }
}
