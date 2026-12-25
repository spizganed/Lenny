//! Waiting for a phone: the code in the corners of the logo. When a phone
//! connects, the corners open to the size of the picture.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Bounds, Context, Div, Pixels, Point, Window, canvas, div, fill, point, px, size};
use lenny_engine::{CameraStatus, Command, Link, Snapshot, Usb};

use crate::app::Lenny;
use crate::assets;
use crate::cat::Cat;
use crate::look::{Motion, Palette, white};
use crate::parts::{button, col, icon, paint_mark, row, spinner, title, txt};
use crate::puppet::Mood;

pub fn qr(uri: &str, side: f32) -> AnyElement {
    let Ok(code) = qrcode::QrCode::new(uri) else {
        return div().size(px(side)).into_any_element();
    };
    let n = code.width();
    let dark: Vec<bool> = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            // Whole device pixels: a blurred edge is harder to read.
            let scale = window.scale_factor();
            let cell = (f32::from(b.size.width) * scale / n as f32).floor().max(1.) / scale;
            let off = (f32::from(b.size.width) - cell * n as f32) / 2.;
            for y in 0..n {
                let mut x = 0;
                while x < n {
                    let from = x;
                    while x < n && dark[y * n + x] {
                        x += 1;
                    }
                    if x > from {
                        let at = point(b.left() + px(off + from as f32 * cell), b.top() + px(off + y as f32 * cell));
                        let run = size(px((x - from) as f32 * cell), px(cell));
                        window.paint_quad(fill(Bounds::new(at, run), gpui_kit::black()));
                    }
                    x += 1;
                }
            }
        },
    )
    .size(px(side))
    .into_any_element()
}

