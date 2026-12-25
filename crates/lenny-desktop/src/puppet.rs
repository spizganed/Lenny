//! The cat of Lenny, a puppet of whole pixels: `Cat.kt` of the phone app in
//! Rust. Tail, paw, head and eyes move on curves. Only the pixels, no window.

use std::f32::consts::PI;

/// The cat without its tail. The first [`HEAD`] rows are the head.
const ART: [&str; 35] = [
    "..KKK...............KKK...",
    "..KGMK.............KMGK...",
    "..KGMBKK.........KKBMGK...",
    "..KGGGBBK.......KBBGGGK...",
    "..KGGGBBBKKKKKKKBBBGGGK...",
    "..KGGMBBBBBBBBBBBBBMGGK...",
    "..KGGBBBBBBBBBBBBBBBGGK...",
    "..KMBBBBBBBBBBBBBBBBBMK...",
    "..KBBBBBBBBBBBBBBBBBBBK...",
    "..KBB222KBBBBBBBK222BBK...",
    "..KBB22WK1BBBBB1KW22BBK...",
    "..KBB443K2BBBBB2K344BBK...",
    "K.KBB344B3BBBBB3B443BBK.K.",
    "KKKBBBMMBBBGMGBBBMMBBBKKK.",
    "BBBMMMBBBBBBGBBBBBBMMMBBB.",
    "..KBBBBBBDBBDBBDBBBBBBK...",
    "...MBBBBBBDDBDDBBBBBBM....",
    "..BKDBBBBBBBBBBBBBBBDKB...",
    ".B..KKDDBBBBBBBBBDDKK..B..",
    "......KDDDDDDDDDDDDK......",
    "......KDDDDDDDDDDDBK......",
    "......KDBBBBBBBBBBBBK.....",
    "......KBBBBBBBBBBBBBBK....",
    "......KBMBBBBBMBBBBBBDK...",
    "......KBBMMMMMBBBBBBBBBK..",
    "......KBBBMMMBBBBBBBBBBBK.",
    "......KBBBBMMBBBBBDBBDBBBK",
    "......KDBBDBBBBBBBDDDBBBBK",
    "......DKBBDDDDBBBBDDBBBBBK",
    ".......KBBDDDDBBBDDDBBBBBK",
    ".......KBBDDDDBBBDDDBBBBBK",
    ".......KBBDDDDBBBDDDDBBBBK",
    "......KBMBDDDDBBBBDBBBBBBK",
    "......KBBDDDDDBBDBDBBBBBK.",
    "......KKKKKKKKKKKKKKKKKK..",
];
const HEAD: isize = 19;
/// From row [`HEAD`] on, with one leg less: that paw is up.
const UP: [&str; 16] = [
    "......KDDDDDDDDDDDDK......",
    "......KDDDDDDDDDDDBK......",
    "......KDDBBBBBBBBBBBK.....",
    "......KBBBBBBBBBBBBBBK....",
    "......KBBMBBBBBMBBBBBBDK..",
    "......KBBMMMMMBBBBBBBBBK..",
    "......KDBBBMMMBBBBBBBBBBBK",
    "......KDDBBMMBBBBBDBBDBBBK",
    "......KDDDDBBBBBBBDDDBBBBK",
    ".......KDDDDDDBBBBDDBBBBBK",
    ".......KDDDDDDBBBDDDBBBBBK",
    ".......KDDDDDDBBBDDDBBBBBK",
    "........KDDDDDBBBDDDDBBBBK",
    ".......KBDDDDBBBBBDBBBBBBK",
    ".......KDDDDKMBBDBDBBBBBK.",
    ".......KKKKKKKKKKKKKKKKK..",
];
/// From row 18 on: both paws hold a phone.
const FILM: [&str; 17] = [
    ".........KKKKKK...........",
    "......KDKGGGGGGKDDDK......",
    "......KBKMMKMMMKDDBK......",
    ".....KBBKMK3KMMKBBBBK.....",
    ".....KBBKMMKMMMKBBBBBK....",
    "....KBBKKMMMMMKKKBDBBBK...",
    "....KBKBMKMMMKMBBKBBBBBK..",
    "....KBBBBKMMMKBBBBBBBBBBK.",
    "....KBBBDKMMMKDBBBBKBDBBBK",
    ".....KKKKMMMMMKKKKKDDBBBBK",
    ".......KKMMMMMMKDDDDBBBBBK",
    ".......KDKKKKKKDDDDDBBBBBK",
    ".......KBDDDDDDDDDDDBBBBBK",
    ".......KBBDDDDDDDDDDDBBBBK",
    "......KBMBDDDDDDDDBBBBBBBK",
    "......KBBDDDDDDDDDBDBBBBK.",
    "......KKKKKKKKKKKKKKKKKK..",
];
/// Asleep, a ball on the floor.
const SLEEP: [&str; 28] = [
    "...................KK......................",
    "..................KBK......................",
    ".................KBDGK.....................",
    "................KBDGGK.....................",
    "...............KBBDGGK.....................",
    "KKKK.......KKKKBBDGGGK.....................",
    "KBBBKKK.KKKBBBBBBDBGGK....KKKKKKK..........",
    "KGGDBBBKBBBBBBBBBBBDGK.KKKBBBBBBBKKK.......",
    "KGGGDBBBBBBBBBBBBBBBBKKBBBBBBBBBBBBBK......",
    ".KGGGDBBBBBBBBBBBBBBBBKBBBBBBBBBBBBBBK.....",
    ".KGGGDBBBBBBBBBBBBBBBBKBBBBBBBBBBBBBBBK....",
    ".KMGDBBBBBBBBBBBBBBBBBBKBBBBBBBBBBBBBBBK...",
    "..KGBBBBBBBBBBBBBBBBBBBKBBBBBBBDDDBBBBBBK..",
    "...KBBBBBBBBBBBBBBBKBBBKMMBBBBDBBBBBBBBBK..",
    "...KBBBBBBBBBBBBKKKBBBMMBBBBBDBBBBBBBBBBBK.",
    "...KBBBBBBBDBBBBBBBBBMDKBBBBDBBBBBBBBBBBBK.",
    "...KBBBKKKKBBBBBBBBBBMMMMBBBDBBBBBBBBBBBBBK",
    "...KBBBBBBBBBGGBBBBBBDKBBMBDDBBBBBBBBBBBBBK",
    ".MMMMMMBBBBBBBDBBDBBDKDBBBBDDBBBBBBBBBBKBBK",
    "....KBMMBBBDBBDDDBBDKDDBBBDDDBBBBBBBBBDKBBK",
    "....MMKDBBBBDDBBBKKKBBBBBBDDDKBBBBBBBDKBBDK",
    "...M..KKKKKBBBKKKBBBBBBBBDKKKKKDBBBBKKBBBK.",
    "..M..KDBBBBKKKBBBBBBBKKKDDKBBBBBBBKKBBBBDK.",
    ".....KBBBBBBKBBBBBBBKBBBKKKKKKKKKKBBBBBDK..",
    "......KBDBDBKBDBDBKKKBBBBBBBBBBBBBBBBDDK...",
    ".......KKKKK.KKKKK..KDBBBBBBBBBBBBDDDKK....",
    ".....................KKKDDDDDDDDDDKKK......",
    "........................KKKKKKKKKK.........",
];
/// The left ear hangs. It takes the place of the first rows, one column further left.
const EAR: [&str; 9] = ["", "", "", "...KKKKK", "..KBBBBBKK", ".KBBBBBBBB", "KBBDDDBBBB", "KKKGGDBBBB", "..KBGBBBBB"];
/// A digit is the step in which that part lights up.
const WIFI: [&str; 7] =
    ["..3333333..", ".3.......3.", "3..22222..3", "..2.....2..", "....111....", "...1...1...", ".....0....."];
