//! The cat in the window. It looks at the pointer, and waves when it is
//! clicked. On the live picture it runs free: it can be dragged and has toys,
//! and the others in the call can see it too.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, CursorStyle, DispatchPhase, EventEmitter, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, Window, canvas, div, fill, point, px, rgb, size,
};
use lenny_engine::{Command, Engine, Sprite};

use crate::look::palette;
use crate::parts::{row, small};
use crate::play::{Play, Pose, Thing, Toy};
use crate::puppet::{H, LEFT, Mood, Puppet, TOP, W};
use crate::stage::Rect;

/// Windows wakes only each 15.6 ms: a wait of 16 would take two of these, and the cat would run at 36 fps.
const FRAME: Duration = Duration::from_millis(if cfg!(windows) { 10 } else { 16 });
/// Sitting still: blinking and looking around does not need 60 fps.
const SIT: Duration = Duration::from_millis(50);
/// Nobody draws it: look again after this time.
const REST: Duration = Duration::from_millis(250);
/// So far away the eyes are all the way to the side.
const REACH: f32 = 260.;

/// Where the cat runs, from the stage.
#[derive(Clone)]
pub struct Yard {
    pub seen: Rc<Cell<Rect>>,
    /// Tells the stage that the pointer is a laser.
    pub laser: Rc<Cell<bool>>,
}

/// A toy came or went, or the others see the cat now.
pub struct Changed;
impl EventEmitter<Changed> for Cat {}

pub struct Cat {
    engine: Arc<dyn Engine>,
    puppet: Puppet,
    /// Size of one of its pixels.
    pixel: f32,
    pointer: Option<Point<Pixels>>,
    /// Between its eyes, in the window.
    face: Rc<Cell<Point<Pixels>>>,
    drawn: bool,
    /// `None`: it sits where the window puts it.
    yard: Option<Yard>,
    play: Play,
    things: Vec<Thing>,
    /// Where the button went down on it.
    pressed: Option<Point<Pixels>>,
    menu: bool,
    /// The others see it. Off again at the next start: nobody should be surprised in a call.
    pub in_call: bool,
    /// The engine has sprites of ours.
    sent: bool,
}

/// Rows of one colour in one piece: column, row, length, colour.
fn runs(columns: usize, cells: &[Option<u32>]) -> Vec<(usize, usize, usize, u32)> {
    let mut runs = Vec::new();
    for (y, row) in cells.chunks(columns).enumerate() {
        let mut x = 0;
        while x < row.len() {
            let from = x;
            while x < row.len() && row[x] == row[from] {
                x += 1;
            }
            if let Some(c) = row[from] {
                runs.push((from, y, x - from, c));
            }
        }
    }
    runs
}

/// `foot`: the middle of the lower edge.
fn paint(columns: usize, cells: &[Option<u32>], foot: Point<Pixels>, pixel: f32, window: &mut Window) {
    // On whole device pixels, or thin lines show between the runs.
    let scale = window.scale_factor();
    let cell = (pixel * scale).round().max(1.) / scale;
    let snap = |v: f32| (v * scale).round() / scale;
    let left = snap(f32::from(foot.x) - columns as f32 * cell / 2.);
    let top = snap(f32::from(foot.y)) - (cells.len() / columns.max(1)) as f32 * cell;
    for (x, y, n, c) in runs(columns, cells) {
        let at = point(px(left + x as f32 * cell), px(top + y as f32 * cell));
        window.paint_quad(fill(Bounds::new(at, size(px(n as f32 * cell), px(cell))), rgb(c)));
    }
}

/// 1 to 12, from the days since 1970.
fn month(days: u64) -> u64 {
    // Years that start in March, as in "chrono-compatible low-level date algorithms".
    let of_era = (days + 719_468) % 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    if m < 10 { m + 3 } else { m - 9 }
}

impl Cat {
    pub fn new(engine: Arc<dyn Engine>, cx: &mut Context<Self>) -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let (mut last, mut missed) = (Instant::now(), 0);
            loop {
                let wait = this.update(cx, |this, cx| {
                    // In a call it moves also when the window is hidden.
                    let seen = this.drawn || this.in_call && this.yard.is_some();
                    if !seen {
                        // One late frame is not the end: the cat would stop in the middle of a jump.
                        missed += 1;
                        return if missed > 6 { REST } else { FRAME };
                    }
                    missed = 0;
                    let dt = last.elapsed().as_secs_f32().min(0.1);
                    last = Instant::now();
                    if this.step(dt, cx) {
                        this.drawn = false;
                        cx.notify();
                    }
                    if this.yard.is_some() { FRAME } else { SIT }
                });
                let Ok(wait) = wait else { break };
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
        Self {
            engine,
            puppet: Puppet::new(now.subsec_nanos(), month(now.as_secs() / 86_400) == 12),
            pixel: 2.,
            pointer: None,
            face: Rc::default(),
            drawn: false,
            yard: None,
            play: Play::new(now.subsec_nanos()),
            things: Vec::new(),
            pressed: None,
            menu: false,
            in_call: false,
            sent: false,
        }
    }

