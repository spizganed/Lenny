//! The picture: it keeps its shape in any window, turns with the phone, and
//! wheel, click and drag work right on it.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, ContentMask, Context, CursorStyle, DevicePixels, DynamicTexture, MouseButton, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Render, ScrollDelta, ScrollEvent, Size, Window, canvas, div, fill, point, px, rgba, size,
};
use lenny_engine::{Command, Crop, Engine, Picture, Set};

use crate::look::{Motion, Springs, on_stage, white};

pub struct Stage {
    engine: Arc<dyn Engine>,
    pub picture: Option<Arc<Picture>>,
    /// Set by the window before each draw.
    pub given: Given,
    springs: Springs,
    texture: Option<(DynamicTexture, Size<DevicePixels>)>,
    /// `Picture::n` in the texture.
    shown: u64,
    /// Where the whole picture is, also the cut part.
    whole: Rect,
    /// The part of it that shows: there the cat runs.
    pub seen: Rc<Cell<Rect>>,
    /// The pointer is a laser: a click is not for the camera.
    pub laser: Rc<Cell<bool>>,
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    asked: Option<(u32, u32)>,
    focused: Instant,
    mark: (f32, f32),
}

#[derive(Clone, PartialEq, Default)]
pub struct Given {
    pub live: bool,
    /// Something other than the picture is shown instead.
    pub hidden: bool,
    /// Upright size.
    pub size: (u32, u32),
    pub crop: Crop,
    /// Dragging makes a frame, and the whole picture shows.
    pub framing: bool,
    pub zoom: f64,
    pub zooms: (f64, f64),
    pub tap_focus: bool,
    pub point: Option<(f64, f64)>,
    /// Shape of the camera that other apps see.
    pub out: f32,
    /// Room taken by the controls at the right.
    pub right: f32,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn bounds(self) -> Bounds<Pixels> {
        Bounds::new(point(px(self.x), px(self.y)), size(px(self.w.max(0.)), px(self.h.max(0.))))
    }
}

/// The largest box of the shape `aspect` in the middle of `room`.
pub fn fit(aspect: f32, room: Rect) -> Rect {
    let w = room.w.min(room.h * aspect);
    let h = w / aspect;
    Rect { x: room.x + (room.w - w) / 2., y: room.y + (room.h - h) / 2., w, h }
}

/// A frame from one corner to the other: in the picture, not too small, and
/// as near as possible to the shape of the output (`out`, `picture`: width / height).
pub fn frame(a: (f64, f64), b: (f64, f64), out: f64, picture: f64) -> Crop {
    let clamp = |v: f64| v.clamp(0., 1.);
    let (ax, ay, bx, by) = (clamp(a.0), clamp(a.1), clamp(b.0), clamp(b.1));
    // Width per height in picture units.
    let k = out / picture;
    let mut w = (bx - ax).abs().max((by - ay).abs() * k).max(0.1);
    w = w.min(1.).min(k);
    let h = w / k;
    let x = if bx < ax { ax - w } else { ax };
    let y = if by < ay { ay - h } else { ay };
    Crop { x: x.clamp(0., 1. - w), y: y.clamp(0., 1. - h), w, h }
}

impl Stage {
    pub fn new(engine: Arc<dyn Engine>) -> Self {
        Self {
            engine,
            picture: None,
            given: Given::default(),
            springs: Springs::default(),
            texture: None,
            shown: 0,
            whole: Rect::default(),
            seen: Rc::default(),
            laser: Rc::default(),
            drag: None,
            asked: None,
            focused: Instant::now(),
            mark: (0.5, 0.5),
        }
    }

    fn on_picture(&self, at: Point<Pixels>) -> (f64, f64) {
        let r = self.whole;
        (((f32::from(at.x) - r.x) / r.w.max(1.)) as f64, ((f32::from(at.y) - r.y) / r.h.max(1.)) as f64)
    }

    fn crop_of(&self, (a, b): (Point<Pixels>, Point<Pixels>)) -> Crop {
        let shape = self.given.size.0.max(1) as f64 / self.given.size.1.max(1) as f64;
        frame(self.on_picture(a), self.on_picture(b), self.given.out as f64, shape)
    }