const PLUG: [&str; 7] = [
    "..KKKKKK......",
    "..KGGGGKKKKKK.",
    "KKKGGGGKWLLWK.",
    "GGGGGGGKWWWWK.",
    "KKKGGGGKWLLWK.",
    "..KGGGGKKKKKK.",
    "..KKKKKK......",
];
const ZED: [&str; 4] = ["LLLL", "..L.", ".L..", "LLLL"];
const HAT: [&str; 5] = ["....RRR....", "..RRRRRRWW.", ".RRRRRRRWW.", ".RRRRRRR...", "WWWWWWWWW.."];

/// Room around the cat for the paw, the tail and the ears.
pub const LEFT: usize = 12;
pub const TOP: usize = 7;
pub const W: usize = 60;
pub const H: usize = TOP + ART.len();

const WAVE: f32 = 2.8;
const PLAY: f32 = 6.;
const BLINK: f32 = 0.24;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mood {
    #[default]
    Home,
    Film,
    LostWifi,
    LostCable,
    Sleep,
}

/// 0xRRGGBB, or `None` where nothing is.
pub type Cells = [Option<u32>; W * H];

pub fn colour(c: char) -> Option<u32> {
    Some(match c {
        'K' => 0x000000,
        'D' => 0x141518,
        'B' => 0x272729,
        'M' => 0x363639,
        'G' => 0x4C4C4F,
        'W' => 0xFFFFFF,
        '1' => 0x185CAA,
        '2' => 0x2284E2,
        '3' => 0x3A98E8,
        '4' => 0x56C8F5,
        'P' => 0x96606C,
        'L' => 0x8E95A2,
        'O' => 0xF59E0B,
        'R' => 0xD23A3A,
        _ => return None,
    })
}

