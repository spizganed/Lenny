//! Small shared pieces: the parts of `Parts.kt`, for a mouse.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, CursorStyle, Div, ElementId, EventEmitter, FontWeight, Hsla, MouseButton,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Render, Role, ScrollDelta, SharedString, Stateful, Window,
    canvas, div, fill, point, px, relative, size, svg, transparent_black,
};
use std::time::Instant;

use crate::look::{DISPLAY, LONGEST_STEP, Motion, Palette, Soft, cobalt, white};

pub fn txt(text: impl Into<SharedString>, px_: f32, weight: u16, color: Hsla) -> Div {
    div().text_size(px(px_)).font_weight(FontWeight(weight as f32)).text_color(color).child(text.into())
}

pub fn title(text: impl Into<SharedString>, px_: f32, color: Hsla) -> Div {
    txt(text, px_, 600, color).font_family(DISPLAY)
}

pub fn icon(path: &'static str, size: f32, color: Hsla) -> impl IntoElement {
    svg().path(path).size(px(size)).flex_shrink_0().text_color(color)
}

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn col() -> Div {
    div().flex().flex_col()
}

fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    a.blend(b.opacity(t))
}

/// What every clickable thing has: name, keyboard, hand, and it answers to the pointer.
pub fn tap(el: Div, id: impl Into<ElementId>, name: impl Into<SharedString>, rest: Hsla, p: &Palette) -> Stateful<Div> {
    let (hover, press, ring) = (mix(rest, p.text, 0.08), mix(rest, p.text, 0.16), p.accent);
    el.id(id)
        .tab_index(0)
        .role(Role::Button)
        .aria_label(name)
        .cursor_pointer()
        .bg(rest)
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(press))
        .focus_visible(move |s| s.border_1().border_color(ring))
        // A press must not move the window or reach the picture behind.
        .occlude()
}

pub fn round_button(
    id: &'static str,
    path: &'static str,
    name: &'static str,
    side: f32,
    on: bool,
    rest: Hsla,
    p: &Palette,
) -> Stateful<Div> {
    let (back, front) = if on { (p.text, p.page.opacity(1.)) } else { (rest, p.text) };
    tap(row().justify_center(), id, name, back, p)
        .aria_toggled(on.into())
        .size(px(side))
        .flex_shrink_0()
        .rounded_full()
        .child(icon(path, side * 0.45, front))
}

pub fn button(id: &'static str, label: impl Into<SharedString>, main: bool, p: &Palette) -> Stateful<Div> {
    let label = label.into();
    let (back, front) = if main { (cobalt(), white()) } else { (p.control, p.text) };
    tap(row().justify_center(), id, label.clone(), back, p)
        .h(px(44.))
        .px(px(22.))
        .rounded(px(14.))
        .child(txt(label, 15., 600, front))
}

/// Choices in a row with one thumb that slides to the selected one. `at` is
/// the place of the thumb, from a spring.
pub fn segments(
    id: &'static str,
    items: Vec<SharedString>,
    selected: Option<usize>,
    at: f32,
    height: f32,
    p: &Palette,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let n = items.len().max(1) as f32;
    let pick = Rc::new(pick);
    let muted = p.muted;
    row()
        .relative()
        .h(px(height))
        .when(selected.is_some(), |el| {
            el.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(at / n))
                    .w(relative(1. / n))
                    .rounded_full()
                    .bg(cobalt()),
            )
        })
        .children(items.into_iter().enumerate().map(|(i, label)| {
            let on = selected == Some(i);
            let pick = pick.clone();
            tap(row().justify_center(), (id, i), label.clone(), transparent_black(), p)
                .relative()
                .role(Role::RadioButton)
                .aria_toggled(on.into())
                .h_full()
                .flex_1()
                .flex_basis(px(0.))
                .rounded_full()
                .child(txt(label, 13., 600, if on { white() } else { muted }))
                .on_click(move |_, window, cx| pick(i, window, cx))
        }))
}