    fn release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((from, _)) = self.drag.take() else { return };
        let (x, y) = self.on_picture(at);
        let far = f32::from((at.x - from.x).abs().max((at.y - from.y).abs())) > 6.;
        if self.given.framing {
            if far {
                self.engine.send(Command::Crop(self.crop_of((from, at))));
            }
        } else if !far && self.given.tap_focus && (0. ..=1.).contains(&x) && (0. ..=1.).contains(&y) {
            self.focused = Instant::now();
            let point = Some(lenny_engine::Point { x, y });
            self.engine.send(Command::Set(Set { point, ..Default::default() }));
        }
        cx.notify();
    }

    /// One texture, written in place: no new image for each picture.
    fn upload(&mut self, window: &mut Window) -> Option<DynamicTexture> {
        let Some(p) = &self.picture else { return self.texture.map(|t| t.0) };
        let size = Size { width: DevicePixels(p.w as i32), height: DevicePixels(p.h as i32) };
        if let Some((old, _)) = self.texture.filter(|(_, s)| *s != size) {
            window.on_next_frame(move |window, _| window.on_next_frame(move |_, _| old.remove()));
            self.texture = None;
        }
        let done = match self.texture {
            Some(_) if self.shown == p.n => return self.texture.map(|t| t.0),
            Some((t, _)) => {
                window.update_dynamic_texture(t, Bounds { origin: Point::default(), size }, &p.bgra, p.w * 4)
            }
            None => window.create_dynamic_texture(size, &p.bgra, p.w * 4).map(|t| self.texture = Some((t, size))),
        };
        match done {
            Ok(()) => self.shown = p.n,
            Err(e) => log::warn!("picture: {e:#}"),
        }
        self.texture.map(|t| t.0)
    }

    fn paint(&mut self, room: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.paint_quad(fill(room, rgba(0x000000FF)));
        // Always there, not only during a drag: a quick click can end before
        // the next frame.
        let this = cx.entity();
        window.on_mouse_event(move |e: &MouseMoveEvent, _, _, cx| {
            this.update(cx, |t, cx| {
                if let Some(d) = &mut t.drag {
                    d.1 = e.position;
                    cx.notify();
                }
            });
        });
        let this = cx.entity();
        window.on_mouse_event(move |e: &MouseUpEvent, _, _, cx| this.update(cx, |t, cx| t.release(e.position, cx)));
        let g = self.given.clone();
        let scale = window.scale_factor();
        let all = Rect {
            x: room.origin.x.into(),
            y: room.origin.y.into(),
            w: room.size.width.into(),
            h: room.size.height.into(),
        };

        // Ask for the size on screen. Nothing on screen: no preview work.
        let want = (g.live && !g.hidden && all.w > 1.).then(|| {
            // In steps, so that a window that grows does not ask for each pixel.
            let step = |v: f32| ((v * scale / 64.).ceil() * 64.) as u32;
            (step(all.w), step(all.h))
        });
        if want != self.asked {
            self.asked = want;
            self.engine.send(Command::Preview(want));
        }
        if !g.live {
            self.springs = Springs::default();
            self.picture = None;
            return;
        }

        let c = if g.framing { Crop::default() } else { g.crop };
        let mut s = |name: &'static str, to: f32| self.springs.to(name, to, Motion::SCENE, window);
        let (cx_, cy, cw, ch) =
            (s("cx", c.x as f32), s("cy", c.y as f32), s("cw", c.w as f32).max(0.02), s("ch", c.h as f32).max(0.02));
        let shape = g.size.0.max(1) as f32 / g.size.1.max(1) as f32 * (c.w / c.h) as f32;
        let side = s("right", g.right);
        // The shape is sprung, not the edges: a window that is resized keeps up with the pointer.
        let aspect = s("aspect", shape.ln()).exp();
        let seen = fit(aspect, Rect { w: all.w - side, ..all });
        self.seen.set(seen);
        self.whole =
            Rect { x: seen.x - cx_ / cw * seen.w, y: seen.y - cy / ch * seen.h, w: seen.w / cw, h: seen.h / ch };
        let alpha = self.springs.from("show", 0., if g.hidden { 0. } else { 1. }, Motion::FADE, window);

        let whole = self.whole.bounds();
        if let Some(texture) = self.upload(window) {
            window.with_content_mask(Some(ContentMask { bounds: seen.bounds() }), |window| {
                if let Err(e) = window.paint_dynamic_texture(whole, texture) {
                    log::warn!("picture: {e:#}");
                }
                if alpha < 0.99 {
                    window.paint_quad(fill(whole, gpui_kit::black().opacity(1. - alpha)));
                }
            });
        }
        if g.hidden {
            return;
        }
        if g.framing {
            let c = self.drag.map_or(g.crop, |d| self.crop_of(d));
            self.paint_frame(c, window);
        } else if let Some(at) = g.point {
            self.mark = (at.0 as f32, at.1 as f32);
            self.paint_focus(window);
        }
    }

    /// The part that stays bright, with the corners of the logo.
    fn paint_frame(&self, c: Crop, window: &mut Window) {
        let r = self.whole;
        let f = Rect { x: r.x + c.x as f32 * r.w, y: r.y + c.y as f32 * r.h, w: c.w as f32 * r.w, h: c.h as f32 * r.h };
        let dim = rgba(0x000000A0);
        for b in [
            Rect { h: f.y - r.y, ..r },
            Rect { y: f.y + f.h, h: r.y + r.h - f.y - f.h, ..r },
            Rect { x: r.x, y: f.y, w: f.x - r.x, h: f.h },
            Rect { x: f.x + f.w, y: f.y, w: r.x + r.w - f.x - f.w, h: f.h },
        ] {
            window.paint_quad(fill(b.bounds(), dim));
        }
        let u = (f.w.min(f.h) / 940.).min(0.09);
        crate::parts::paint_mark(f.bounds(), 0., u, white(), on_stage().accent, window);
    }

    /// The corners close around the point, then step back.
    fn paint_focus(&mut self, window: &mut Window) {
        let age = self.focused.elapsed().as_secs_f32();
        let key = format!("grip {:?}", self.mark);
        let grip = self.springs.from(key, 1.5, 1., Motion::TOUCH, window);
        let alpha = if age < 1.6 { 1. } else { 0.4 };
        let alpha = self.springs.to("mark", alpha, Motion::FADE, window);
        if age < 1.7 {
            window.request_animation_frame();
        }
        let r = 32. * grip;
        let c = (self.whole.x + self.mark.0 * self.whole.w, self.whole.y + self.mark.1 * self.whole.h);
        let b = Rect { x: c.0 - r, y: c.1 - r, w: r * 2., h: r * 2. };
        let (ink, blue) = (white().opacity(alpha), on_stage().accent.opacity(alpha));
        crate::parts::paint_mark(b.bounds(), 0., r * 2. / 940. * 0.6, ink, blue, window);
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        div()
            .id("stage")
            .size_full()
            .when(self.given.framing, |el| el.cursor(CursorStyle::Crosshair))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, cx| {
                    if this.given.live && !this.given.hidden && !this.laser.get() {
                        this.drag = Some((e.position, e.position));
                        cx.notify();
                    }
                }),
            )
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let g = &mut this.given;
                if !g.live || g.framing {
                    return;
                }
                let notches = match e.delta {
                    ScrollDelta::Lines(l) | ScrollDelta::Pages(l) => l.y,
                    ScrollDelta::Pixels(d) => f32::from(d.y) / 40.,
                };
                // Equal turns of the wheel multiply: the zoom feels even.
                g.zoom = (g.zoom * 1.08f64.powf(notches as f64)).clamp(g.zooms.0, g.zooms.1);
                this.engine.send(Command::Set(Set { zoom: Some(g.zoom), ..Default::default() }));
                cx.notify();
            }))
            .child(
                canvas(|_, _, _| (), move |b, _, window, cx| this.update(cx, |this, cx| this.paint(b, window, cx)))
                    .size_full(),
            )
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // Lenny may go on without the window.
        self.engine.send(Command::Preview(None));
        if let Some((t, _)) = self.texture.take() {
            t.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_keeps_its_shape_in_any_room() {
        for (w, h) in [(1600., 900.), (400., 900.), (900., 300.)] {
            for a in [16. / 9., 9. / 16., 4. / 3., 1.] {
                let r = fit(a, Rect { x: 10., y: 20., w, h });
                assert!((r.w / r.h - a).abs() < 0.001);
                assert!(r.w <= w + 0.01 && r.h <= h + 0.01 && r.x >= 9.99 && r.y >= 19.99);
                assert!((r.w - w).abs() < 0.01 || (r.h - h).abs() < 0.01, "not the largest");
            }
        }
    }

    #[test]
    fn a_frame_has_the_shape_of_the_output_and_stays_inside() {
        let wide = 16. / 9.;
        for picture in [wide, 1. / wide, 4. / 3.] {
            for (a, b) in
                [((0.2, 0.2), (0.6, 0.5)), ((0.9, 0.9), (0.1, 0.0)), ((-1., 0.5), (3., 3.)), ((0.5, 0.5), (0.5, 0.5))]
            {
                let c = frame(a, b, wide, picture);
                assert!((c.w * picture / c.h - wide).abs() < 1e-9, "{c:?}");
                assert!(c.x >= 0. && c.y >= 0. && c.x + c.w <= 1. + 1e-9 && c.y + c.h <= 1. + 1e-9, "{c:?}");
                assert!(c.w >= 0.09);
            }
        }
    }
}