fn ease(t: f32, from: f32, to: f32) -> f32 {
    let u = ((t - from) / (to - from)).clamp(0., 1.);
    u * u * (3. - 2. * u)
}

fn round(v: f32) -> isize {
    v.round() as isize
}

pub struct Puppet {
    pub mood: Mood,
    /// In December.
    pub hat: bool,
    /// Somebody strokes it.
    pub purrs: bool,
    cells: Box<Cells>,
    shown: Box<Cells>,
    seed: u32,
    t: f32,
    look: (f32, f32),
    idle: (f32, f32),
    next_look: f32,
    next_blink: f32,
    waved: f32,
    hopped: f32,
    played: f32,
    tapped: f32,
    taps: u32,
}

impl Puppet {
    pub fn new(seed: u32, hat: bool) -> Self {
        Self {
            mood: Mood::Home,
            hat,
            purrs: false,
            cells: Box::new([None; W * H]),
            shown: Box::new([None; W * H]),
            seed: seed | 1,
            t: 0.,
            look: (0., 0.),
            idle: (0., 0.),
            next_look: 3.,
            next_blink: 2.5,
            waved: 0.,
            hopped: -10.,
            played: -10.,
            tapped: -10.,
            taps: 0,
        }
    }

    /// The picture after the last [`Puppet::step`].
    pub fn picture(&self) -> &Cells {
        &self.shown
    }

    pub fn hop(&mut self) {
        self.hopped = self.t;
    }

    /// Ten quick taps bring the ball.
    pub fn tap(&mut self) {
        self.taps = if self.t - self.tapped < 0.8 { self.taps + 1 } else { 1 };
        self.tapped = self.t;
        if self.mood != Mood::Home {
            self.hop();
        } else if self.taps >= 10 {
            (self.taps, self.waved, self.played) = (0, -10., self.t);
        } else if self.t - self.waved > WAVE && self.t - self.played > PLAY {
            self.waved = self.t;
        }
    }

    /// 0 to 1. Good enough to look around.
    fn chance(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }

    /// `dt` seconds later. `look`: where the pointer is, from -1 to 1 each way.
    /// `None`: it looks around by itself. True: the picture is another one.
    pub fn step(&mut self, dt: f32, look: Option<(f32, f32)>) -> bool {
        self.t += dt;
        if self.t > self.next_look {
            self.next_look = self.t + 1.5 + self.chance() * 3.;
            let away = self.chance() < 0.6;
            self.idle = if away { (self.chance() * 2. - 1., self.chance() - 0.4) } else { (0., 0.) };
        }
        if self.t > self.next_blink + BLINK {
            self.next_blink = self.t + 1.5 + self.chance() * 4.;
        }
        let to = if self.t - self.played < PLAY { (-1., 1.) } else { look.unwrap_or(self.idle) };
        let follow = 1. - (-dt * 12.).exp();
        self.look.0 += (to.0 - self.look.0) * follow;
        self.look.1 += (to.1 - self.look.1) * follow;
        self.cells.fill(None);
        self.draw();
        if self.cells == self.shown {
            return false;
        }
        std::mem::swap(&mut self.cells, &mut self.shown);
        true
    }

