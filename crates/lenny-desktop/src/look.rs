//! Colours, type and motion: the same values as `Design.kt` of the phone app.

use std::collections::HashMap;
use std::time::Instant;

use gpui_kit::{App, Global, Hsla, SharedString, Window, rgba};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub page: Hsla,
    pub panel: Hsla,
    pub control: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    /// Marks, selected edges, the focus bracket.
    pub accent: Hsla,
    pub live: Hsla,
    pub warn: Hsla,
    pub danger: Hsla,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Oled,
    Dark,
    Light,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::Oled, Self::Dark, Self::Light];

    pub fn palette(self) -> Palette {
        let c = |v: u32| -> Hsla { rgba(v << 8 | 0xFF).into() };
        match self {
            Self::Oled => Palette {
                page: c(0x000000),
                panel: c(0x0B0C0F),
                control: c(0x14161B),
                border: c(0x1E2028),
                text: c(0xF3F5F8),
                muted: c(0x8E95A2),
                accent: c(0x3B82F6),
                live: c(0x10B981),
                warn: c(0xF59E0B),
                danger: c(0xF87171),
            },
            Self::Dark => Palette {
                page: c(0x1E1F22),
                panel: c(0x2B2D31),
                control: c(0x383A40),
                border: c(0x3F4147),
                text: c(0xF2F3F5),
                muted: c(0xA6ACB5),
                accent: c(0x6BA0FF),
                live: c(0x2DBE6C),
                warn: c(0xF0B232),
                danger: c(0xFF8A8A),
            },
            Self::Light => Palette {
                page: c(0xF1F3F6),
                panel: c(0xFFFFFF),
                control: c(0xF1F3F5),
                border: c(0xE2E5EB),
                text: c(0x111318),
                muted: c(0x5C6470),
                accent: c(0x2563EB),
                live: c(0x047857),
                warn: c(0xB45309),
                danger: c(0xDC2626),
            },
        }
    }
}

/// Controls on the picture: dark in every theme, because the picture can be anything.
pub fn on_stage() -> Palette {
    let c = |v: u32| -> Hsla { rgba(v).into() };
    Palette {
        page: c(0x000000FF),
        panel: c(0x0B0C0FE0),
        control: c(0xFFFFFF24),
        border: c(0xFFFFFF1F),
        text: c(0xFFFFFFFF),
        muted: c(0xB9BFCAFF),
        accent: c(0x7CB0FFFF),
        live: c(0x34D399FF),
        warn: c(0xFBBF24FF),
        danger: c(0xFCA5A5FF),
    }
}

/// Fill behind white text, the same in every theme.
pub fn cobalt() -> Hsla {
    rgba(0x2563EBFF).into()
}

pub fn white() -> Hsla {
    rgba(0xFFFFFFFF).into()
}

pub struct Look(pub Palette);
impl Global for Look {}

pub fn palette(cx: &App) -> Palette {
    cx.global::<Look>().0
}

pub const TEXT: &str = "Inter";
pub const DISPLAY: &str = "Space Grotesk";

pub fn fonts(cx: &App) {
    // One copy of the fonts for both apps.
    const INTER: &[u8] = include_bytes!("../../../android/app/src/main/res/font/inter.ttf");
    const GROTESK: &[u8] = include_bytes!("../../../android/app/src/main/res/font/space_grotesk.ttf");
    if let Err(e) = cx.text_system().add_fonts(vec![INTER.into(), GROTESK.into()]) {
        log::warn!("fonts: {e}");
    }
}

/// One family of springs, as on the phone: stiffness and damping ratio.
#[derive(Clone, Copy)]
pub struct Motion(f32, f32);

impl Motion {
    /// Press, select, thumb, icon.
    pub const TOUCH: Self = Self(900., 0.68);
    /// Chips, bars, a control that opens.
    pub const PART: Self = Self(480., 0.82);
    /// The picture, panels.
    pub const SCENE: Self = Self(260., 0.92);
    /// Opacity: no bounce.
    pub const FADE: Self = Self(700., 1.);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Soft {
    pub at: f32,
    pub speed: f32,
}

impl Soft {
    /// Moves toward `to`. False when it has arrived.
    pub fn step(&mut self, to: f32, dt: f32, Motion(k, z): Motion, near: f32) -> bool {
        let c = 2. * z * k.sqrt();
        // Small steps: a late frame must not make the spring explode.
        let n = (dt / 0.004).ceil().max(1.);
        let h = dt / n;
        for _ in 0..n as u32 {
            self.speed += (k * (to - self.at) - c * self.speed) * h;
            self.at += self.speed * h;
        }
        if (to - self.at).abs() < near && self.speed.abs() < near * 20. {
            *self = Self { at: to, speed: 0. };
            return false;
        }
        true
    }
}

/// Springs by name for a view that draws from its state. A value starts at
/// its first target and asks for frames only while it moves.
#[derive(Default)]
pub struct Springs(HashMap<SharedString, (Soft, Instant)>);

/// A pause between frames is not motion time.
pub const LONGEST_STEP: f32 = 0.05;

impl Springs {
    pub fn to(&mut self, name: impl Into<SharedString>, to: f32, motion: Motion, window: &Window) -> f32 {
        self.from(name, to, to, motion, window)
    }

    /// As `to`, but a new value starts at `from`.
    pub fn from(&mut self, name: impl Into<SharedString>, from: f32, to: f32, motion: Motion, window: &Window) -> f32 {
        let now = Instant::now();
        let (soft, last) = self.0.entry(name.into()).or_insert((Soft { at: from, speed: 0. }, now));
        let dt = (now - *last).as_secs_f32().min(LONGEST_STEP);
        *last = now;
        if (soft.at != to || soft.speed != 0.) && soft.step(to, dt, motion, 0.0008 * to.abs().max(1.)) {
            window.request_animation_frame();
        }
        soft.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_arrive_also_with_late_frames() {
        for motion in [Motion::TOUCH, Motion::PART, Motion::SCENE, Motion::FADE] {
            for dt in [0.004, 0.016, LONGEST_STEP] {
                let (mut s, mut t, mut top) = (Soft::default(), 0., 0f32);
                while s.step(1., dt, motion, 0.001) {
                    t += dt;
                    top = top.max(s.at);
                    assert!(t < 1.5, "never arrives");
                }
                assert_eq!(s.at, 1.);
                assert!(top < 1.1, "jumps over by {top}");
            }
        }
    }
}
