//! The newest picture, and the threads that use it: one feeds the system
//! camera at a steady rate, one the OBS plugin, one draws the preview.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ffmpeg_next::frame::Video;
use lenny_camera::{Camera, Error, Format};
use lenny_frames::Writer;

use crate::engine::{OpenCamera, Shared};
use crate::picture::{Canvas, Native, Preview, Text};
use crate::tls::lock;
use crate::{CameraStatus, Crop, Fit, Link, Output, Picture, Sprite};

/// After this long without a new frame, other apps get the card.
const STALE: Duration = Duration::from_secs(1);
/// After a pause the card stays this long, until the camera of the phone runs.
const RETURN: Duration = Duration::from_secs(3);
/// The sleeping cat moves this often.
const BREATH: Duration = Duration::from_millis(250);
const GLIDE: Duration = Duration::from_millis(300);
/// Between two tries to open the camera.
const RETRY: Duration = Duration::from_secs(5);

/// One decoded frame, as the sensor saw it.
pub struct Shot {
    pub frame: Video,
    pub rotation: u8,
    pub mirror: bool,
    pub at: Instant,
}

impl Shot {
    pub fn upright(&self) -> (u32, u32) {
        let (w, h) = (self.frame.width(), self.frame.height());
        if self.rotation % 2 == 1 { (h, w) } else { (w, h) }
    }
}

pub struct Wanted {
    pub shot: Option<Arc<Shot>>,
    /// The user hides: a card in place of the picture, with the cat or without.
    pub rest: Option<bool>,
    pub output: Output,
    pub crop: Crop,
    pub sprites: Arc<[Sprite]>,
    pub preview: Option<(u32, u32)>,
    pub check: bool,
    pub stop: bool,
}

pub struct Stage {
    wanted: Mutex<Wanted>,
    news: Condvar,
    picture: Mutex<Option<Arc<Picture>>>,
}

impl Stage {
    pub fn new(output: Output) -> Self {
        let wanted = Wanted {
            shot: None,
            rest: None,
            output,
            crop: Crop::default(),
            sprites: Arc::default(),
            preview: None,
            check: false,
            stop: false,
        };
        Self { wanted: Mutex::new(wanted), news: Condvar::new(), picture: Mutex::new(None) }
    }

    pub fn change(&self, change: impl FnOnce(&mut Wanted)) {
        change(&mut lock(&self.wanted));
        self.news.notify_all();
    }

    pub fn picture(&self) -> Option<Arc<Picture>> {
        lock(&self.picture).clone()
    }
}

fn is_new(shot: &Option<Arc<Shot>>, last: &Option<Arc<Shot>>) -> bool {
    match (shot, last) {
        (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
        (a, b) => a.is_some() != b.is_some(),
    }
}

/// Moves from one crop to the next, fast first and slow at the end.
struct Glide {
    from: Crop,
    to: Crop,
    start: Instant,
}

impl Glide {
    fn at(&self, now: Instant) -> Crop {
        let t = (now.saturating_duration_since(self.start).as_secs_f64() / GLIDE.as_secs_f64()).min(1.);
        let t = 1. - (1. - t).powi(3);
        let mix = |a: f64, b: f64| if t == 1. { b } else { a + (b - a) * t };
        let (a, b) = (self.from, self.to);
        Crop { x: mix(a.x, b.x), y: mix(a.y, b.y), w: mix(a.w, b.w), h: mix(a.h, b.h) }
    }

    fn aim(&mut self, to: Crop, now: Instant) {
        if to != self.to {
            *self = Self { from: self.at(now), to, start: now };
        }
    }
}

/// Which picture of the sleeping cat.
fn breath(since: Instant, now: Instant) -> usize {
    (now.duration_since(since).as_millis() / BREATH.as_millis()) as usize
}

/// When to give the camera its next frame. The rate is steady, but a new
/// picture may come up to half a frame early, and a repeated one waits half a
/// frame for a new one. So a picture of the phone goes out as it comes.
struct Pace {
    due: Instant,
    every: Duration,
}

impl Pace {
    fn next(&self, fresh: bool) -> Instant {
        if fresh { self.due - self.every / 2 } else { self.due + self.every / 2 }
    }

    fn done(&mut self, now: Instant) {
        self.due += self.every;
        if self.due + self.every < now {
            self.due = now;
        }
    }
}

#[derive(PartialEq)]
enum Drawn {
    Nothing,
    /// With the step of the cat.
    Card(Text, Option<usize>),
    Shot(Crop, Fit),
}

pub fn feed_camera(shared: &Shared, mut open: OpenCamera) {
    let mut next_try = Instant::now();
    loop {
        let output = {
            let mut wanted = lock(&shared.stage.wanted);
            while !wanted.stop && !wanted.check && Instant::now() < next_try {
                let wait = next_try.saturating_duration_since(Instant::now());
                wanted = wait_news(shared, wanted, wait);
            }
            if wanted.stop {
                return;
            }
            wanted.check = false;
            wanted.output
        };
        next_try = Instant::now() + RETRY;
        let format = Format { w: output.w, h: output.h, fps: output.fps };
        let status = match open(format) {
            Ok(mut camera) => {
                if let Some(e) = camera.problem() {
                    log::warn!("only some apps see the camera: {e}");
                }
                show(shared, working(&mut *camera));
                match feed(shared, camera, format) {
                    Ok(()) => {
                        // Another format, or the end.
                        next_try = Instant::now();
                        continue;
                    }
                    Err(e) => status(e),
                }
            }
            Err(e) => status(e),
        };
        show(shared, status);
    }
}

fn show(shared: &Shared, status: CameraStatus) {
    if shared.with(|i| std::mem::replace(&mut i.snap.camera, status.clone()) != status) {
        log::info!("system camera: {status:?}");
    }
}

fn status(e: Error) -> CameraStatus {
    match e {
        Error::Missing { why, fix } => CameraStatus::Missing { why, fix },
        Error::Failed(why) => CameraStatus::Missing { why, fix: None },
    }
}

fn working(camera: &mut dyn Camera) -> CameraStatus {
    let in_use = camera.in_use();
    match camera.problem() {
        // Some apps already see it. The user can help the others.
        Some(e @ Error::Missing { .. }) if !in_use => status(e.clone()),
        _ if in_use => CameraStatus::InUse,
        _ => CameraStatus::Ready,
    }
}

fn wait_news<'a>(
    shared: &'a Shared,
    wanted: std::sync::MutexGuard<'a, Wanted>,
    time: Duration,
) -> std::sync::MutexGuard<'a, Wanted> {
    shared.stage.news.wait_timeout(wanted, time).unwrap_or_else(std::sync::PoisonError::into_inner).0
}

