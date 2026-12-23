//! The controls of a live phone: the dock of the phone app, for a window.

use std::collections::BTreeMap;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, SharedString, Window, div, px, transparent_black};
use lenny_engine::{Command, Crop, Live, Quality, Set, Snapshot, Value};

use crate::app::{DOCK, Lenny};
use crate::assets;
use crate::look::{Motion, Palette, cobalt, on_stage, white};
use crate::parts::{Dial, Turned, col, icon, round_button, row, segments, tap, title, txt};
use crate::tools::{Tool, times, tool};

const QUALITY: [(Quality, &str, &str); 3] = [
    (Quality::Fast, "Fast", "The lowest delay, also on weak Wi-Fi"),
    (Quality::Balanced, "Balanced", "Sharp and quick. Right for calls"),
    (Quality::Best, "Best", "The finest picture, a little more delay"),
];

fn one(id: &str, value: Value) -> Set {
    Set { controls: BTreeMap::from([(id.to_string(), value)]), ..Default::default() }
}

fn panel(p: &Palette) -> Div {
    div().bg(p.panel).border_1().border_color(p.border).occlude()
}

impl Lenny {
    pub fn dock(
        &mut self,
        live: &Live,
        beside: bool,
        shown: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = on_stage();
        let state = self.state(live);
        let Some(camera) = self.camera(live) else { return div().into_any_element() };
        let torch = camera.controls.iter().find(|c| c.id == "torch").map(|_| {
            let on = state.controls.get("torch").is_some_and(|v| v.value > 0.5);
            round_button("light", assets::LIGHT, "Light", 48., on, p.panel, &p).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.set(one("torch", Value { auto: false, value: if on { 0. } else { 1. } }), cx)
                },
            ))
        });
        // The presets are points on the scale of the colour temperature: one of the two is enough.
        let kelvin = camera.controls.iter().any(|c| c.id == "kelvin");
        let tools: Vec<Tool> = camera
            .controls
            .iter()
            .filter(|c| c.id != "torch" && !(kelvin && c.id == "white"))
            .filter_map(|c| tool(c, &state))
            .collect();
        let changed = tools.iter().any(|t| !t.auto && !t.toggle);

        // The lenses are stops of one zoom.
        let zoom = state.zoom;
        let stops = camera.stops.clone();
        let at = stops.iter().rposition(|s| *s <= zoom + 0.01).unwrap_or(0);
        let thumb = self.springs.to("lens", at as f32, Motion::PART, window);
        let labels = stops
            .iter()
            .enumerate()
            .map(|(i, s)| SharedString::from(if i == at { format!("{}×", times(zoom)) } else { times(*s) }))
            .collect::<Vec<_>>();
        let lenses = panel(&p).rounded_full().p(px(4.)).child(
            segments("lens", labels, Some(at), thumb, 40., &p, {
                let this = cx.entity();
                move |i, _, cx| this.update(cx, |t, cx| t.set(Set { zoom: Some(stops[i]), ..Default::default() }, cx))
            })
            .w(px(56. * camera.stops.len() as f32)),
        );
        let next = {
            let all = &live.caps.cameras;
            let i = all.iter().position(|c| c.id == camera.id).unwrap_or(0);
            all.get((i + 1) % all.len()).filter(|c| c.id != camera.id).map(|c| c.id.clone())
        };
        let flip = next.map(|id| {
            round_button("flip", assets::SWITCH, "Switch camera", 48., false, p.panel, &p).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.open = None;
                    this.set(Set { camera: Some(id.clone()), ..Default::default() }, cx);
                },
            ))
        });

        let back = self.springs.from("back", 0., if changed { 1. } else { 0. }, Motion::PART, window);
        let undo = tap(row(), "undo", "Everything back to Auto", p.panel, &p)
            .h(px(40. * back.clamp(0., 1.)))
            .opacity(back.clamp(0., 1.))
            .overflow_hidden()
            .px(px(18.))
            .gap(px(8.))
            .rounded_full()
            .border_1()
            .border_color(p.border)
            .child(icon(assets::UNDO, 15., p.text))
            .child(txt("Back to Auto", 14., 500, p.text))
            .on_click(cx.listener(|this, _, _, cx| this.set(Set { reset: true, ..Default::default() }, cx)));

        let slide = 28. * (1. - shown);
        let dock = col()
            .absolute()
            .when_else(
                beside,
                |el| el.right(px(16. - slide)).top_0().bottom_0().justify_center(),
                |el| el.left_0().right_0().bottom(px(16. - slide)),
            )
            .items_center()
            .opacity(shown.clamp(0., 1.))
            .child(
                col()
                    .w(px(DOCK))
                    .max_w_full()
                    .px(px(if beside { 0. } else { 12. }))
                    .items_center()
                    .gap(px(12.))
                    .when(back > 0.01, |el| el.child(undo))
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .child(div().size(px(48.)).children(torch))
                            .child(lenses)
                            .child(div().size(px(48.)).children(flip)),
                    )
                    .when(!tools.is_empty(), |el| el.child(self.tool_box(tools, &p, window, cx))),
            );
        dock.into_any_element()
    }

    fn tool_box(&mut self, tools: Vec<Tool>, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let open = tools.iter().find(|t| Some(&t.id) == self.open.as_ref());
        let h = self.springs.to("tool", if open.is_some() { 104. } else { 0. }, Motion::PART, window);
        if let Some(t) = open {
            self.ready_dial(t, cx);
        }
        let dial = self.dial.as_ref().filter(|_| h > 0.5).map(|d| d.1.clone());
        let head = open.map(|t| {
            let (id, rest, auto) = (t.id.clone(), t.rest(), t.auto);
            row()
                .w_full()
                .h(px(44.))
                .pl(px(12.))
                .pr(px(4.))
                .child(txt(t.name.clone(), 14., 500, p.muted).flex_1())
                .child(title(t.shown.clone(), 20., p.text))
                .child(
                    row().flex_1().justify_end().child(
                        tap(row(), "auto", "Auto", if auto { cobalt() } else { p.control }, p)
                            .h(px(36.))
                            .px(px(16.))
                            .rounded_full()
                            .child(txt("Auto", 13., 600, white()))
                            .on_click(cx.listener(move |this, _, _, cx| this.set(one(&id, rest), cx))),
                    ),
                )
        });
        let n = tools.len() as f32;
        let buttons = tools.into_iter().map(|t| {
            let on = Some(&t.id) == self.open.as_ref();
            let tint = if !t.auto {
                p.accent
            } else if on {
                p.text
            } else {
                p.muted
            };
            let label = if t.auto { t.name.clone() } else { t.shown.clone() };
            let id = t.id.clone();
            tap(
                col(),
                SharedString::from(format!("tool-{id}")),
                t.name,
                if on { p.control } else { transparent_black() },
                p,
            )
            .aria_toggled(on.into())
            .flex_1()
            .flex_basis(px(0.))
            .min_w(px(0.))
            .when(n > 6., |el| el.min_w(px(64.)))
            .h(px(60.))
            .items_center()
            .justify_center()
            .gap(px(5.))
            .rounded(px(18.))
            .when(t.off, |el| el.opacity(0.35))
            .child(icon(t.icon, 21., tint))
            .child(txt(label, 11., 500, tint).whitespace_nowrap())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open = if on || t.off { None } else { Some(id.clone()) };
                cx.notify();
            }))
        });
        panel(p)
            .w_full()
            .rounded(px(26.))
            .p(px(8.))
            .child(
                div()
                    .h(px(h.max(0.)))
                    .overflow_hidden()
                    .opacity((h / 104.).clamp(0., 1.))
                    .children(head)
                    .children(dial),
            )
            .child(row().w_full().flex_wrap().children(buttons))
    }

    fn ready_dial(&mut self, t: &Tool, cx: &mut Context<Self>) {
        // A phone can change its marks with the camera.
        let key = format!("{}/{}", t.id, t.marks.len());
        if self.dial.as_ref().is_none_or(|d| d.0 != key) {
            let dial = cx.new(|_| Dial::new(t.marks.len(), t.major, t.index));
            let (id, marks) = (t.id.clone(), t.marks.clone());
            let turned = cx.subscribe(&dial, move |this, _, Turned(i), cx| {
                if let Some(value) = marks.get(*i) {
                    this.set(one(&id, Value { auto: false, value: *value }), cx);
                }
            });
            self.dial = Some((key, dial, turned));
        }
        if let Some((_, dial, _)) = &self.dial {
            dial.update(cx, |d, cx| d.follow(t.index, cx));
        }
    }

    /// Who is live. A click shows the numbers.
    pub fn pill(&mut self, live: &Live, narrow: bool, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let phone = live.phone.filter(|_| !narrow);
        tap(row(), "status", "Details", p.panel, p)
            .h(px(34.))
            .px(px(14.))
            .gap(px(9.))
            .rounded_full()
            .border_1()
            .border_color(p.border)
            .child(div().size(px(8.)).rounded_full().bg(if live.delay_ms > 250 { p.warn } else { p.live }))
            .child(txt(live.name.clone(), 13., 600, p.text).max_w(px(160.)).truncate())
            .child(txt(format!("{} ms", live.delay_ms), 13., 600, p.muted))
            .when_some(phone, |el, phone| {
                let low = phone.battery <= 15 && !phone.charging;
                let i = if phone.charging { assets::CHARGING } else { assets::BATTERY };
                el.child(icon(i, 16., if low { p.warn } else { p.muted })).child(
                    txt(format!("{} %", phone.battery), 13., 600, if low { p.warn } else { p.muted }).ml(px(-4.)),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.details = !this.details;
                cx.notify();
            }))
            .into_any_element()
    }

    pub fn details_card(&mut self, live: &Live, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = on_stage();
        let state = self.state(live);
        let picked = QUALITY.iter().position(|q| Some(q.0) == state.quality);
        let thumb = self.springs.to("quality", picked.unwrap_or(1) as f32, Motion::PART, window);
        let t = self.springs.from("details", 0., 1., Motion::PART, window);
        let this = cx.entity();
        let line = |k: &'static str, v: String| {
            row().child(txt(k, 13., 500, p.muted).w(px(80.))).child(txt(v, 13., 600, p.text))
        };
        let m = state.mode;
        row()
            .absolute()
            .top(px(8. - 10. * (1. - t)))
            .left_0()
            .right_0()
            .justify_center()
            .opacity(t.clamp(0., 1.))
            .child(
                panel(&p)
                    .w(px(320.))
                    .rounded(px(22.))
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().p(px(3.)).rounded_full().bg(p.control).child(segments(
                        "quality",
                        QUALITY.iter().map(|q| q.1.into()).collect(),
                        picked,
                        thumb,
                        38.,
                        &p,
                        move |i, _, cx| {
                            this.update(cx, |t, cx| {
                                t.set(Set { quality: Some(QUALITY[i].0), ..Default::default() }, cx)
                            })
                        },
                    )))
                    .child(
                        txt(picked.map_or("Set by hand on the phone", |i| QUALITY[i].2), 13., 400, p.muted).mb(px(4.)),
                    )
                    .child(line("Picture", format!("{} × {}, {:.0} fps", m.w, m.h, live.fps)))
                    .child(line(
                        "Data",
                        format!("{:.1} Mbit/s, {}", live.kbps as f32 / 1000., if live.usb { "USB" } else { "Wi-Fi" }),
                    ))
                    .child(line(
                        "Decoder",
                        format!(
                            "{}, {}",
                            live.decoder,
                            match state.codec {
                                lenny_engine::Codec::H264 => "H.264",
                                lenny_engine::Codec::Hevc => "HEVC",
                            }
                        ),
                    )),
            )
    }

    /// While a part of the picture is picked.
    pub fn frame_bar(&mut self, snap: &Snapshot, cx: &mut Context<Self>) -> Div {
        let p = on_stage();
        let cut = snap.crop != Crop::default();
        row().absolute().left_0().right_0().bottom(px(16.)).justify_center().child(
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