    /// True: it looks another way than before.
    fn step(&mut self, dt: f32, cx: &mut Context<Self>) -> bool {
        let Some(yard) = &self.yard else {
            let look = self.pointer.map(|p| {
                let d = p - self.face.get();
                let far = |v: Pixels| (f32::from(v) / REACH).clamp(-1., 1.);
                (far(d.x), far(d.y))
            });
            return self.puppet.step(dt, look);
        };
        let area = yard.seen.get();
        if area.w < 60. * self.pixel {
            return false;
        }
        let pointer = self.pointer.map(|p| (f32::from(p.x), f32::from(p.y)));
        self.play.pixel = self.pixel;
        if self.play.step(dt, area, pointer) {
            // It has won.
            self.puppet.hop();
            cx.emit(Changed);
        }
        yard.laser.set(self.play.busy());
        self.puppet.purrs = self.play.purrs();
        let films = self.play.toy == Toy::None && !self.play.purrs();
        self.puppet.mood = if films { Mood::Film } else { Mood::Home };
        self.puppet.step(dt, self.play.look(pointer));
        let cat = match self.play.pose(pointer) {
            Pose::Art(thing) => thing,
            Pose::Sit => {
                let (x, y) = self.play.at;
                // Its body is not in the middle of the drawing.
                let x = x + (W as f32 / 2. - LEFT as f32 - 12.) * self.pixel;
                let mut cells = self.puppet.picture().to_vec();
                if let Some(sunk) = self.play.sunk() {
                    // In the box: the tail is in it too, and what is deeper than the floor is not there.
                    for (i, cell) in cells.iter_mut().enumerate() {
                        if i / W > TOP + 15 && (i % W).abs_diff(LEFT + 12) > 12 {
                            *cell = None;
                        }
                    }
                    cells.truncate((H - sunk) * W);
                }
                Thing { at: (x, y), columns: W, cells }
            }
        };
        let things: Vec<Thing> = std::iter::once(cat).chain(self.play.toys(pointer)).collect();
        if things == self.things && self.sent == self.in_call {
            return false;
        }
        self.things = things;
        self.share(area);
        true
    }

