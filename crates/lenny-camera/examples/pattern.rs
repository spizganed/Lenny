//! Writes a moving test picture: `pattern [width height fps seconds]`.

use std::time::{Duration, Instant};

use lenny_camera::{Error, Format, Frame, open};

fn main() -> Result<(), Error> {
    let numbers: Vec<u32> = std::env::args().skip(1).filter_map(|arg| arg.parse().ok()).collect();
    let [w, h, fps, seconds] = numbers[..] else {
        return run(Format { w: 1280, h: 720, fps: 30 }, u32::MAX);
    };
    run(Format { w, h, fps }, seconds)
}

fn run(format: Format, seconds: u32) -> Result<(), Error> {
    let mut camera = match open("Lenny", format) {
        Err(Error::Missing { why, fix }) => {
            println!("{why}\nCommand: {fix:?}");
            std::process::exit(1);
        }
        camera => camera?,
    };
    if let Some(problem) = camera.problem() {
        println!("Not for all apps: {problem:?}");
    }
    let (w, h) = (format.w as usize, format.h as usize);
    let (mut y, mut uv) = (vec![0; w * h], vec![0; w * h / 2]);
    let (start, mut in_use) = (Instant::now(), None);
    let mut slowest = Duration::ZERO;
    for n in 0..format.fps.saturating_mul(seconds) {
        let bar = n as usize * 8 % w;
        for (i, row) in y.chunks_exact_mut(w).enumerate() {
            row.fill((16 + i * 200 / h) as u8);
            row[bar..(bar + 40).min(w)].fill(235);
        }
        for (i, pixel) in uv.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            pixel.fill((64 + i % (w / 2) * 256 / w) as u8);
        }
        let before = Instant::now();
        camera.write(&Frame { y: &y, y_stride: w, uv: &uv, uv_stride: w })?;
        slowest = slowest.max(before.elapsed());
        let now = Some(camera.in_use());
        if now != in_use {
            println!(
                "{:6.2} s: {}",
                start.elapsed().as_secs_f32(),
                if now == Some(true) { "in use" } else { "not in use" }
            );
            in_use = now;
        }
        let next = start + Duration::from_secs(1) * (n + 1) / format.fps;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    println!("slowest write: {slowest:?}");
    Ok(())
}
