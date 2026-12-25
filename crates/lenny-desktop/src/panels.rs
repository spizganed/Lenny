//! What lies over the window: the settings, and the guide of the first start.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Bounds, Context, Div, Window, canvas, div, fill, point, px, size};
use lenny_engine::{CameraStatus, Snapshot};

use crate::app::Lenny;
use crate::assets;
use crate::cat::Cat;
use crate::connect::qr;
use crate::look::{Motion, Palette, white};
use crate::parts::{button, col, icon, paint_mark, row, tap, title, txt};
use crate::puppet::Mood;

/// The newest phone app. The release workflow keeps the name.
const APK: &str = "https://github.com/spizganed/Lenny/releases/latest/download/Lenny-Android.apk";
const DOWNLOAD: &str = "https://github.com/spizganed/Lenny/releases/latest";

impl Lenny {
    pub fn panels(
        &mut self,
        snap: &Snapshot,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut all = Vec::new();
        let t = self.springs.to("settings", if self.settings { 1. } else { 0. }, Motion::PART, window);
        if t > 0.002 {
            all.push(self.settings_page(snap, t, p, window, cx));
        }
        let g = self.springs.to("guide", if self.guide.is_some() { 1. } else { 0. }, Motion::FADE, window);
        if g > 0.002 {
            all.push(self.guide_page(snap, g, p, window, cx));
        }
        all
    }

