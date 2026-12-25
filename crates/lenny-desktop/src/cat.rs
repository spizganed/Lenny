//! The cat in the window. It looks at the pointer, and waves when it is clicked.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Context, Pixels, Point, Render, Window, canvas, div, fill, point, px, rgb, size};

use crate::puppet::{H, LEFT, Mood, Puppet, TOP, W};

const FRAME: Duration = Duration::from_millis(16);
/// Nobody draws it: look again after this time.
const REST: Duration = Duration::from_millis(250);
/// So far away the eyes are all the way to the side.
const REACH: f32 = 260.;

pub struct Cat {
    puppet: Puppet,
    /// Size of one of its pixels.
    pixel: f32,
    pointer: Option<Point<Pixels>>,
    /// Between its eyes, in the window.
    face: Rc<Cell<Point<Pixels>>>,
    drawn: bool,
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
    pub fn new(cx: &mut Context<Self>) -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                let step = this.update(cx, |this, cx| {
                    let dt = last.elapsed().as_secs_f32().min(0.1);
                    let look = this.pointer.map(|p| {
                        let d = p - this.face.get();
                        let far = |v: Pixels| (f32::from(v) / REACH).clamp(-1., 1.);
                        (far(d.x), far(d.y))
                    });
                    let seen = this.drawn;
                    if this.puppet.step(dt, look) {
                        this.drawn = false;
                        cx.notify();
                    }
                    seen
                });
                last = Instant::now();
                let Ok(seen) = step else { break };
                cx.background_executor().timer(if seen { FRAME } else { REST }).await;
            }
        })
        .detach();
        Self {
            puppet: Puppet::new(now.subsec_nanos(), month(now.as_secs() / 86_400) == 12),
            pixel: 2.,
            pointer: None,
            face: Rc::default(),
            drawn: false,
        }
    }

    pub fn point_at(&mut self, at: Option<Point<Pixels>>) {
        self.pointer = at;
    }

    /// Before each draw of the window.
    pub fn be(&mut self, mood: Mood, pixel: f32) {
        if self.puppet.mood != mood && mood != Mood::Sleep {
            self.puppet.hop();
        }
        (self.puppet.mood, self.pixel) = (mood, pixel);
    }

    /// Width and height on the screen.
    pub fn room(pixel: f32) -> (f32, f32) {
        (W as f32 * pixel, H as f32 * pixel)
    }

    /// From its left edge to the middle of its body.
    pub fn middle(pixel: f32) -> f32 {
        (LEFT as f32 + 12.) * pixel
    }
}

impl Render for Cat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn = true;
        let (pixel, face) = (self.pixel, self.face.clone());
        // Rows of one colour in one piece.
        let mut runs: Vec<(usize, usize, usize, u32)> = Vec::new();
        for (y, row) in self.puppet.picture().chunks(W).enumerate() {
            let mut x = 0;
            while x < W {
                let from = x;
                while x < W && row[x] == row[from] {
                    x += 1;
                }
                if let Some(c) = row[from] {
                    runs.push((from, y, x - from, c));
                }
            }
        }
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
                        let eyes = point(px(Self::middle(pixel)), px((TOP as f32 + 11.) * pixel));
                        face.set(b.origin + eyes);
                        // On whole device pixels, or thin lines show between the runs.
                        let scale = window.scale_factor();
                        let cell = (pixel * scale).round().max(1.) / scale;
                        let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
                        let (left, floor) = (snap(b.left()), snap(b.bottom()));
                        for (x, y, n, c) in &runs {
                            let at = point(left + px(*x as f32 * cell), floor - px((H - y) as f32 * cell));
                            let run = size(px(*n as f32 * cell), px(cell));
                            window.paint_quad(fill(Bounds::new(at, run), rgb(*c)));
                        }
                    },
                )
                .size_full(),
            )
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