    /// The same on the picture of the other apps.
    fn share(&mut self, area: Rect) {
        if !self.in_call {
            return self.hide();
        }
        let sprites = self.things.iter().map(|t| Sprite {
            x: ((t.at.0 - area.x) / area.w) as f64,
            y: ((t.at.1 - area.y) / area.h) as f64,
            cell: (self.pixel / area.h) as f64,
            columns: t.columns,
            cells: t.cells.iter().map(|c| c.map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8])).collect(),
        });
        self.engine.send(Command::Sprites(sprites.collect()));
        self.sent = true;
    }

    fn hide(&mut self) {
        if std::mem::take(&mut self.sent) {
            self.engine.send(Command::Sprites(vec![]));
        }
    }

    pub fn point_at(&mut self, at: Option<Point<Pixels>>) {
        self.pointer = at;
    }

    /// It is not on the picture any more, also not in the call.
    pub fn leave(&mut self) {
        if let Some(yard) = self.yard.take() {
            yard.laser.set(false);
            (self.menu, self.pressed) = (false, None);
            self.play.take(Toy::None, Rect::default());
            self.play.drop();
            self.hide();
        }
    }

    /// Before each draw of the window: it sits in one place.
    pub fn be(&mut self, mood: Mood, pixel: f32) {
        self.leave();
        if self.puppet.mood != mood && mood != Mood::Sleep {
            self.puppet.hop();
        }
        (self.puppet.mood, self.pixel) = (mood, pixel);
    }

    /// Before each draw of the window: it runs free on the picture.
    pub fn roam(&mut self, yard: Yard) {
        (self.yard, self.pixel) = (Some(yard), 2.);
    }

    /// The key for the toys.
    pub fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = self.yard.is_some() && !self.menu;
        cx.notify();
    }

    /// Takes the toys away. False: there were none, or only those that the cat found itself.
    pub fn calm(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.menu || self.play.toy != Toy::None && !self.play.auto;
        self.menu = false;
        self.play.take(Toy::None, Rect::default());
        cx.emit(Changed);
        cx.notify();
        had
    }

    pub fn show_in_call(&mut self, on: bool, cx: &mut Context<Self>) {
        (self.in_call, self.menu) = (on, false);
        cx.emit(Changed);
        cx.notify();
    }

    fn take(&mut self, toy: Toy, cx: &mut Context<Self>) {
        let toy = if self.play.toy == toy && !self.play.auto { Toy::None } else { toy };
        if let Some(yard) = &self.yard {
            self.play.take(toy, yard.seen.get());
        }
        self.menu = false;
        cx.emit(Changed);
        cx.notify();
    }

    /// Width and height on the screen.
    pub fn room(pixel: f32) -> (f32, f32) {
        (W as f32 * pixel, H as f32 * pixel)
    }

    /// From its left edge to the middle of its body.
    pub fn middle(pixel: f32) -> f32 {
        (LEFT as f32 + 12.) * pixel
    }

    fn free(&mut self, area: Rect, cx: &mut Context<Self>) -> AnyElement {
        let pixel = self.pixel;
        let things: Vec<_> = self.things.iter().map(|t| (t.at, t.columns, t.cells.clone())).collect();
        let (this, corner) = (cx.entity(), self.face.clone());
        // The place of this element in the window, from the last draw.
        let origin = self.face.get();
        let (x, y) = (self.play.at.0 - f32::from(origin.x), self.play.at.1 - f32::from(origin.y));
        let picture = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                corner.set(b.origin);
                for ((x, y), columns, cells) in &things {
                    paint(*columns, cells, point(px(*x), px(*y)), pixel, window);
                }
                // The hand is faster than the cat: these must not depend on what is under the pointer.
                let t = this.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, _, _, cx| {
                    t.update(cx, |t, _| {
                        let spot = |p: Point<Pixels>| (f32::from(p.x), f32::from(p.y));
                        if let Some(last) = t.pointer.filter(|_| t.pressed.is_none()) {
                            t.play.stroke(spot(last), spot(e.position));
                        }
                        t.pointer = Some(e.position);
                        let far = t.pressed.is_some_and(|p| (e.position - p).magnitude() > 4.);
                        if far && !t.play.held() {
                            t.menu = false;
                            t.play.grab((e.position.x.into(), e.position.y.into()));
                        }
                    });
                });
                let t = this.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        t.update(cx, |t, _| _ = t.play.let_go((e.position.x.into(), e.position.y.into())));
                    }
                });
                let t = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    t.update(cx, |t, cx| {
                        if t.pressed.take().is_none() {
                            return;
                        }
                        if t.play.held() {
                            t.play.drop();
                        } else {
                            t.puppet.hop();
                            t.toggle_menu(cx);
                        }
                    });
                });
            },
        )
        .absolute()
        .size_full();
        let body = div()
            .id("cat-body")
            .absolute()
            .left(px(x - 16. * pixel))
            .top(px(y - 36. * pixel))
            .w(px(32. * pixel))
            .h(px(36. * pixel))
            .occlude()
            .cursor(if self.play.held() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.pressed = Some(e.position);
                    cx.stop_propagation();
                }),
            );
        let menu = self.menu.then(|| {
            const WIDE: f32 = 396.;
            let p = palette(cx);
            let label = if self.in_call { "Hide in the call" } else { "Show in the call" };
            let left = (x - WIDE / 2.).min(area.x - f32::from(origin.x) + area.w - WIDE - 8.).max(8.);
            row()
                .absolute()
                .left(px(left))
                .top(px((y - 40. * pixel - 48.).max(8.)))
                .w(px(WIDE))
                .p(px(6.))
                .gap(px(4.))
                .justify_center()
                .rounded(px(14.))
                .bg(p.panel)
                .border_1()
                .border_color(p.border)
                .occlude()
                .child(small("laser", "Laser", p.text, &p).on_click(cx.listener(|t, _, _, cx| t.take(Toy::Laser, cx))))
                .child(small("ball", "Ball", p.text, &p).on_click(cx.listener(|t, _, _, cx| t.take(Toy::Ball, cx))))
                .child(small("fish", "Fish", p.text, &p).on_click(cx.listener(|t, _, _, cx| t.take(Toy::Treat, cx))))
                .child(small("box", "Box", p.text, &p).on_click(cx.listener(|t, _, _, cx| t.take(Toy::Box, cx))))
                .child(
                    small("in-call", label, p.accent, &p)
                        .on_click(cx.listener(|t, _, _, cx| t.show_in_call(!t.in_call, cx))),
                )
        });
        // While the pointer is the laser or has the fish, the cat is no button.
        let body = (!self.play.busy()).then_some(body);
        div().size_full().relative().child(picture).children(body).children(menu).into_any_element()
    }
}

impl Drop for Cat {
    fn drop(&mut self) {
        // Lenny may go on without the window.
        self.hide();
    }
}

impl Render for Cat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn = true;
        if let Some(yard) = &self.yard {
            let area = yard.seen.get();
            return self.free(area, cx);
        }
        let (pixel, face, cells) = (self.pixel, self.face.clone(), self.puppet.picture().to_vec());
        let (w, h) = Self::room(pixel);
        div()
            .id("cat")
            .w(px(w))
            .h(px(h))
            .flex_shrink_0()
            .on_click(cx.listener(|this, _, _, _| this.puppet.tap()))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        face.set(b.origin + point(px(Self::middle(pixel)), px((TOP as f32 + 11.) * pixel)));
                        paint(W, &cells, point(b.center().x, b.bottom()), pixel, window);
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::month;

    #[test]
    fn months() {
        // 1970-01-01, 1970-12-31, 2024-02-29, 2024-03-01, 2026-12-25.
        assert_eq!([0, 364, 19_782, 19_783, 20_812].map(month), [1, 12, 2, 3, 12]);
    }
}