    fn draw(&mut self) {
        if self.mood == Mood::Sleep {
            return self.sleep();
        }
        let t = self.t;
        let lost = matches!(self.mood, Mood::LostWifi | Mood::LostCable);
        let film = self.mood == Mood::Film;
        let play = t - self.played;
        let playing = play < PLAY;
        let w = if self.mood == Mood::Home { t - self.waved } else { 10. };
        let h = t - self.hopped;
        let lift = if playing {
            0.75 * ease(play, 0.2, 0.5) * (1. - ease(play, PLAY - 0.6, PLAY - 0.2))
        } else {
            ease(w, 0.1, 0.5) * (1. - ease(w, 2.3, 2.7))
        };
        let happy = self.purrs || (0.22..2.5).contains(&w) || (0.05..1.1).contains(&h);
        let up = if (0. ..0.5).contains(&h) { round(5. * (PI * h / 0.5).sin()) } else { 0 };
        let breath = 0.5 - 0.5 * (PI * t).cos();
        let nod = round(breath + self.look.1 * 0.8).clamp(-1, 1);
        let turn = round(self.look.0);

        // The tip of the tail is late.
        let calm = if lost { 0.3 } else { 1. };
        let sway = |t: f32| (PI / 2. * t).sin() * (0.75 + 0.25 * (0.7 * t).sin()) * calm;
        let (body, tip) = (sway(t), sway(t - 0.22));
        self.limb(
            (25., 30.),
            (38. + 2. * body.min(0.), 30. + body.abs()),
            (38. + tip * if tip > 0. { 5. } else { 7. }, 20. + 3. * tip.max(0.)),
            (1.5, 1.5, 1.5),
            'M',
            0.42,
            up,
        );
        if !film {
            for y in HEAD..ART.len() as isize {
                let row = if lift > 0.02 { UP[(y - HEAD) as usize] } else { ART[y as usize] };
                row.chars().enumerate().for_each(|(x, c)| self.put(x as isize, y - up, c));
            }
        }
        let dy = nod - up;
        for (y, row) in ART.iter().enumerate().take(HEAD as usize) {
            for (x, c) in row.chars().enumerate() {
                if !lost || y >= EAR.len() || x > 8 {
                    self.put(x as isize + turn, y as isize + dy, c);
                }
            }
        }
        if film {
            self.stamp(&FILM, 0, 18 - up);
        }
        self.eyes(turn, dy, happy);
        if happy {
            (11..=13).for_each(|x| self.put(x + turn, 16 + dy, 'P'));
        }
        if lost {
            self.stamp(&EAR, turn - 1, dy);
            for y in 15..=16 {
                for x in 9..=15 {
                    let sad = y == 15 && (11..=13).contains(&x) || y == 16 && (x == 10 || x == 14);
                    self.put(x + turn, y + dy, if sad { 'D' } else { 'B' });
                }
            }
        } else if self.hat {
            self.wear(7 + turn, dy - 1);
        }
        match self.mood {
            Mood::LostWifi => {
                let now = (t / 0.35) as u32 % 5;
                for (y, row) in WIFI.iter().enumerate() {
                    for (x, c) in row.chars().enumerate() {
                        if let Some(step) = c.to_digit(10) {
                            self.put(30 + x as isize, y as isize - 6, if step <= now { 'O' } else { 'M' });
                        }
                    }
                }
            }
            Mood::LostCable => {
                let pull = isize::from(t % 2. < 0.25);
                self.stamp(&PLUG, pull - 13, 28);
                if pull == 1 {
                    [(3, 28), (4, 31), (3, 34)].into_iter().for_each(|(x, y)| self.put(x, y, 'O'));
                }
            }
            _ => {}
        }
        if lift > 0.02 {
            let on = ease(w, 0.4, 0.6) * (1. - ease(w, 2.1, 2.3));
            // It hits the ball each time that comes near.
            let swing = if playing {
                -45. + 25. * (2. * PI * play).cos()
            } else {
                22. + 24. * on * (2. * PI * (w - 0.55) / 0.52).sin()
            };
            let a = (-82. + (82. + swing) * lift).to_radians();
            let (sx, sy) = (9., 23.);
            let (x, y) = (sx - (8.5 + 3.5 * lift) * a.cos(), sy - (8.5 + 3.5 * lift) * a.sin());
            let elbow = ((sx + x) / 2. - 1.2 * lift, (sy + y) / 2. + 2. * lift);
            self.limb((sx, sy), elbow, (x, y), (2.6, 1.9, 2.3), 'B', 0., up);
            // Toes and the pad.
            let (x, y) = (round(x), round(y) - up);
            [(-1, -1), (1, -1), (-1, 1), (0, 1)].into_iter().for_each(|(i, j)| self.put(x + i, y + j, 'G'));
        }
        if playing {
            self.ball(play);
        }
    }

