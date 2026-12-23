//! The controls a phone reports, as marks on a dial.

use gpui_kit::SharedString;
use lenny_engine::{Control, Kind, State, Value};

use crate::assets;

pub struct Tool {
    pub id: String,
    pub name: SharedString,
    pub icon: &'static str,
    /// One mark per value.
    pub marks: Vec<f64>,
    pub major: usize,
    pub index: usize,
    /// The phone sets it, or it stands on its resting value.
    pub auto: bool,
    /// Under the icon and over the dial.
    pub shown: SharedString,
    pub off: bool,
    has_auto: bool,
    /// On or off: neither is a change away from Auto.
    pub toggle: bool,
}

const SHUTTERS: [f64; 22] = [
    30., 40., 50., 60., 80., 100., 125., 160., 200., 250., 320., 400., 500., 640., 800., 1000., 1250., 1600., 2000.,
    2500., 3200., 4000.,
];

fn say(id: &str, v: f64) -> String {
    match id {
        "ev" if v.abs() < 0.05 => "0".into(),
        "ev" => format!("{v:+.1}"),
        "shutter" => format!("1/{:.0}", 1e6 / v),
        "focus" if v == 0. => "Far".into(),
        "focus" if v < 1. => format!("{:.1} m", 1. / v),
        "focus" => format!("{:.0} cm", 100. / v),
        "kelvin" => format!("{v:.0} K"),
        _ if v.fract().abs() < 0.001 => format!("{v:.0}"),
        _ => format!("{v:.1}"),
    }
}

fn marks(id: &str, min: f64, max: f64, step: f64, log: bool) -> (Vec<f64>, usize) {
    if !(max > min && min.is_finite() && max.is_finite()) {
        return (vec![min], 1);
    }
    if id == "shutter" {
        let all = SHUTTERS.iter().map(|s| 1e6 / s).filter(|v| *v >= min && *v <= max * 1.001);
        return (all.collect(), 3);
    }
    if log && min > 0. {
        // Thirds of a stop from 100, as on a camera.
        let first = (3. * (min / 100.).log2()).ceil() as i32;
        let last = (3. * (max / 100.).log2()).floor() as i32;
        return ((first..=last.min(first + 60)).map(|i| (100. * 2f64.powf(i as f64 / 3.)).round()).collect(), 3);
    }
    // No more marks than a hand can use.
    let step = if step > 0. { step.max((max - min) / 60.) } else { (max - min) / 40. };
    let n = ((max - min) / step).round() as usize;
    let major = if id == "ev" { (1. / step).round().max(1.) as usize } else { 5 };
    ((0..=n).map(|i| min + i as f64 * step).collect(), major)
}

pub fn tool(c: &Control, state: &State) -> Option<Tool> {
    let now = state.controls.get(&c.id).copied().unwrap_or(Value { auto: c.auto, value: 0. });
    let (marks, major, names) = match &c.kind {
        Kind::Range { min, max, step, log } => {
            let (m, major) = marks(&c.id, *min, *max, *step, *log);
            let names = m.iter().map(|v| say(&c.id, *v).into()).collect();
            (m, major, names)
        }
        Kind::Choice { options } => {
            ((0..options.len()).map(|i| i as f64).collect(), 1, options.iter().map(|o| o.clone().into()).collect())
        }
        Kind::Toggle => (vec![0., 1.], 1, vec!["Off".into(), "On".into()]),
    };
    let names: Vec<SharedString> = names;
    let index =
        (0..marks.len()).min_by(|a, b| (marks[*a] - now.value).abs().total_cmp(&(marks[*b] - now.value).abs()))?;
    let held = c.id == "focus" && state.point.is_some() && now.auto;
    let rest = c.id == "ev" && now.value.abs() < 0.05 || matches!(c.kind, Kind::Toggle) && now.value == 0.;
    let auto = (now.auto || rest) && !held;
    let shown = if held {
        "Point".into()
    } else if matches!(c.kind, Kind::Toggle) {
        // "On" alone does not say what is on.
        c.label.clone().into()
    } else if now.auto && c.id != "ev" {
        "Auto".into()
    } else {
        names[index].clone()
    };
    Some(Tool {
        id: c.id.clone(),
        name: if c.id == "kelvin" { "Colour".into() } else { c.label.clone().into() },
        icon: match c.id.as_str() {
            "ev" => assets::SUN,
            "iso" => assets::APERTURE,
            "shutter" => assets::TIMER,
            "focus" => assets::FOCUS,
            "white" | "kelvin" => assets::COLOUR,
            _ => assets::SLIDERS,
        },
        marks,
        major,
        index,
        auto,
        shown,
        off: state.off.contains(&c.id),
        has_auto: c.auto,
        toggle: matches!(c.kind, Kind::Toggle),
    })
}

impl Tool {
    pub fn rest(&self) -> Value {
        Value { auto: self.has_auto, value: if self.id == "ev" { 0. } else { self.marks[self.index] } }
    }
}

pub fn times(z: f64) -> String {
    if (z - z.round()).abs() < 0.05 { format!("{z:.0}") } else { format!("{z:.1}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_stay_in_range_and_few() {
        for (id, min, max, step, log) in [
            ("ev", -2., 2., 1. / 6., false),
            ("iso", 50., 51200., 1., true),
            ("shutter", 12.8, 3.4e7, 1., true),
            ("focus", 0., 10., 0.25, false),
            ("new", 0., 1e9, 1e-9, false),
        ] {
            let (m, _) = marks(id, min, max, step, log);
            assert!(m.len() > 3 && m.len() <= 61, "{id}: {}", m.len());
            assert!(m.iter().all(|v| *v >= min - 1e-6 && *v <= max * 1.001 + 1e-6), "{id}: {m:?}");
            assert!(m.windows(2).all(|w| w[0] != w[1]), "{id}");
        }
        assert_eq!(marks("x", 3., 3., 1., false).0, [3.]);
        assert_eq!(marks("x", 0., f64::NAN, 1., false).0, [0.]);
    }

    #[test]
    fn values_read_well() {
        assert_eq!(say("ev", 0.), "0");
        assert_eq!(say("ev", 1.), "+1.0");
        assert_eq!(say("shutter", 1e6 / 60.), "1/60");
        assert_eq!(say("focus", 2.5), "40 cm");
        assert_eq!(times(0.6), "0.6");
        assert_eq!(times(2.0), "2");
    }
}