/// Until the format changes, or the engine stops.
fn feed(shared: &Shared, mut camera: Box<dyn Camera>, format: Format) -> Result<(), Error> {
    let now = Instant::now();
    let mut canvas = Canvas::new(format.w, format.h);
    let mut pace = Pace { due: now, every: Duration::from_secs(1) / format.fps };
    let mut last: Option<Arc<Shot>> = None;
    let mut drawn = Drawn::Nothing;
    let (mut look, begin) = (now, now);
    let mut rested: Option<(bool, Instant)> = None;
    let start = lock(&shared.stage.wanted).crop;
    let mut glide = Glide { from: start, to: start, start: now };
    let mut active = camera.in_use();
    loop {
        let (shot, fit, rest, sprites) = {
            let mut wanted = lock(&shared.stage.wanted);
            loop {
                let o = wanted.output;
                if wanted.stop || (Format { w: o.w, h: o.h, fps: o.fps }) != format {
                    return Ok(());
                }
                let wait = if active {
                    pace.next(is_new(&wanted.shot, &last)).saturating_duration_since(Instant::now())
                } else if is_new(&wanted.shot, &last) || wanted.check {
                    Duration::ZERO
                } else {
                    Duration::from_millis(100)
                };
                if wait.is_zero() {
                    break;
                }
                wanted = wait_news(shared, wanted, wait);
                if !active {
                    break;
                }
            }
            if std::mem::take(&mut wanted.check) && camera.problem().is_some() && !camera.in_use() {
                // Open it again, with the part that was missing.
                return Ok(());
            }
            glide.aim(wanted.crop, Instant::now());
            (wanted.shot.clone(), wanted.output.fit, wanted.rest, wanted.sprites.clone())
        };
        let now = Instant::now();
        active = camera.in_use();
        let fresh = is_new(&shot, &last);
        if let Some(cat) = rest {
            rested = Some((cat, now + RETURN));
        }
        let old = shot.as_ref().is_none_or(|s| now.duration_since(s.at) >= STALE);
        let live = || matches!(shared.snapshot().link, Link::Live(_));
        let draw = match (&shot, rested) {
            (_, Some((cat, until))) if rest.is_some() || old && now < until && live() => {
                Drawn::Card(Text::Rest, cat.then(|| breath(begin, now)))
            }
            (Some(_), _) if !old => Drawn::Shot(glide.at(now), fit),
            (Some(_), _) if live() => Drawn::Card(Text::NoPicture, None),
            _ => Drawn::Card(Text::Waiting, None),
        };
        let dirty = draw != drawn || fresh && matches!(draw, Drawn::Shot(..));
        if active || matches!(drawn, Drawn::Nothing) || (dirty && matches!(draw, Drawn::Card(..))) {
            if dirty {
                match (&draw, &shot) {
                    (Drawn::Shot(crop, fit), Some(shot)) => {
                        if let Err(e) = canvas.draw(shot, *crop, *fit, &sprites) {
                            log::warn!("a picture could not be drawn: {e}");
                        }
                    }
                    (Drawn::Card(text, cat), _) => canvas.draw_card(*text, *cat),
                    _ => {}
                }
                drawn = draw;
            }
            camera.write(&canvas.frame())?;
            pace.done(Instant::now());
        }
        last = shot;
        if look <= now {
            look = now + Duration::from_millis(500);
            let status = working(&mut *camera);
            if shared.snapshot().camera != status {
                show(shared, status);
            }
        }
    }
}

