//! The cat runs around on the picture: after the laser, after the ball, or
//! where a hand drops it. Only the movement, no window. Lengths in the art are
//! pixels of the cat, [`Play::pixel`] on the screen each.

use std::f32::consts::TAU;
use std::sync::LazyLock;

use crate::puppet::colour;
use crate::stage::Rect;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Toy {
    #[default]
    None,
    /// The pointer is the red dot.
    Laser,
    Ball,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    Sit,
    Run,
    /// Before a jump, for this long.
    Crouch(f32),
    /// Jumps by itself.
    Leap,
    Held,
    /// Dropped by the hand.
    Fall,
}

/// Rows of letters, as in `puppet.rs`.
pub struct Art {
    pub columns: usize,
    pub cells: Vec<Option<u32>>,
}

/// Eight steps of a run, then hangs, crouches, leaps, looks up. All look to the left.
static ART: LazyLock<Vec<Art>> = LazyLock::new(|| {
    let art = include_str!("../assets/cat-play.txt").trim_end().split("\n\n");
    art.map(|rows| Art {
        columns: rows.lines().next().map_or(0, str::len),
        cells: rows.lines().flat_map(|row| row.chars().map(colour)).collect(),
    })
    .collect()
});
const STEPS: usize = 8;
/// The body in the drawings of the run, whose boxes are all the same.
const RUN_MIDDLE: f32 = 22.;

/// One thing on the picture. `at` is the middle of its lower edge.
#[derive(PartialEq)]
pub struct Thing {
    pub at: (f32, f32),
    pub columns: usize,
    pub cells: Vec<Option<u32>>,
}

/// What stands for the cat now.
pub enum Pose {
    /// The puppet, from the front.
    Sit,
    Art(Thing),
}

pub struct Play {
    pub pixel: f32,
    pub toy: Toy,
    /// The feet, in the window.
    pub at: (f32, f32),
    speed: (f32, f32),
    act: Act,
    right: bool,
    /// How far it ran, for the legs.
    gait: f32,
    /// The hand, and how fast it goes.
    hand: ((f32, f32), (f32, f32)),
    ball: ((f32, f32), (f32, f32)),
    /// Until it may hit the ball or jump again.
    rest: f32,
    hits: u32,
    age: f32,
    seed: u32,
    placed: bool,
}

const GRAVITY: f32 = 900.;
const RUN: f32 = 200.;
/// From the hand down to the feet.
const HANGS: f32 = 34.;
const BALL: f32 = 4.;