/// A group of settings with its name.
pub fn card(name: &'static str, p: &Palette) -> Div {
    col()
        .mt(px(14.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(20.))
        .bg(p.panel)
        .border_1()
        .border_color(p.border)
        .child(txt(name, 13., 600, p.muted))
}

pub fn switch(id: &'static str, label: &'static str, on: bool, at: f32, p: &Palette) -> Stateful<Div> {
    let track = mix(p.border, cobalt(), at.clamp(0., 1.));
    tap(row().justify_between(), id, label, transparent_black(), p)
        .role(Role::Switch)
        .aria_toggled(on.into())
        .h(px(48.))
        .px(px(10.))
        .rounded(px(12.))
        .child(txt(label, 15., 500, p.text))
        .child(
            div()
                .relative()
                .w(px(46.))
                .h(px(28.))
                .rounded_full()
                .bg(track)
                .child(div().absolute().top(px(4.)).left(px(4. + 18. * at)).size(px(20.)).rounded_full().bg(white())),
        )
}

/// The app icon in any shape inside `frame`: the corners stretch apart, `ring`
/// is the size of the lens (1 as in the icon), `u` one unit of the icon.
pub fn paint_mark(frame: Bounds<Pixels>, ring: f32, u: f32, ink: Hsla, blue: Hsla, window: &mut Window) {
    let w = 62. * u;
    let (l, t) = (f32::from(frame.left()), f32::from(frame.top()));
    let (r, b) = (f32::from(frame.right()), f32::from(frame.bottom()));
    let mut bar = |x: f32, y: f32, bw: f32, bh: f32, c: Hsla| {
        window.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(bw), px(bh))), c));
    };
    let arm = 274. * u;
    // In a narrow frame the long corner stops before the next one.
    let long = 470. * u;
    let across = long.min(r - l - 400. * u);
    bar(l, t, arm, w, ink);
    bar(l, t + w, w, arm - w, ink);
    bar(r - arm, t, arm, w, ink);
    bar(r - w, t + w, w, arm - w, ink);
    bar(r - arm, b - w, arm, w, ink);
    bar(r - w, b - arm, w, arm - w, ink);
    bar(l, b - w, across, w, blue);
    bar(l, b - long, w, long - w, blue);
    if ring > 0.01 {
        let radius = 262. * u * ring + w / 2.;
        let c = frame.center();
        let bounds = Bounds::new(point(c.x - px(radius), c.y - px(radius)), size(px(radius * 2.), px(radius * 2.)));
        window.paint_quad(gpui_kit::quad(
            bounds,
            px(radius),
            transparent_black(),
            px(w),
            blue,
            gpui_kit::BorderStyle::Solid,
        ));
    }
}

pub fn logo(side: f32, p: Palette) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| paint_mark(b, 1., f32::from(b.size.width) / 940., p.text, p.accent, window),
    )
    .size(px(side))
    .flex_shrink_0()
}

/// Turns while it is on screen.
pub fn spinner(side: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            window.request_animation_frame();
            let turn = clock() * 7.;
            let c = b.center();
            let r = f32::from(b.size.width) / 2. - 1.5;
            let at = |a: f32| point(c.x + px(r * a.cos()), c.y + px(r * a.sin()));
            let mut arc = |from: f32, len: f32, color: Hsla| {
                let mut path = PathBuilder::stroke(px(2.5));
                path.move_to(at(from));
                for i in 1..=24 {
                    path.line_to(at(from + len * i as f32 / 24.));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            arc(0., std::f32::consts::TAU, color.opacity(0.22));
            arc(turn, 1.6, color);
        },
    )
    .size(px(side))
    .flex_shrink_0()
    .into_any_element()
}

/// Seconds since the first call, for things that loop.
pub fn clock() -> f32 {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    // A float loses its small steps after hours.
    (START.elapsed().as_millis() % 3_600_000) as f32 / 1000.
}

/// A ruler under a fixed needle. It follows the pointer, glides after a
/// flick, and settles on a mark. The wheel moves it mark by mark.
pub struct Dial {
    count: usize,
    major: usize,
    soft: Soft,
    /// Where it settles. `None` while held or gliding.
    goal: Option<f32>,
    held: Option<(f32, Instant)>,
    index: usize,
    last: Instant,
}

pub struct Turned(pub usize);
impl EventEmitter<Turned> for Dial {}

const GAP: f32 = 13.;

impl Dial {
    pub fn new(count: usize, major: usize, index: usize) -> Self {
        let soft = Soft { at: index as f32, speed: 0. };
        Self { count, major, soft, goal: Some(index as f32), held: None, index, last: Instant::now() }
    }

    /// The value also changes from outside: from the phone, or a reset to Auto.
    pub fn follow(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.index && self.held.is_none() && self.goal.is_some() {
            self.index = index;
            self.goal = Some(index as f32);
            cx.notify();
        }
    }