    /// In from the left, some hits, and off again.
    fn ball(&mut self, play: f32) {
        let away = 14. * (1. - ease(play, 0., 0.6)) + 14. * ease(play, PLAY - 0.6, PLAY);
        let x = -4. - 5. * (PI * play).sin().abs() - away;
        let y = 31. - 5. * (2. * PI * play).sin().abs();
        for (reach, edge) in [(13, true), (7, false)] {
            for i in -4_isize..=4 {
                for j in -4_isize..=4 {
                    if i * i + j * j <= reach {
                        // The thread turns with it.
                        let thread = (i as f32 * (x / 3.).cos() + j as f32 * (x / 3.).sin()).abs() < 0.6;
                        let c = if edge {
                            'K'
                        } else if thread {
                            '4'
                        } else {
                            '2'
                        };
                        self.put(round(x) + i, round(y) + j, c);
                    }
                }
            }
        }
    }

    fn sleep(&mut self) {
        // The upper half sinks and rises.
        let low = isize::from((PI * self.t / 2.).sin() > 0.);
        let top = (ART.len() - SLEEP.len()) as isize;
        self.stamp(&SLEEP[13..], -2, top + 13);
        self.stamp(&SLEEP[..13], -2, top + low);
        for start in [0., 0.5] {
            let s = (self.t / 4. + start) % 1.;
            if s < 0.85 {
                self.stamp(&ZED, 20 + round(3. * (6. * s).sin()) + round(6. * s), 6 - round(12. * s));
            }
        }
    }

    fn eyes(&mut self, dx: isize, dy: isize, happy: bool) {
        let shut = (1. - ((self.t - self.next_blink) / (BLINK / 2.) - 1.).abs()).clamp(0., 1.);
        let (lx, ly) = self.look;
        for right in [false, true] {
            let (x0, y0) = (if right { 15 } else { 5 } + dx, 9 + dy);
            for y in 0..5 {
                (0..5).for_each(|x| self.put(x0 + x, y0 + y, 'B'));
            }
            if happy {
                [(1, 1), (2, 1), (3, 1), (0, 2), (4, 2)].into_iter().for_each(|(x, y)| self.put(x0 + x, y0 + y, '3'));
                continue;
            }
            // Straight on, both pupils are near the nose.
            let pupil = match (right, lx > 0.) {
                (true, true) => round(1. + lx * 2.),
                (true, false) | (false, true) => round(if right { 1. } else { 3. } + lx),
                (false, false) => round(3. + lx * 2.),
            };
            let (low, lid) = (isize::from(ly > 0.4), round(shut * 4.));
            for y in 0..4 {
                for x in 0..5 {
                    if y == 0 && x == (if right { 0 } else { 4 }) || y < lid {
                        continue;
                    }
                    let inner = if right { x < pupil } else { x > pupil };
                    let c = if x == pupil && (0..=2).contains(&(y - low)) {
                        'K'
                    } else if x == (if right { pupil + 1 } else { pupil - 1 }) && y == 1 + low {
                        'W'
                    } else {
                        let rows = if inner { ['1', '1', '2', '3'] } else { ['2', '2', '4', '4'] };
                        rows[y as usize]
                    };
                    self.put(x0 + x, y0 + y, c);
                }
            }
            if lid > 0 {
                (0..5).for_each(|x| self.put(x0 + x, y0 + lid - 1, 'K'));
            }
        }
    }

    fn wear(&mut self, x0: isize, y0: isize) {
        for edge in [true, false] {
            for (y, row) in HAT.iter().enumerate() {
                for (x, c) in row.chars().enumerate().filter(|(_, c)| *c != '.') {
                    let (x, y) = (x0 + x as isize, y0 + y as isize);
                    if edge {
                        [(x - 1, y), (x + 1, y), (x, y - 1)].into_iter().for_each(|(x, y)| self.put(x, y, 'K'));
                    } else {
                        self.put(x, y, c);
                    }
                }
            }
        }
    }

    fn put(&mut self, x: isize, y: isize, c: char) {
        let (x, y) = (x + LEFT as isize, y + TOP as isize);
        if (0..W as isize).contains(&x)
            && (0..H as isize).contains(&y)
            && let Some(rgb) = colour(c)
        {
            self.cells[y as usize * W + x as usize] = Some(rgb);
        }
    }

