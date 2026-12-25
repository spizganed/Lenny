//! Small shared pieces: the parts of `Parts.kt`, for a mouse.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, ElementId, EventEmitter, FontWeight, Hsla, KeyDownEvent, MouseButton,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Render, Role, SharedString, Stateful, Window, canvas, div, fill,
    point, px, relative, size, svg, transparent_black,
};
use std::time::Instant;

use crate::look::{DISPLAY, Palette, cobalt, white};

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
        .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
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

/// A button in a row of settings.
pub fn small(id: impl Into<ElementId>, label: impl Into<SharedString>, color: Hsla, p: &Palette) -> Stateful<Div> {
    let label = label.into();
    tap(row().justify_center(), id, label.clone(), p.control, p)
        .h(px(34.))
        .px(px(16.))
        .flex_shrink_0()
        .rounded(px(10.))
        .child(txt(label, 13., 600, color))
}

pub fn switch(id: &'static str, name: &'static str, on: bool, at: f32, p: &Palette) -> Stateful<Div> {
    tap(div(), id, name, mix(p.border, cobalt(), at.clamp(0., 1.)), p)
        .role(Role::Switch)
        .aria_toggled(on.into())
        .relative()
        .flex_shrink_0()
        .w(px(42.))
        .h(px(24.))
        .rounded_full()
        .child(div().absolute().top(px(3.)).left(px(3. + 18. * at)).size(px(18.)).rounded_full().bg(white()))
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

/// Drag, click, or the arrow keys. It stands on marks.
pub struct Slider {
    count: usize,
    index: usize,
    held: bool,
    /// The phone sets it. It only shows where.
    quiet: bool,
    /// Left edge and width on the screen.
    place: Rc<Cell<(f32, f32)>>,
}

pub struct Turned(pub usize);
impl EventEmitter<Turned> for Slider {}

const THUMB: f32 = 14.;

impl Slider {
    pub fn new(count: usize, index: usize) -> Self {
        Self { count, index, held: false, quiet: false, place: Rc::default() }
    }

    /// The value also changes from outside: from the phone, or a reset to Auto.
    pub fn follow(&mut self, index: usize, quiet: bool, cx: &mut Context<Self>) {
        if (index != self.index || quiet != self.quiet) && !self.held {
            (self.index, self.quiet) = (index, quiet);
            cx.notify();
        }
    }

    fn go(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.index {
            self.index = index;
            cx.emit(Turned(index));
            cx.notify();
        }
    }

    fn drag(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let (left, width) = self.place.get();
        let at = ((f32::from(x) - left - THUMB / 2.) / (width - THUMB).max(1.)).clamp(0., 1.);
        self.go((at * self.count.saturating_sub(1) as f32).round() as usize, cx);
    }
}

impl Render for Slider {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::look::palette(cx);
        let at = self.index as f32 / self.count.saturating_sub(1).max(1) as f32;
        let (this, place, quiet) = (cx.entity(), self.place.clone(), self.quiet);
        div()
            .id("slider")
            .h(px(22.))
            .w_full()
            .rounded(px(6.))
            .cursor_pointer()
            .tab_index(0)
            .role(Role::Slider)
            .focus_visible(move |s| s.border_1().border_color(p.accent))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                match e.keystroke.key.as_str() {
                    "left" | "down" => this.go(this.index.saturating_sub(1), cx),
                    "right" | "up" => this.go((this.index + 1).min(this.count.saturating_sub(1)), cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui_kit::MouseDownEvent, _, cx| {
                    this.held = true;
                    this.drag(e.position.x, cx);
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, window, _| {
                        let (left, width) = (f32::from(b.left()), f32::from(b.size.width));
                        place.set((left, width));
                        let (y, x) = (f32::from(b.center().y), left + THUMB / 2. + at * (width - THUMB));
                        let mut bar = |from: f32, to: f32, h: f32, c: Hsla| {
                            let b = Bounds::new(point(px(from), px(y - h / 2.)), size(px((to - from).max(0.)), px(h)));
                            window.paint_quad(fill(b, c).corner_radii(px(h / 2.)));
                        };
                        bar(left, left + width, 4., p.border);
                        bar(left, x, 4., if quiet { p.muted.opacity(0.5) } else { p.accent });
                        bar(x - THUMB / 2., x + THUMB / 2., THUMB, if quiet { p.muted } else { p.accent });
                        // Always there, not only while held: a quick press can end
                        // before the next frame. The pointer may leave the slider.
                        let t = this.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, _, _, cx| {
                            t.update(cx, |t, cx| {
                                if t.held {
                                    t.drag(e.position.x, cx);
                                }
                            });
                        });
                        let t = this.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| t.update(cx, |t, _| t.held = false));
                    },
                )
                .size_full(),
            )
    }
}