impl Lenny {
    #[allow(clippy::too_many_arguments)]
    pub fn connect(
        &mut self,
        snap: &Snapshot,
        grow: f32,
        w: f32,
        h: f32,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let calm = (1. - grow * 1.6).clamp(0., 1.);
        // The code shrinks before the words go.
        // The cat sits on it. The guide has it for itself.
        let cat = self.prefs.cat && self.guide.is_none() && grow < 0.001 && h > 420.;
        let side = (h - if cat { 370. } else { 290. }).min(w - 90.).clamp(120., 300.);
        let words = h > 330.;
        let ink = *p;
        let g = grow.clamp(0., 1.2);
        // The corners start around the code, wherever the words push it.
        let spot = Rc::new(Cell::new(None::<Point<Pixels>>));
        let from = spot.clone();
        let corners = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let near = side + 56.;
                let (fw, fh) = (near + (w - 24. - near) * g, near + (h - 24. - near) * g);
                let c = b.center();
                let away = from.get().map_or(point(px(0.), px(0.)), |s| s - c) * (1. - g);
                let at = c + away - point(px(fw / 2.), px(fh / 2.));
                let fade = 1. - ((g - 0.55) / 0.45).clamp(0., 1.);
                let frame = Bounds::new(at, size(px(fw), px(fh)));
                paint_mark(frame, 0., near / 940. * 0.62, ink.text.opacity(fade), ink.accent.opacity(fade), window);
            },
        )
        .absolute()
        .inset_0();

        let (head, line): (String, String) = match &snap.link {
            Link::Connecting { name } => (format!("Connecting to {name}"), "One moment".into()),
            Link::Lost { name } => (format!("Lost {name}"), "It comes back by itself when the phone is near".into()),
            _ => ("Scan this with Lenny on your phone".into(), "Same Wi-Fi, or a USB cable".into()),
        };
        let wait = matches!(snap.link, Link::Connecting { .. } | Link::Lost { .. });
        let code = div()
            .relative()
            .size(px(side))
            .flex_shrink_0()
            .rounded(px(18.))
            .bg(white())
            .flex()
            .items_center()
            .justify_center()
            .child(canvas(move |b, _, _| spot.set(Some(b.center())), |_, _, _, _| ()).absolute().inset_0())
            .child(div().opacity(if wait { 0.12 } else { 1. }).child(qr(&snap.pair_uri, side - 28.)))
            .when(wait, |el| {
                el.child(row().absolute().inset_0().justify_center().child(spinner(36., crate::look::cobalt())))
            })
            .when(cat, |el| {
                let mood = match &snap.link {
                    Link::Lost { .. } if self.was_usb => Mood::LostCable,
                    Link::Lost { .. } => Mood::LostWifi,
                    _ => Mood::Home,
                };
                self.cat.update(cx, |c, _| c.be(mood, 2.));
                el.child(
                    div().absolute().bottom(px(side)).left(px(side / 2. - Cat::middle(2.))).child(self.cat.clone()),
                )
            });
        let page =
            col().absolute().inset_0().items_center().justify_center().opacity(calm).child(code).when(words, |el| {
                el.child(div().h(px(50.)))
                    .child(title(head, if w < 520. { 19. } else { 24. }, p.text).text_center().px(px(16.)))
                    .child(txt(line, 15., 400, p.muted).mt(px(4.)).text_center().px(px(16.)))
                    .child(self.facts(snap, w, p, cx).mt(px(22.)))
                    .when(!wait && h > 480., |el| {
                        el.child(
                            crate::parts::tap(row(), "get-app", "Get the phone app", gpui_kit::transparent_black(), p)
                                .h(px(34.))
                                .mt(px(8.))
                                .px(px(14.))
                                .rounded_full()
                                .child(txt("No Lenny on your phone yet?", 14., 500, p.accent))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.guide = Some(1);
                                    cx.notify();
                                })),
                        )
                    })
            });
        let asking = match &snap.link {
            Link::Asking { name } => Some(name.clone()),
            _ => None,
        };
        let ask = self.springs.from("ask", 0., if asking.is_some() { 1. } else { 0. }, Motion::PART, window);
        div()
            .absolute()
            .inset_0()
            .child(corners)
            .when(calm > 0.01, |el| el.child(page))
            .when_some(asking, |el, name| el.child(self.ask(name, ask, p, cx)))
            .into_any_element()
    }

    /// What works and what does not, before the user has to guess.
    fn facts(&mut self, snap: &Snapshot, w: f32, p: &Palette, cx: &mut Context<Self>) -> Div {
        let fact = |i, text: String, color| {
            row()
                .gap(px(8.))
                .h(px(36.))
                .px(px(14.))
                .rounded_full()
                .bg(p.panel)
                .border_1()
                .border_color(p.border)
                .child(icon(i, 16., color))
                .child(txt(text, 13., 500, p.text))
        };
        let net = match snap.addresses.first() {
            Some(a) => fact(assets::WIFI, a.to_string(), p.live),
            None => fact(assets::WIFI, "No network".into(), p.warn),
        };
        let usb = match &snap.usb {
            Usb::Ready { name } => fact(assets::USB, format!("{name} on USB"), p.live),
            Usb::Unauthorized => fact(assets::USB, "Allow USB debugging on the phone".into(), p.warn),
            Usb::NoAdb => fact(assets::USB, "USB needs adb".into(), p.muted),
            Usb::Nothing => fact(assets::USB, "No phone on USB".into(), p.muted),
        };
        let camera = match &snap.camera {
            CameraStatus::Missing { fix, .. } => fact(assets::VIDEO, "Camera not set up".into(), p.warn)
                .when(fix.is_some(), |el| el.child(self.fix_button(fix.clone(), p, cx))),
            CameraStatus::Off => fact(assets::VIDEO, "Camera is starting".into(), p.muted),
            _ => fact(assets::VIDEO, "Camera ready".into(), p.live),
        };
        let mut all =
            row().flex_wrap().justify_center().gap(px(8.)).max_w(px(w - 24.)).child(net).child(usb).child(camera);
        if let Some(problem) = &snap.problem {
            all = all.child(fact(assets::CLOSE, problem.clone(), p.danger));
        }
        all
    }

    pub fn fix_button(&mut self, fix: Option<Vec<String>>, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.fixing {
            return spinner(16., p.accent);
        }
        crate::parts::tap(row(), "fix", "Set up the camera", crate::look::cobalt(), p)
            .h(px(26.))
            .px(px(12.))
            .mr(px(-8.))
            .rounded_full()
            .child(txt("Set up", 12., 600, white()))
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(fix) = fix.clone().filter(|_| !this.fixing) else { return };
                this.fixing = true;
                cx.notify();
                let run = cx.background_executor().spawn(async move {
                    // The system asks for the password in its own window.
                    std::process::Command::new("pkexec").args(fix).status()
                });
                cx.spawn(async move |this, cx| {
                    let done = run.await;
                    log::info!("set up the camera: {done:?}");
                    let _ = this.update(cx, |this, cx| {
                        this.fixing = false;
                        this.engine.send(Command::CheckCamera);
                        cx.notify();
                    });
                })
                .detach();
            }))
            .into_any_element()
    }

    fn ask(&mut self, name: String, t: f32, p: &Palette, cx: &mut Context<Self>) -> Div {
        row()
            .absolute()
            .inset_0()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.6 * t.clamp(0., 1.)))
            .occlude()
            .child(
                col()
                    .w(px(340.))
                    .mt(px(24. * (1. - t)))
                    .opacity(t.clamp(0., 1.))
                    .p(px(24.))
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(24.))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.border)
                    .child(icon(assets::PHONE, 28., p.accent))
                    .child(title(format!("Let {name} in?"), 20., p.text).text_center())
                    .child(
                        txt("It can show its camera here. You are asked only once.", 14., 400, p.muted).text_center(),
                    )
                    .child(
                        row()
                            .mt(px(14.))
                            .gap(px(10.))
                            .child(
                                button("deny", "No", false, p)
                                    .on_click(cx.listener(|this, _, _, _| this.engine.send(Command::Deny))),
                            )
                            .child(
                                button("allow", "Allow", true, p)
                                    .on_click(cx.listener(|this, _, _, _| this.engine.send(Command::Allow))),
                            ),
                    ),
            )
    }
}
