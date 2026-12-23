//! The engine without a window. Prints what a UI would see.
//!
//! ```text
//! cargo run -p lenny-engine --example headless -- [--port N] [--dir PATH] [--allow]
//!   [--output WxHxFPS] [--fill] [--preview WxH] [--seconds N]
//! ```

use std::sync::mpsc;
use std::time::{Duration, Instant};

use lenny_engine::{Command, Config, Fit, Link, Output, Snapshot};

struct Log(Instant);

impl log::Log for Log {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("lenny")
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            println!("{:6.2} {:5} {}", self.0.elapsed().as_secs_f32(), r.level(), r.args());
        }
    }

    fn flush(&self) {}
}

fn main() {
    lenny_engine::decoder_test();
    let _ = log::set_logger(Box::leak(Box::new(Log(Instant::now()))));
    log::set_max_level(log::LevelFilter::Info);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let sizes = |name: &str| -> Option<Vec<u32>> {
        Some(value(name)?.split('x').map(|n| n.parse().unwrap_or_else(|_| panic!("{name} needs numbers"))).collect())
    };

    let (tx, wakes) = mpsc::channel();
    let config = Config {
        data_dir: value("--dir").map_or_else(|| std::env::temp_dir().join("lenny-headless"), Into::into),
        name: "Headless Lenny".into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        port: value("--port").map_or(47474, |p| p.parse().expect("--port needs a number")),
    };
    let engine = lenny_engine::start(
        config,
        std::sync::Arc::new(move || {
            let _ = tx.send(());
        }),
    );
    let mut output = Output { fit: if flag("--fill") { Fit::Fill } else { Fit::Bars }, ..Output::default() };
    if let Some(&[w, h, fps]) = sizes("--output").as_deref() {
        output = Output { w, h, fps, ..output };
    }
    engine.send(Command::Output(output));
    if let Some(&[w, h]) = sizes("--preview").as_deref() {
        engine.send(Command::Preview(Some((w, h))));
    }

    let start = Instant::now();
    let end = value("--seconds").map(|s| Duration::from_secs(s.parse().expect("--seconds needs a number")));
    let (mut last, mut pictures, mut seen) = (Snapshot::default(), 0_u32, 0);
    let mut cpu: Option<(Instant, f64)> = None;
    while end.is_none_or(|end| start.elapsed() < end) {
        let _ = wakes.recv_timeout(Duration::from_millis(200));
        while wakes.try_recv().is_ok() {}
        if let Some(p) = engine.picture().filter(|p| p.n != seen) {
            (pictures, seen) = (pictures + 1, p.n);
        }
        let now = engine.snapshot();
        if *now == last {
            continue;
        }
        let t = start.elapsed().as_secs_f32();
        if now.pair_uri != last.pair_uri {
            println!("{t:6.2} link      {}", now.pair_uri);
        }
        if (&now.usb, &now.camera, &now.problem) != (&last.usb, &last.camera, &last.problem) {
            println!("{t:6.2} system    usb {:?}, camera {:?}, problem {:?}", now.usb, now.camera, now.problem);
        }
        match &now.link {
            Link::Live(l) => {
                // The share of one core since the last line.
                let used = cpu_seconds();
                let share = cpu.map(|(at, before)| (used - before) / at.elapsed().as_secs_f64() * 100.);
                if last.link != now.link && cpu.is_none_or(|(at, _)| at.elapsed() > Duration::from_millis(900)) {
                    println!(
                        "{t:6.2} live      {} {:?} {} fps {} kbps {} ms {} usb={} previews={pictures} cpu={:.0}%",
                        l.name,
                        l.size,
                        l.fps,
                        l.kbps,
                        l.delay_ms,
                        l.decoder,
                        l.usb,
                        share.unwrap_or(0.)
                    );
                    cpu = Some((Instant::now(), used));
                }
            }
            other if *other != last.link => println!("{t:6.2} {other:?}"),
            _ => {}
        }
        if flag("--allow") && matches!(now.link, Link::Asking { .. }) {
            engine.send(Command::Allow);
        }
        last = Snapshot::clone(&now);
    }
    for (name, value) in engine.facts() {
        println!("{name}: {value}");
    }
}

/// Of this process so far. 0 where there is no /proc.
fn cpu_seconds() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let fields = stat.rsplit(')').next().unwrap_or_default().split_whitespace();
    fields.skip(11).take(2).filter_map(|v| v.parse::<f64>().ok()).sum::<f64>() / 100.
}
