//! The cat runs around on the picture: after the laser, after the ball, or
//! where a hand drops it. It eats fish and lives in boxes. Only the movement, no window. Lengths in the art are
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
    /// A fish in the hand, until a click lets it fall.
    Treat,
    /// It stays in it until another toy comes.
    Box,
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
    /// The fish, for this long.
    Eat(f32),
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

const FISH: [&str; 6] =
    ["...KKKKK..KK.", ".KK44444KK3K.", "K4K4444443K..", "K443333333K..", ".KK33333KK3K.", "...KKKKK..KK."];
const BONES: [&str; 6] =
    [".............", ".............", ".............", ".WW..W.W.W..W", "WKWWWWWWWWWW.", ".WW..W.W.W..W"];
const HEART: [&str; 6] = [".RR.RR.", "RRRRRRR", "RRRRRRR", ".RRRRR.", "..RRR..", "...R..."];
/// The box: width and height, and how much of the cat it hides.
const BOX: (isize, isize) = (38, 17);

fn letters(rows: &[&str], at: (f32, f32)) -> Thing {
    Thing { at, columns: rows[0].len(), cells: rows.iter().flat_map(|row| row.chars().map(colour)).collect() }
}

/// Cardboard, open at the top, with the mark of Lenny.
fn cardboard(at: (f32, f32)) -> Thing {
    let (w, h) = BOX;
    let cell = |x: isize, y: isize| {
        // The flaps hang out at both sides.
        let side = x.min(w - 1 - x);
        if side < 5 {
            let flap = (y - (4 - side) - 1).abs();
            return match flap {
                0 | 1 => Some(0x9C7040),
                2 => Some(0),
                _ => None,
            };
        }
        if y < 2 {
            return None;
        }
        let ring = (x - 26).pow(2) + (y - 10).pow(2);
        Some(match (side, y) {
            (5, _) | (_, 2) => 0,
            _ if y == h - 1 => 0,
            _ if (5..=10).contains(&ring) => 0x3B82F6,
            _ if (12..=14).contains(&x) => 0xE0C48F,
            (_, 3) => 0xD0A26C,
            _ => 0xB98A56,
        })
    };
    Thing {
        at,
        columns: w as usize,
        cells: (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| cell(x, y)).collect(),
    }
}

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
    /// The ball, the fish or the box: place and speed.
    ball: ((f32, f32), (f32, f32)),
    /// The hand still has the fish.
    carried: bool,
    /// Since it is in the box.
    inside: Option<f32>,
    /// How much it was stroked, and is still happy about it.
    strokes: f32,
    hearts: Vec<((f32, f32), f32)>,
    /// Until it may hit the ball or jump again.
    rest: f32,
    hits: u32,
    age: f32,
    /// Seconds of quiet sitting before it entertains itself.
    idle_next: f32,
    /// The current toy was picked by the cat itself.
    pub auto: bool,
    /// A spot on the floor it decided to walk to.
    stroll: Option<f32>,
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
        let mut s = Self {
            pixel: 2.,
            toy: Toy::None,
            at: (0., 0.),
            speed: (0., 0.),
            act: Act::Sit,
            right: false,
            gait: 0.,
            hand: ((0., 0.), (0., 0.)),
            ball: ((0., 0.), (0., 0.)),
            carried: false,
            inside: None,
            strokes: 0.,
            hearts: Vec::new(),
            rest: 0.,
            hits: 0,
            age: 0.,
            idle_next: 0.,
            auto: false,
            stroll: None,
            seed: seed | 1,
            placed: false,
        };
        s.chance();
        s.chance();
        s.reset_idle();
        s
    }

    fn reset_idle(&mut self) {
        self.idle_next = 20. + 15. * self.chance();
    }

    /// Picks a toy or a short walk by itself when nothing is going on.
    fn amuse(&mut self, area: Rect) {
        let p = self.pixel;
        let pick = self.chance();
        if pick < 0.30 {
            self.take(Toy::Ball, area);
            self.auto = true;
        } else if pick < 0.55 {
            self.take(Toy::Box, area);
            self.auto = true;
        } else if pick < 0.78 {
            self.take(Toy::Treat, area);
            self.carried = false;
            self.auto = true;
            let wall = 26. * p;
            let x = (area.x + wall) + self.chance() * (area.w - 2. * wall).max(0.);
            self.ball = ((x, area.y + area.h * 0.32), (0., 0.));
        } else {
            let wall = 24. * p;
            let x = (area.x + wall) + self.chance() * (area.w - 2. * wall).max(0.);
            self.stroll = Some(x);
            self.reset_idle();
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
        (self.act, self.hand, self.inside, self.auto, self.stroll) = (Act::Held, (hand, (0., 0.)), None, false, None);
        self.reset_idle();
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
        (self.toy, self.hits, self.age, self.rest, self.inside, self.auto, self.stroll) =
            (toy, 0, 0., 0., None, false, None);
        self.reset_idle();
        self.carried = toy == Toy::Treat;
        if matches!(self.act, Act::Eat(_)) {
            self.act = Act::Sit;
        }
        if toy == Toy::Ball {
            // From the side with more room.
            let left = self.at.0 > area.x + area.w / 2.;
            let x = if left { area.x + 10. * self.pixel } else { area.x + area.w - 10. * self.pixel };
            let push = (120. + 80. * self.chance()) * self.pixel;
            self.ball = ((x, area.y + area.h * 0.3), (if left { push } else { -push }, 0.));
        }
        if toy == Toy::Box {
            // Next to it, where there is room.
            let p = self.pixel;
            let away = if self.at.0 > area.x + area.w / 2. { -70. * p } else { 70. * p };
            let wall = (BOX.0 as f32 / 2. + 2.) * p;
            let x = (self.at.0 + away).clamp(area.x + wall, (area.x + area.w - wall).max(area.x + wall));
            self.ball = ((x, area.y + area.h * 0.35), (0., 0.));
        }
    }

    /// The pointer is busy: a click is not for the camera.
    pub fn busy(&self) -> bool {
        self.toy == Toy::Laser || self.carried
    }

    /// The hand opens. True: it had a fish.
    pub fn let_go(&mut self, hand: (f32, f32)) -> bool {
        if self.carried {
            (self.ball, self.age) = ((hand, (0., 0.)), 0.);
        }
        std::mem::take(&mut self.carried)
    }

    /// The pointer went over its fur.
    pub fn stroke(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (dx, up) = (to.0 - self.at.0, self.at.1 - to.1);
        let on = dx.abs() < 15. * self.pixel && (0. ..38. * self.pixel).contains(&up);
        if on && matches!(self.act, Act::Sit) && matches!(self.toy, Toy::None | Toy::Box) {
            self.strokes = (self.strokes + far(from, to) / self.pixel).min(260.);
            self.idle_next = self.idle_next.max(10.);
        }
    }

    pub fn purrs(&self) -> bool {
        self.strokes > 110.
    }

    fn love(&mut self, many: usize) {
        for i in 0..many {
            let x = self.at.0 + (self.chance() - 0.5) * 26. * self.pixel;
            self.hearts.push(((x, self.at.1 - 30. * self.pixel), i as f32 * -0.18));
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
        self.strokes = (self.strokes - 70. * dt).max(0.);
        // One heart after the other while it purrs.
        if self.purrs() && (self.age / 0.45).floor() != ((self.age - dt) / 0.45).floor() {
            self.love(1);
        }
        for heart in &mut self.hearts {
            heart.1 += dt;
            if heart.1 > 0. {
                heart.0.1 -= 26. * p * dt;
            }
        }
        self.hearts.retain(|h| h.1 < 1.4);

        if self.held() {
            if let Some(hand) = pointer {
                let now = |a: f32, b: f32, v: f32| v + ((a - b) / dt.max(0.001) - v) * 0.4;
                let (last, v) = self.hand;
                self.hand = (hand, (now(hand.0, last.0, v.0), now(hand.1, last.1, v.1)));
                self.at = (hand.0, hand.1 + HANGS * p);
            }
            return false;
        }

        // An auto-spawned box leaves after a while so the cat does not sit in it forever.
        if self.auto && self.toy == Toy::Box && self.inside.is_some_and(|t| t > 14.) {
            (self.inside, self.toy, self.auto) = (None, Toy::None, false);
            self.act = Act::Leap;
            let hop_x = if self.at.0 > area.x + area.w / 2. { -60. } else { 60. } * p;
            self.speed = (hop_x, -(2. * GRAVITY * 14.).sqrt() * p);
            self.reset_idle();
        }
        // When idle on its own, entertain itself with a random toy or short stroll.
        if self.toy == Toy::None && matches!(self.act, Act::Sit) && !self.purrs() {
            if let Some(goal) = self.stroll {
                if (goal - self.at.0).abs() <= 26. * p {
                    self.stroll = None;
                    self.reset_idle();
                }
            } else {
                self.idle_next -= dt;
                if self.idle_next <= 0. && area.w >= 80. * p {
                    self.amuse(area);
                }
            }
        }

        let mut won = self.toy == Toy::Ball && self.roll(dt, area);
        if self.toy == Toy::Box || self.toy == Toy::Treat && !self.carried {
            // Down, and no bounce.
            let ((_, y), (_, v)) = &mut self.ball;
            *v += 700. * p * dt;
            *y = (*y + *v * dt).min(floor);
        }
        let target = match self.toy {
            Toy::None => self.stroll.map(|x| (x, floor)),
            Toy::Laser => {
                pointer.filter(|t| (area.x..=area.x + area.w).contains(&t.0) && (area.y..=floor).contains(&t.1))
            }
            Toy::Ball => Some(self.ball.0),
            Toy::Treat if self.carried => pointer,
            Toy::Treat | Toy::Box => Some(self.ball.0),
        };

        match self.act {
            Act::Leap | Act::Fall => {
                self.speed.1 += GRAVITY * p * dt;
                self.at.0 += self.speed.0 * dt;
                self.at.1 += self.speed.1 * dt;
                if self.at.1 >= floor && self.speed.1 > 0. {
                    (self.act, self.rest) = (Act::Sit, 0.18);
                    self.speed = (self.speed.0 * 0.3, 0.);
                    if self.toy == Toy::Box && (self.at.0 - self.ball.0.0).abs() < 12. * p {
                        (self.at.0, self.speed, self.inside) = (self.ball.0.0, (0., 0.), Some(0.));
                    }
                }
            }
            Act::Crouch(left) if left > dt => self.act = Act::Crouch(left - dt),
            Act::Crouch(_) => self.leap(target),
            Act::Eat(left) if left > dt => self.act = Act::Eat(left - dt),
            Act::Eat(_) => {
                (self.act, self.toy, self.auto) = (Act::Sit, Toy::None, false);
                self.reset_idle();
                self.love(4);
                won = true;
            }
            Act::Sit | Act::Run if self.inside.is_some() => {
                self.at.1 = floor;
                self.inside = self.inside.map(|t| t + dt);
            }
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
            } else if self.carried {
                // It waits below the fish.
            } else if matches!(self.toy, Toy::Treat | Toy::Box) {
                if up < 1. && self.rest == 0. {
                    if self.toy == Toy::Treat {
                        (self.act, self.speed) = (Act::Eat(2.4), (0., 0.));
                    } else {
                        // Over the edge and in.
                        let rise = (2. * GRAVITY * 24.).sqrt() * p;
                        self.speed = (dx * GRAVITY * p / (2. * rise), -rise);
                        self.act = Act::Leap;
                    }
                    return;
                }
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
            (self.toy, self.auto) = (Toy::None, false);
            self.reset_idle();
        }
        done
    }

    /// Where its eyes go, for the puppet. From -1 to 1.
    pub fn look(&self, pointer: Option<(f32, f32)>) -> Option<(f32, f32)> {
        let t = match self.toy {
            Toy::Ball => self.ball.0,
            Toy::Treat if !self.carried => self.ball.0,
            Toy::Box if self.inside.is_none() => self.ball.0,
            _ => pointer?,
        };
        let reach = 100. * self.pixel;
        let eyes = (self.at.0, self.at.1 - 24. * self.pixel);
        Some((((t.0 - eyes.0) / reach).clamp(-1., 1.), ((t.1 - eyes.1) / reach).clamp(-1., 1.)))
    }

    pub fn pose(&self, pointer: Option<(f32, f32)>) -> Pose {
        let up = self.speed.1 < 40. * self.pixel;
        let which = match self.act {
            Act::Held | Act::Fall => STEPS,
            Act::Run => (self.gait / 7.) as usize % STEPS,
            Act::Crouch(_) | Act::Eat(_) => STEPS + 1,
            // Up with the paws first, down with the legs under it.
            Act::Leap => {
                if up {
                    STEPS + 2
                } else {
                    4
                }
            }
            // Something is right above it.
            Act::Sit
                if self.inside.is_none()
                    && self.toy != Toy::None
                    && self.look(pointer).is_some_and(|l| l.1 < -0.35) =>
            {
                STEPS + 3
            }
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

    /// Rows of the cat that are down in the box. It ducks, peeks out, and comes up again.
    pub fn sunk(&self) -> Option<usize> {
        let t = self.inside? % 8.;
        let glide = |from: f32, a: f32, b: f32| {
            let u = ((t - from) / 0.22).clamp(0., 1.);
            a + (b - a) * u * u * (3. - 2. * u)
        };
        let rows = if t < 4.6 {
            glide(4., 0., 25.)
        } else if t < 6.6 {
            glide(5.6, 25., 7.)
        } else {
            glide(7., 7., 0.)
        };
        // Somebody strokes it: it stays up.
        Some(if self.purrs() { 0 } else { rows as usize })
    }

    /// The toy and the hearts, over the cat.
    pub fn toys(&self, pointer: Option<(f32, f32)>) -> Vec<Thing> {
        let p = self.pixel;
        let round = |at: (f32, f32), r: isize, paint: &dyn Fn(isize, isize) -> Option<u32>| Thing {
            at: (at.0, at.1 + (r as f32 + 0.5) * p),
            columns: (r * 2 + 1) as usize,
            cells: (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y))).map(|(x, y)| paint(x, y)).collect(),
        };
        let toy = match self.toy {
            Toy::None => None,
            Toy::Laser => pointer.map(|at| {
                round(at, 3, &|x, y| match x * x + y * y {
                    0..=1 => Some(0xFFFFFF),
                    2..=4 => Some(0xFF5050),
                    5..=10 => Some(0xE01010),
                    _ => None,
                })
            }),
            Toy::Ball => {
                let turn = self.ball.0.0 / (6. * p) % TAU;
                Some(round(self.ball.0, 4, &|x, y| match x * x + y * y {
                    // The thread turns with it.
                    0..=7 if (x as f32 * turn.cos() + y as f32 * turn.sin()).abs() < 0.6 => Some(0x56C8F5),
                    0..=7 => Some(0x2284E2),
                    8..=13 => Some(0),
                    _ => None,
                }))
            }
            Toy::Treat if self.carried => pointer.map(|(x, y)| letters(&FISH, (x, y + 3. * p))),
            Toy::Treat => {
                let eaten = matches!(self.act, Act::Eat(left) if left < 1.1);
                let x = match self.act {
                    // Right at its mouth.
                    Act::Eat(_) => self.at.0 + if self.right { 24. } else { -24. } * p,
                    _ => self.ball.0.0,
                };
                Some(letters(if eaten { &BONES } else { &FISH }, (x, self.ball.0.1)))
            }
            Toy::Box => Some(cardboard(self.ball.0)),
        };
        let hearts = self.hearts.iter().filter(|h| h.1 > 0.);
        // They sway on the way up.
        let hearts = hearts.map(|(at, age)| letters(&HEART, (at.0 + (age * 5.).sin() * 2. * p, at.1)));
        toy.into_iter().chain(hearts).collect()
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
    fn it_eats_the_fish() {
        for x in [120., 500., 880.] {
            let mut play = Play::new(3);
            play.step(DT, AREA, None);
            play.take(Toy::Treat, AREA);
            let hand = Some((x, 200.));
            (0..60).for_each(|_| _ = play.step(DT, AREA, hand));
            assert!(play.busy() && play.let_go((x, 200.)) && !play.let_go((x, 200.)));
            let won = (0..600).filter(|_| play.step(DT, AREA, hand)).count();
            assert_eq!((won, play.toy, play.act), (1, Toy::None, Act::Sit), "at {x}");
        }
    }

    #[test]
    fn it_moves_into_the_box_and_a_hand_gets_it_out() {
        let mut play = Play::new(3);
        play.step(DT, AREA, None);
        play.take(Toy::Box, AREA);
        (0..300).for_each(|_| _ = play.step(DT, AREA, None));
        assert!(play.inside.is_some() && play.at.0 == play.ball.0.0);
        let mut deepest = 0;
        for _ in 0..600 {
            play.step(DT, AREA, None);
            deepest = deepest.max(play.sunk().unwrap());
        }
        assert_eq!(deepest, 25);
        play.grab((400., 100.));
        assert_eq!(play.sunk(), None);
        play.drop();
        (0..400).for_each(|_| _ = play.step(DT, AREA, None));
        assert!(play.inside.is_some(), "back into the box");
        play.take(Toy::None, Rect::default());
        assert_eq!(play.sunk(), None, "no box, so it stands on the floor");
    }

    #[test]
    fn strokes_make_it_purr_for_a_while() {
        let mut play = Play::new(3);
        play.step(DT, AREA, None);
        let (x, y) = (play.at.0, play.at.1 - 40.);
        for i in 0..60 {
            let side = |i: i32| (x + if i % 20 < 10 { 1. } else { -1. } * (i % 10) as f32, y);
            play.stroke((side(i).0 - 12., y), side(i));
            play.step(DT, AREA, None);
        }
        assert!(play.purrs() && !play.hearts.is_empty());
        // Far away is not on the fur.
        play.stroke((0., 0.), (9000., 0.));
        (0..600).for_each(|_| _ = play.step(DT, AREA, None));
        assert!(!play.purrs() && play.hearts.is_empty());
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

    #[test]
    fn it_plays_by_itself_when_idle() {
        let mut saw_toy = false;
        let mut saw_stroll = false;
        for seed in 1..40 {
            let mut play = Play::new(seed);
            play.step(DT, AREA, None);
            let start_x = play.at.0;
            for _ in 0..60 * 40 {
                play.step(DT, AREA, None);
                inside(&play);
                if play.toy != Toy::None {
                    saw_toy = true;
                    break;
                }
                if (play.at.0 - start_x).abs() > 20. {
                    saw_stroll = true;
                }
            }
        }
        assert!(saw_toy && saw_stroll, "expected both idle toys and strolls");
    }
}