/// Gives each picture to the OBS plugin as it comes. Does nothing while no OBS
/// with a Lenny source runs. The crop jumps: in a glide, each step would be
/// another size for OBS.
pub fn feed_obs(shared: &Shared) {
    let (mut native, mut last) = (Native::default(), None);
    let (mut card, mut size, begin): (Option<Canvas>, _, _) = (None, (1280, 720), Instant::now());
    let (mut writer, mut look): (Option<Writer>, _) = (None, Instant::now());
    loop {
        let (crop, rest, sprites) = {
            let mut wanted = lock(&shared.stage.wanted);
            while !wanted.stop && !is_new(&wanted.shot, &last) {
                if wanted.rest.is_some() {
                    wanted = wait_news(shared, wanted, BREATH);
                    break;
                }
                wanted = shared.stage.news.wait(wanted).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            if wanted.stop {
                return;
            }
            last = wanted.shot.clone();
            (wanted.crop, wanted.rest, wanted.sprites.clone())
        };
        writer = writer.filter(|w| (last.is_some() || rest.is_some()) && w.in_use());
        if writer.is_none() && look <= Instant::now() {
            look = Instant::now() + STALE;
            writer = Writer::open().ok();
        }
        let Some(writer) = &mut writer else { continue };
        if let Some(cat) = rest {
            // In the size of the last picture: another one would move things in the scene.
            let canvas = card.get_or_insert_with(|| Canvas::new(size.0, size.1));
            canvas.draw_card(Text::Rest, cat.then(|| breath(begin, Instant::now())));
            if let Err(e) = canvas.write(writer) {
                log::warn!("no card for OBS: {e}");
            }
        } else if let Some(shot) = &last {
            card = None;
            match native.draw(shot, crop, &sprites, writer) {
                Ok(now) => size = now,
                Err(e) => log::warn!("no picture for OBS: {e}"),
            }
        }
    }
}

pub fn draw_preview(shared: &Shared) {
    let mut preview = Preview::default();
    let mut last = (None, None);
    loop {
        let (shot, size) = {
            let mut wanted = lock(&shared.stage.wanted);
            loop {
                if wanted.stop {
                    return;
                }
                let changed = is_new(&wanted.shot, &last.0) || wanted.preview != last.1;
                if changed && (wanted.preview.is_some() || last.1.is_some()) {
                    break;
                }
                wanted = shared.stage.news.wait(wanted).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            (wanted.shot.clone(), wanted.preview)
        };
        let picture = match (&shot, size) {
            (Some(shot), Some(size)) => {
                preview.draw(shot, size).inspect_err(|e| log::warn!("no preview of a picture: {e}")).ok()
            }
            _ => None,
        };
        if size.is_none() {
            preview = Preview::default();
        }
        *lock(&shared.stage.picture) = picture.map(Arc::new);
        last = (shot, size);
        shared.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_ends_exactly_and_turns_smoothly() {
        let t = Instant::now();
        let (whole, right) = (Crop::default(), Crop { x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
        let mut g = Glide { from: whole, to: whole, start: t };
        g.aim(right, t);
        assert_eq!(g.at(t), whole);
        let mid = g.at(t + GLIDE / 2);
        assert!(mid.x > 0.25 && mid.x < 0.5 && mid.w < 0.75);
        // A new target on the way starts from where it is.
        g.aim(whole, t + GLIDE / 2);
        assert_eq!(g.at(t + GLIDE / 2), mid);
        assert_eq!(g.at(t + GLIDE * 2), whole);
    }

    /// Frames of the phone at `phone` fps for 10 s: how many go out, and the longest wait.
    fn simulate(phone: f64, out: u32) -> (usize, Duration) {
        let t0 = Instant::now();
        let (mut pace, mut written) = (Pace { due: t0, every: Duration::from_secs(1) / out }, 0);
        let (mut now, mut shown, mut longest) = (t0, 0, Duration::ZERO);
        let arrival = |n: usize| t0 + Duration::from_secs_f64(n as f64 / phone + 0.004);
        while now < t0 + Duration::from_secs(10) {
            let newest = (0..).take_while(|n| arrival(*n) <= now).count();
            if pace.next(newest > shown) <= now {
                if newest > shown {
                    longest = longest.max(now - arrival(newest - 1));
                }
                (shown, written) = (newest, written + 1);
                pace.done(now);
            }
            now += Duration::from_millis(1);
        }
        (written, longest)
    }

    #[test]
    fn steady_rate_without_waiting() {
        for (phone, out) in [(30., 30), (60., 30), (30., 60), (60., 60), (29.9, 30), (0.1, 30)] {
            let (written, longest) = simulate(phone, out);
            assert!(written.abs_diff(out as usize * 10) <= 2, "{phone} to {out}: {written}");
            assert!(longest <= Duration::from_millis(18), "{phone} to {out}: {longest:?}");
        }
    }
}