    /// Fur below the head. Its black edge does not count.
    fn on_body(&self, x: isize, y: isize, up: isize) -> bool {
        let (col, row) = (x + LEFT as isize, y + TOP as isize);
        y + up >= HEAD
            && (0..W as isize).contains(&col)
            && (0..H as isize).contains(&row)
            && self.cells[row as usize * W + col as usize].is_some_and(|c| c != 0)
    }

    fn stamp(&mut self, art: &[&str], x0: isize, y0: isize) {
        for (y, row) in art.iter().enumerate() {
            row.chars().enumerate().for_each(|(x, c)| self.put(x0 + x as isize, y0 + y as isize, c));
        }
    }

    /// A round line on a curve, black around it. The first part, up to `shade`, is in the shadow of the body.
    #[allow(clippy::too_many_arguments)]
    fn limb(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        c: (f32, f32),
        (from, r, tip_r): (f32, f32, f32),
        tip: char,
        shade: f32,
        up: isize,
    ) {
        const STEPS: usize = 32;
        // An arm grows out of the body, with no line between the two. The tail comes from behind.
        let grown = from > r;
        for edge in [true, false] {
            for i in 0..=STEPS {
                let s = i as f32 / STEPS as f32;
                let at = |a: f32, b: f32, c: f32| (1. - s) * (1. - s) * a + 2. * s * (1. - s) * b + s * s * c;
                let (cx, cy) = (at(a.0, b.0, c.0), at(a.1, b.1, c.1));
                let r = if s > 0.78 { tip_r } else { from + (r - from) * (s * 2.).min(1.) };
                let fur = if s < shade {
                    'D'
                } else if s > 0.8 {
                    tip
                } else {
                    'B'
                };
                for y in (cy - 4.) as isize..=(cy + 4.) as isize {
                    for x in (cx - 4.) as isize..=(cx + 4.) as isize {
                        if (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2) > r * r {
                            continue;
                        }
                        let y = y - up;
                        if edge {
                            let round = [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)];
                            for (x, y) in round {
                                if !grown || !self.on_body(x, y, up) {
                                    self.put(x, y, 'K');
                                }
                            }
                        } else {
                            self.put(x, y, fur);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_of_a_drawing_is_as_long_as_the_others() {
        for art in [&ART[..], &FILM, &SLEEP, &PLUG, &ZED, &HAT, &WIFI] {
            assert!(art.iter().all(|row| row.len() == art[0].len()), "{:?}", art[0]);
        }
    }

    #[test]
    fn it_moves_and_its_eyes_follow() {
        let mut cat = Puppet::new(7, false);
        for mood in [Mood::Home, Mood::Film, Mood::LostWifi, Mood::LostCable, Mood::Sleep] {
            cat.mood = mood;
            let new = (0..600).filter(|_| cat.step(1. / 60., None)).count();
            assert!((10..600).contains(&new), "{mood:?}: {new} pictures in 10 s");
        }
        cat.mood = Mood::Home;
        // The white of an eye is at the side the pointer is on.
        let mut glint = |look| {
            (0..60).for_each(|_| _ = cat.step(1. / 60., Some(look)));
            cat.next_blink = cat.t + 9.;
            cat.step(0., Some(look));
            cat.picture().iter().position(|c| *c == Some(0xFFFFFF)).expect("a glint") % W
        };
        assert!(glint((-1., 0.)) < glint((1., 0.)));
    }

    /// `CAT_PICTURES=<folder>`: each mood as a PPM, to look at.
    #[test]
    fn pictures() {
        let Some(dir) = std::env::var_os("CAT_PICTURES") else { return };
        for (name, mood, hat, taps) in [
            ("home", Mood::Home, true, 0),
            ("film", Mood::Film, false, 0),
            ("wifi", Mood::LostWifi, false, 0),
            ("cable", Mood::LostCable, false, 0),
            ("sleep", Mood::Sleep, false, 0),
            ("ball", Mood::Home, false, 10),
        ] {
            let mut cat = Puppet::new(7, hat);
            cat.mood = mood;
            (0..240).for_each(|_| _ = cat.step(1. / 60., Some((0., 0.))));
            (0..taps).for_each(|_| cat.tap());
            (0..80).for_each(|_| _ = cat.step(1. / 60., Some((0., 0.))));
            let mut ppm = format!("P6 {W} {H} 255\n").into_bytes();
            for c in cat.picture() {
                ppm.extend_from_slice(&c.unwrap_or(0x5A5C62).to_be_bytes()[1..]);
            }
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), ppm).unwrap();
        }
    }
}