fn far(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

impl Play {
    pub fn new(seed: u32) -> Self {
        Self {
            pixel: 2.,
            toy: Toy::None,
            at: (0., 0.),
            speed: (0., 0.),
            act: Act::Sit,
            right: false,
            gait: 0.,
            hand: ((0., 0.), (0., 0.)),
            ball: ((0., 0.), (0., 0.)),
            rest: 0.,
            hits: 0,
            age: 0.,
            seed: seed | 1,
            placed: false,
        }
    }

    fn chance(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }

    pub fn held(&self) -> bool {
        self.act == Act::Held
    }

    pub fn grab(&mut self, hand: (f32, f32)) {
        (self.act, self.hand) = (Act::Held, (hand, (0., 0.)));
    }

    /// Lets go. A fast hand throws it.
    pub fn drop(&mut self) {
        if self.held() {
            let most = 420. * self.pixel;
            let limit = |v: f32| v.clamp(-most, most);
            self.speed = (limit(self.hand.1.0), limit(self.hand.1.1));
            self.act = Act::Fall;
        }
    }

    pub fn take(&mut self, toy: Toy, area: Rect) {
        (self.toy, self.hits, self.age, self.rest) = (toy, 0, 0., 0.);
        if toy == Toy::Ball {
            // From the side with more room.
            let left = self.at.0 > area.x + area.w / 2.;
            let x = if left { area.x + 10. * self.pixel } else { area.x + area.w - 10. * self.pixel };
            let push = (120. + 80. * self.chance()) * self.pixel;
            self.ball = ((x, area.y + area.h * 0.3), (if left { push } else { -push }, 0.));
        }
    }

    /// `dt` seconds later. `pointer`: `None` when it is not over the picture.
    /// True: the cat has won, the ball is gone.
    pub fn step(&mut self, dt: f32, area: Rect, pointer: Option<(f32, f32)>) -> bool {
        let p = self.pixel;
        let floor = area.y + area.h;
        let (left, right) = (area.x + 14. * p, (area.x + area.w - 14. * p).max(area.x + 14. * p));
        if !self.placed {
            (self.at, self.placed) = ((right - 24. * p, floor), true);
        }
        self.age += dt;
        self.rest = (self.rest - dt).max(0.);

        if self.held() {
            if let Some(hand) = pointer {
                let now = |a: f32, b: f32, v: f32| v + ((a - b) / dt.max(0.001) - v) * 0.4;
                let (last, v) = self.hand;
                self.hand = (hand, (now(hand.0, last.0, v.0), now(hand.1, last.1, v.1)));
                self.at = (hand.0, hand.1 + HANGS * p);
            }
            return false;
        }

        let won = self.toy == Toy::Ball && self.roll(dt, area);
        let target = match self.toy {
            Toy::None => None,
            Toy::Laser => {
                pointer.filter(|t| (area.x..=area.x + area.w).contains(&t.0) && (area.y..=floor).contains(&t.1))
            }
            Toy::Ball => Some(self.ball.0),
        };

        match self.act {
            Act::Leap | Act::Fall => {
                self.speed.1 += GRAVITY * p * dt;
                self.at.0 += self.speed.0 * dt;
                self.at.1 += self.speed.1 * dt;
                if self.at.1 >= floor && self.speed.1 > 0. {
                    (self.act, self.rest) = (Act::Sit, 0.18);
                    self.speed = (self.speed.0 * 0.3, 0.);
                }
            }
            Act::Crouch(left) if left > dt => self.act = Act::Crouch(left - dt),
            Act::Crouch(_) => self.leap(target),
            Act::Sit | Act::Run => {
                self.at.1 = floor;
                self.chase(dt, target);
            }
            Act::Held => {}
        }
        // Walls. A cat that was thrown bounces a little.
        if self.at.0 < left || self.at.0 > right {
            self.at.0 = self.at.0.clamp(left, right);
            self.speed.0 *= -0.3;
        }
        self.at.1 = self.at.1.min(floor);
        won
    }

    /// On the ground.
    fn chase(&mut self, dt: f32, target: Option<(f32, f32)>) {
        let p = self.pixel;
        let mut wish = 0.;
        if let Some(t) = target {
            let (dx, up) = (t.0 - self.at.0, self.at.1 - t.1);
            if dx.abs() > 6. * p {
                self.right = dx > 0.;
            }
            // It stops later than it starts, or it would tremble.
            let near = if self.act == Act::Run { 14. } else { 26. } * p;
            if dx.abs() > near {
                wish = dx.signum() * RUN * p;
            } else if up > 34. * p && self.rest == 0. {
                (self.act, self.speed) = (Act::Crouch(0.2), (0., 0.));
                return;
            } else if self.toy == Toy::Laser && self.rest == 0. {
                // A small jump right on the dot.
                self.speed = (dx * 2.5, -(2. * GRAVITY * 7.).sqrt() * p);
                (self.act, self.rest) = (Act::Leap, 0.);
                return;
            }
        }
        let change = 1000. * p * dt;
        self.speed.0 += (wish - self.speed.0).clamp(-change, change);
        self.at.0 += self.speed.0 * dt;
        self.gait += self.speed.0.abs() * dt / p;
        self.act = if self.speed.0.abs() > 20. * p { Act::Run } else { Act::Sit };
    }

    fn leap(&mut self, target: Option<(f32, f32)>) {
        let p = self.pixel;
        self.act = Act::Leap;
        let Some(t) = target else {
            self.act = Act::Sit;
            return;
        };
        // The paws are above the feet. It cannot reach everything.
        let height = (self.at.1 - t.1 - 26. * p).clamp(10. * p, 130. * p);
        let up = (2. * GRAVITY * p * height).sqrt();
        self.speed = ((t.0 - self.at.0) / (up / (GRAVITY * p)), -up);
        let most = 260. * p;
        self.speed.0 = self.speed.0.clamp(-most, most);
    }

    /// The ball flies, bounces, and gets hit. True: enough.
    fn roll(&mut self, dt: f32, area: Rect) -> bool {
        let (p, r) = (self.pixel, BALL * self.pixel);
        let ((mut x, mut y), (mut vx, mut vy)) = self.ball;
        vy += 620. * p * dt;
        x += vx * dt;
        y += vy * dt;
        let floor = area.y + area.h - r;
        if y > floor {
            y = floor;
            vy = if vy > 60. * p { vy * -0.62 } else { 0. };
            vx *= (-0.9 * dt).exp();
        }
        let (left, right) = (area.x + r, (area.x + area.w - r).max(area.x + r));
        if x < left || x > right {
            (x, vx) = (x.clamp(left, right), vx * -0.8);
        }
        if y < area.y + r {
            (y, vy) = (area.y + r, vy.abs() * 0.5);
        }
        let body = (self.at.0, self.at.1 - 12. * p);
        if self.rest == 0. && far((x, y), body) < 20. * p {
            // Up and away, most of the time to where there is room.
            let away = if x > area.x + area.w / 2. { -1. } else { 1. };
            let away = if self.chance() < 0.25 { -away } else { away };
            vx = away * (90. + 150. * self.chance()) * p;
            vy = -(180. + 200. * self.chance()) * p;
            (self.rest, self.hits) = (0.35, self.hits + 1);
        }
        self.ball = ((x, y), (vx, vy));
        let done = self.hits >= 10 || self.age > 25.;
        if done {
            self.toy = Toy::None;
        }
        done
    }

    /// Where its eyes go, for the puppet. From -1 to 1.
    pub fn look(&self, pointer: Option<(f32, f32)>) -> Option<(f32, f32)> {
        let t = if self.toy == Toy::Ball { self.ball.0 } else { pointer? };
        let reach = 100. * self.pixel;
        let eyes = (self.at.0, self.at.1 - 24. * self.pixel);
        Some((((t.0 - eyes.0) / reach).clamp(-1., 1.), ((t.1 - eyes.1) / reach).clamp(-1., 1.)))
    }

    pub fn pose(&self, pointer: Option<(f32, f32)>) -> Pose {
        let up = self.speed.1 < 40. * self.pixel;
        let which = match self.act {
            Act::Held | Act::Fall => STEPS,
            Act::Run => (self.gait / 7.) as usize % STEPS,
            Act::Crouch(_) => STEPS + 1,
            // Up with the paws first, down with the legs under it.
            Act::Leap => {
                if up {
                    STEPS + 2
                } else {
                    4
                }
            }
            // Something is right above it.
            Act::Sit if self.toy != Toy::None && self.look(pointer).is_some_and(|l| l.1 < -0.35) => STEPS + 3,
            Act::Sit => return Pose::Sit,
        };
        let art = &ART[which];
        let (columns, middle) = (art.columns, art.columns as f32 / 2.);
        // From the front there is no side.
        let turned = self.right && which != STEPS;
        let cells = if turned {
            art.cells.chunks(columns).flat_map(|row| row.iter().rev().copied()).collect()
        } else {
            art.cells.clone()
        };
        let off = if which < STEPS { middle - RUN_MIDDLE } else { 0. };
        let x = self.at.0 + if turned { -off } else { off } * self.pixel;
        Pose::Art(Thing { at: (x, self.at.1), columns, cells })
    }

    /// The ball or the dot.
    pub fn toys(&self, pointer: Option<(f32, f32)>) -> Option<Thing> {
        let round = |at: (f32, f32), r: isize, paint: &dyn Fn(isize, isize) -> Option<u32>| Thing {
            at: (at.0, at.1 + (r as f32 + 0.5) * self.pixel),
            columns: (r * 2 + 1) as usize,
            cells: (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y))).map(|(x, y)| paint(x, y)).collect(),
        };
        match self.toy {
            Toy::None => None,
            Toy::Laser => Some(round(pointer?, 3, &|x, y| match x * x + y * y {
                0..=1 => Some(0xFFFFFF),
                2..=4 => Some(0xFF5050),
                5..=10 => Some(0xE01010),
                _ => None,
            })),
            Toy::Ball => {
                let turn = self.ball.0.0 / (6. * self.pixel) % TAU;
                Some(round(self.ball.0, 4, &|x, y| match x * x + y * y {
                    // The thread turns with it.
                    0..=7 if (x as f32 * turn.cos() + y as f32 * turn.sin()).abs() < 0.6 => Some(0x56C8F5),
                    0..=7 => Some(0x2284E2),
                    8..=13 => Some(0),
                    _ => None,
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 100., y: 50., w: 800., h: 450. };
    const DT: f32 = 1. / 60.;

    fn inside(play: &Play) {
        let (x, y) = play.at;
        assert!((AREA.x..=AREA.x + AREA.w).contains(&x) && y <= AREA.y + AREA.h + 0.01, "{:?}", play.at);
    }

    #[test]
    fn all_drawings_are_there() {
        assert_eq!(ART.len(), STEPS + 4);
        assert!(ART.iter().all(|a| a.columns > 10 && a.cells.len() % a.columns == 0));
    }

    #[test]
    fn it_runs_to_the_laser_and_jumps_at_it() {
        let mut play = Play::new(3);
        play.step(DT, AREA, None);
        play.take(Toy::Laser, AREA);
        let dot = Some((200., 330.));
        let (mut ran, mut leapt, mut top) = (false, false, 1000f32);
        for _ in 0..240 {
            play.step(DT, AREA, dot);
            inside(&play);
            ran |= play.act == Act::Run;
            leapt |= play.act == Act::Leap;
            top = top.min(play.at.1);
        }
        assert!(ran && leapt && (play.at.0 - 200.).abs() < 80., "{:?}", play.at);
        assert!(top < 450., "it left the ground: {top}");
        // The dot is gone: it stands still again.
        for _ in 0..120 {
            play.step(DT, AREA, None);
        }
        assert_eq!((play.act, play.at.1), (Act::Sit, 500.));
    }

    #[test]
    fn a_hand_takes_it_and_drops_it() {
        let mut play = Play::new(3);
        play.step(DT, AREA, None);
        play.grab((400., 100.));
        play.step(DT, AREA, Some((400., 100.)));
        assert_eq!(play.at, (400., 100. + HANGS * 2.));
        play.drop();
        for _ in 0..180 {
            play.step(DT, AREA, None);
            inside(&play);
        }
        assert_eq!((play.act, play.at.1), (Act::Sit, 500.));
    }

    #[test]
    fn it_gets_the_ball_in_the_end() {
        for seed in 1..30 {
            let mut play = Play::new(seed);
            play.step(DT, AREA, None);
            play.take(Toy::Ball, AREA);
            let mut won = 0;
            for _ in 0..60 * 30 {
                won += u32::from(play.step(DT, AREA, None));
                inside(&play);
                let (x, y) = play.ball.0;
                assert!((100. ..=900.).contains(&x) && (50. ..=500.).contains(&y));
            }
            assert_eq!((won, play.toy), (1, Toy::None), "seed {seed}");
            assert!(play.hits > 2, "seed {seed}: only {} hits", play.hits);
        }
    }
}