    fn end(&self) -> f32 {
        self.count.saturating_sub(1) as f32
    }

    fn report(&mut self, cx: &mut Context<Self>) {
        let now = self.soft.at.round().clamp(0., self.end()) as usize;
        if now != self.index {
            self.index = now;
            cx.emit(Turned(now));
        }
    }

    fn advance(&mut self, window: &Window, cx: &mut Context<Self>) {
        let dt = self.last.elapsed().as_secs_f32().min(LONGEST_STEP);
        self.last = Instant::now();
        if self.held.is_some() {
            return;
        }
        let moving = match self.goal {
            Some(goal) => self.soft.step(goal, dt, Motion::PART, 0.002),
            None => {
                self.soft.at += self.soft.speed * dt;
                self.soft.speed *= (-4.5 * dt).exp();
                if self.soft.speed.abs() < 3. || self.soft.at < 0. || self.soft.at > self.end() {
                    self.goal = Some(self.soft.at.round().clamp(0., self.end()));
                }
                self.report(cx);
                true
            }
        };
        if moving {
            window.request_animation_frame();
        }
    }

    fn drag(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some((from, when)) = self.held else { return };
        let over = self.soft.at < 0. || self.soft.at > self.end();
        let step = (from - x) / GAP * if over { 0.3 } else { 1. };
        let dt = when.elapsed().as_secs_f32().max(0.001);
        self.soft.at += step;
        self.soft.speed += (step / dt - self.soft.speed) * 0.35;
        self.held = Some((x, Instant::now()));
        self.report(cx);
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some((_, when)) = self.held.take() {
            // Held still before the release: no flick.
            if when.elapsed().as_millis() > 60 {
                self.soft.speed = 0.;
            }
            self.goal = None;
            cx.notify();
        }
    }
}

impl Render for Dial {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance(window, cx);
        let p = crate::look::on_stage();
        let (at, count, major) = (self.soft.at, self.count, self.major);
        let this = cx.entity();
        div()
            .id("dial")
            .h(px(56.))
            .w_full()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, cx| {
                    this.held = Some((e.position.x.into(), Instant::now()));
                    this.soft.speed = 0.;
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(|this, e: &gpui_kit::ScrollEvent, _, cx| {
                let up = match e.delta {
                    ScrollDelta::Lines(l) | ScrollDelta::Pages(l) => l.y + l.x,
                    ScrollDelta::Pixels(d) => f32::from(d.y + d.x) / 24.,
                };
                let from = this.goal.unwrap_or(this.soft.at);
                let to = (from + up).clamp(0., this.end());
                // Pixels add up to a mark, lines are whole marks.
                this.goal = Some(if !matches!(e.delta, ScrollDelta::Pixels(_)) { to.round() } else { to });
                let now = to.round() as usize;
                if now != this.index {
                    this.index = now;
                    cx.emit(Turned(now));
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let mid = f32::from(b.center().x);
                        let y = f32::from(b.center().y);
                        let half = f32::from(b.size.width) / 2.;
                        let reach = (half / GAP) as i32 + 1;
                        let mut bar = |x: f32, w: f32, h: f32, c: Hsla| {
                            let b = Bounds::new(point(px(x - w / 2.), px(y - h / 2.)), size(px(w), px(h)));
                            window.paint_quad(fill(b, c).corner_radii(px(w / 2.)));
                        };
                        for i in (at.round() as i32 - reach).max(0)..=(at.round() as i32 + reach).min(count as i32 - 1)
                        {
                            let x = mid + (i as f32 - at) * GAP;
                            let far = ((x - mid).abs() / half).min(1.);
                            let big = (i as usize).is_multiple_of(major);
                            let (h, a) = if big { (20., 0.9) } else { (12., 0.45) };
                            bar(x, 1.5, h, p.text.opacity((1. - far * far) * a));
                        }
                        bar(mid, 3., 34., p.accent);
                        // Always there, not only while held: a quick press can end
                        // before the next frame. The pointer may leave the dial.
                        let t = this.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, _, _, cx| {
                            t.update(cx, |t, cx| t.drag(e.position.x.into(), cx));
                        });
                        let t = this.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| t.update(cx, |t, cx| t.release(cx)));
                    },
                )
                .size_full(),
            )
    }
}