    /// Three pages. The mark of the app is the picture on each: it opens into
    /// a monitor, then closes into a phone, then into the frame of the code.
    fn guide_page(
        &mut self,
        snap: &Snapshot,
        shown: f32,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.guide.unwrap_or(2);
        let at = self.springs.to("page", page as f32, Motion::SCENE, window);
        let ink = *p;
        let h = f32::from(window.viewport_size().height);
        let room = (h - 402.).clamp(90., 320.);
        // In the frame, in place of the lens. On the second page it shares the frame with a code.
        let cat = self.prefs.cat;
        let pixel = (room / 90.).floor().clamp(1., 3.) - if page == 1 && room > 180. { 1. } else { 0. };
        if cat {
            self.cat.update(cx, |c, _| c.be(if page == 1 { Mood::Film } else { Mood::Home }, pixel));
        }
        let up = room * 0.06 * (1. - at.abs()).clamp(0., 1.);
        // The code for the phone app. Smaller cells are hard to scan.
        let side = (room * 0.5).max(136.);
        let art = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let s = f32::from(b.size.height);
                let pc = (1. - at.abs()).clamp(0., 1.);
                let phone = (1. - (at - 1.).abs()).clamp(0., 1.);
                let u = s * 0.6 / 940.;
                let (w, h) = (s * (0.62 + 0.42 * pc + 0.04 * phone), s * (0.62 + 0.02 * pc + 0.3 * phone));
                // Always around the code.
                let (w, h) = (w.max((side + 44.) * phone), h.max((side + 44.) * phone));
                let c = b.center();
                let up = s * 0.06 * pc;
                let frame = Bounds::new(point(c.x - px(w / 2.), c.y - px(h / 2. + up)), size(px(w), px(h)));
                paint_mark(
                    frame,
                    if cat { 0. } else { 1. - 0.45 * pc - 0.45 * phone },
                    u,
                    ink.text,
                    ink.accent,
                    window,
                );
                if pc > 0.01 {
                    let half = s * 0.18 * pc;
                    let foot = Bounds::new(
                        point(c.x - px(half), c.y + px(h / 2. - up + s * 0.09)),
                        size(px(half * 2.), px(62. * u)),
                    );
                    window.paint_quad(fill(foot, ink.muted.opacity(pc)).corner_radii(px(31. * u)));
                }
            },
        )
        .w_full()
        .h(px(room));

        let missing = match &snap.camera {
            CameraStatus::Missing { why, fix } => Some((why.clone(), fix.clone())),
            _ => None,
        };
        let (head, body): (&str, String) = match page {
            0 => (
                "A real webcam, from your phone",
                "Zoom, Teams, Discord, OBS and your browser find a camera with the name Lenny.".into(),
            ),
            1 => (
                "Get Lenny on your phone",
                "Scan this with the camera of your phone. The app downloads, then tap it to install.".into(),
            ),
            _ => match &missing {
                Some((why, _)) => ("One thing to set up", why.clone()),
                None => (
                    "Ready when you are",
                    "Next you see a code. Scan it with Lenny on your phone, and you are live.".into(),
                ),
            },
        };
        let extra: AnyElement = match page {
            1 => tap(row(), "open", "Open the release page", p.control, p)
                .border_1()
                .border_color(p.border)
                .h(px(40.))
                .mt(px(12.))
                .px(px(18.))
                .gap(px(8.))
                .rounded_full()
                .child(icon(assets::DOWNLOAD, 16., p.text))
                .child(txt("Open the release page", 14., 600, p.text))
                .on_click(|_, _, cx| cx.open_url(DOWNLOAD))
                .into_any_element(),
            2 if missing.as_ref().is_some_and(|m| m.1.is_some()) => {
                row().h(px(40.)).child(self.fix_button(missing.and_then(|m| m.1), p, cx)).into_any_element()
            }
            _ => div().h(px(40.)).into_any_element(),
        };
        let dots: Vec<Div> = (0..3)
            .map(|i| {
                let on = (1. - (at - i as f32).abs()).clamp(0., 1.);
                div().h(px(8.)).w(px(8. + 16. * on)).rounded_full().bg(if on > 0.5 { p.accent } else { p.border })
            })
            .collect();
        let go = |to: Option<usize>| {
            move |this: &mut Lenny, _: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut Context<Lenny>| {
                this.guide = to;
                if to.is_none() {
                    this.prefs.guided = true;
                    this.save();
                }
                cx.notify();
            }
        };
        col()
            .absolute()
            .top(px(crate::app::BAR))
            .left_0()
            .right_0()
            .bottom_0()
            .items_center()
            .justify_center()
            .bg(p.page)
            .opacity(shown.clamp(0., 1.))
            .occlude()
            .child(
                div().relative().w_full().child(art).child(
                    col()
                        .absolute()
                        .inset_0()
                        .items_center()
                        .justify_center()
                        .when(cat && (page != 1 || room > 250.), |el| {
                            let (w, h) = Cat::room(pixel);
                            let low = if page == 1 { 0. } else { h * 0.08 + 2. * up };
                            let sits = div().ml(px(w - 2. * Cat::middle(pixel))).mb(px(low)).child(self.cat.clone());
                            el.child(sits)
                        })
                        // The cat sits on the code, on the screen of the phone.
                        .when(page == 1, |el| {
                            let code = row().size(px(side)).justify_center().rounded(px(14.)).bg(white());
                            el.child(code.flex_shrink_0().child(qr(APK, side - 20.)))
                        }),
                ),
            )
            .child(title(head, 27., p.text).mt(px(20.)).px(px(20.)).text_center())
            .child(txt(body, 16., 400, p.muted).mt(px(6.)).px(px(20.)).max_w(px(460.)).min_h(px(48.)).text_center())
            .child(extra)
            .child(row().gap(px(6.)).my(px(18.)).children(dots))
            .child(
                row()
                    .gap(px(10.))
                    .when(page > 0, |el| {
                        el.child(
                            button("before", "Back", false, p).on_click(cx.listener(go(Some(page.saturating_sub(1))))),
                        )
                    })
                    .child(if page < 2 {
                        button("next", if page == 1 { "I have it" } else { "Next" }, true, p)
                            .on_click(cx.listener(go(Some(page + 1))))
                    } else {
                        button("start", "Start", true, p).on_click(cx.listener(go(None)))
                    }),
            )
            .into_any_element()
    }
}
