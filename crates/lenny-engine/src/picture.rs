//! Picture work: what part of a frame goes where, scaling, turning, the card
//! that stands in when there is no picture.

use std::ffi::c_int;

use ffmpeg_next as ff;
use ffmpeg_next::ffi;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use lenny_camera::Frame;

use crate::stage::Shot;
use crate::{Crop, Fit, Picture, Sprite};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The part of the frame to take (as the sensor saw it), and where its upright
/// picture goes. All even: colour has half the resolution.
fn layout(frame: (u32, u32), rotation: u8, mirror: bool, crop: Crop, out: (u32, u32), fit: Fit) -> (Rect, Rect) {
    let (fw, fh) = (frame.0 as f64, frame.1 as f64);
    let (uw, uh) = if rotation % 2 == 1 { (fh, fw) } else { (fw, fh) };
    let (ow, oh) = (out.0 as f64, out.1 as f64);
    let (mut x, mut y, mut w, mut h) = (crop.x * uw, crop.y * uh, crop.w * uw, crop.h * uh);
    let place = match fit {
        Fit::Fill => {
            let scale = (ow / w).max(oh / h);
            let (cut_w, cut_h) = (w - ow / scale, h - oh / scale);
            (x, y, w, h) = (x + cut_w / 2., y + cut_h / 2., w - cut_w, h - cut_h);
            Rect { x: 0, y: 0, w: out.0, h: out.1 }
        }
        Fit::Bars => {
            let scale = (ow / w).min(oh / h);
            let (pw, ph) = (even(w * scale, out.0), even(h * scale, out.1));
            Rect { x: ((out.0 - pw) / 2) & !1, y: ((out.1 - ph) / 2) & !1, w: pw, h: ph }
        }
    };
    if mirror {
        x = uw - x - w;
    }
    // From upright back to the sensor.
    let (x, y, w, h) = match rotation {
        0 => (x, y, w, h),
        1 => (y, fh - x - w, h, w),
        2 => (fw - x - w, fh - y - h, w, h),
        _ => (fw - y - h, x, h, w),
    };
    let (w, h) = (even(w, frame.0), even(h, frame.1));
    let at = |v: f64, max: u32| (v.round().max(0.) as u32).min(max) & !1;
    (Rect { x: at(x, frame.0 - w), y: at(y, frame.1 - h), w, h }, place)
}

/// The nearest even size from 2 to `max`.
fn even(v: f64, max: u32) -> u32 {
    ((v / 2.).round() as u32 * 2).clamp(2, (max & !1).max(2))
}

/// Copies a plane of `w` x `h` pixels of `N` bytes, turned clockwise by quarter
/// turns and then mirrored.
fn turn<const N: usize>(
    src: &[u8],
    src_stride: usize,
    (w, h): (usize, usize),
    rotation: u8,
    mirror: bool,
    dst: &mut [u8],
    dst_stride: usize,
) {
    if rotation.is_multiple_of(2) {
        // Rows stay rows, which is much faster than single pixels.
        let backwards = (rotation == 2) != mirror;
        for (row, to) in dst.chunks_mut(dst_stride).enumerate().take(h) {
            let row = if rotation == 2 { h - 1 - row } else { row };
            let (to, from) = (&mut to[..w * N], &src[row * src_stride..][..w * N]);
            if backwards {
                let pixels = from.as_chunks::<N>().0.iter().rev();
                to.as_chunks_mut::<N>().0.iter_mut().zip(pixels).for_each(|(to, from)| *to = *from);
            } else {
                to.copy_from_slice(from);
            }
        }
        return;
    }
    let (sx, sy) = (N as isize, src_stride as isize);
    // Where the top left pixel comes from, and the steps to the right and down.
    let (mut start, mut across, down) =
        if rotation == 1 { ((h as isize - 1) * sy, -sy, sx) } else { ((w as isize - 1) * sx, sy, -sx) };
    let (tw, th) = (h, w);
    if mirror {
        start += (tw as isize - 1) * across;
        across = -across;
    }
    // Small blocks: a column of the source is a new cache line each time.
    const BLOCK: usize = 32;
    for (band, rows) in dst.chunks_mut(dst_stride * BLOCK).enumerate().take(th.div_ceil(BLOCK)) {
        for left in (0..tw).step_by(BLOCK) {
            let right = (left + BLOCK).min(tw);
            for (row, to) in rows.chunks_mut(dst_stride).enumerate().take(th - band * BLOCK) {
                let mut from = start + (band * BLOCK + row) as isize * down + left as isize * across;
                for pixel in to[left * N..right * N].as_chunks_mut::<N>().0 {
                    pixel.copy_from_slice(&src[from as usize..from as usize + N]);
                    from += across;
                }
            }
        }
    }
}

/// Scales a part of a frame. Keeps its tables while the sizes stay.
#[derive(Default)]
struct Scaler {
    context: Option<ff::software::scaling::Context>,
    colour: Option<(ffi::AVColorSpace, bool)>,
    fast: bool,
}

impl Scaler {
    fn run(&mut self, src: &Video, part: Rect, dst: &mut Video) -> Result<(), ff::Error> {
        let flags = if self.fast {
            ff::software::scaling::Flags::FAST_BILINEAR
        } else {
            ff::software::scaling::Flags::BILINEAR
        };
        let (from, to) = (src.format(), dst.format());
        let same = self.context.as_ref().is_some_and(|c| {
            let (i, o) = (c.input(), c.output());
            (i.format, i.width, i.height, o.format, o.width, o.height)
                == (from, part.w, part.h, to, dst.width(), dst.height())
        });
        if !same {
            self.colour = None;
            self.context = None;
            self.context =
                Some(ff::software::scaling::Context::get(from, part.w, part.h, to, dst.width(), dst.height(), flags)?);
        }
        let context = self.context.as_mut().ok_or(ff::Error::Bug)?;
        // SAFETY: valid frames and context. `part` lies in `src` (see `layout`),
        // so the moved plane pointers and the read size stay inside its planes.
        unsafe {
            let raw = src.as_ptr();
            let colour = ((*raw).colorspace, (*raw).color_range == ffi::AVColorRange::AVCOL_RANGE_JPEG);
            if self.colour != Some(colour) {
                let table = match colour.0 {
                    ffi::AVColorSpace::AVCOL_SPC_BT470BG | ffi::AVColorSpace::AVCOL_SPC_SMPTE170M => ffi::SWS_CS_ITU601,
                    ffi::AVColorSpace::AVCOL_SPC_BT2020_NCL => ffi::SWS_CS_BT2020,
                    _ => ffi::SWS_CS_ITU709,
                };
                ffi::sws_setColorspaceDetails(
                    context.as_mut_ptr(),
                    ffi::sws_getCoefficients(table as c_int),
                    colour.1 as c_int,
                    ffi::sws_getCoefficients(ffi::SWS_CS_ITU709 as c_int),
                    0,
                    0,
                    1 << 16,
                    1 << 16,
                );
                self.colour = Some(colour);
            }
            let mut planes = [std::ptr::null(); 4];
            for (i, plane) in planes.iter_mut().enumerate().take(src.planes()) {
                *plane = (*raw).data[i].add(offset(src, i, part.x, part.y)).cast_const();
            }
            let to = dst.as_mut_ptr();
            let rows = ffi::sws_scale(
                context.as_mut_ptr(),
                planes.as_ptr(),
                (*raw).linesize.as_ptr(),
                0,
                part.h as c_int,
                (*to).data.as_ptr().cast(),
                (*to).linesize.as_ptr(),
            );
            if rows < 0 { Err(rows.into()) } else { Ok(()) }
        }
    }
}

/// Bytes from the start of a plane to the pixel `x`, `y`.
fn offset(frame: &Video, plane: usize, x: u32, y: u32) -> usize {
    // SAFETY: the description of a pixel format is static.
    let desc = unsafe { &*ffi::av_pix_fmt_desc_get(frame.format().into()) };
    let colour = plane > 0;
    let step = desc.comp.iter().find(|c| c.plane as usize == plane).map_or(1, |c| c.step as usize);
    let x = if colour { x >> desc.log2_chroma_w } else { x } as usize;
    let y = if colour { y >> desc.log2_chroma_h } else { y } as usize;
    y * frame.stride(plane) + x * step
}

/// The planes of an 8-bit or 10-bit 4:2:0 frame, which is all a phone sends.
fn usable(frame: &Video) -> Result<(), ff::Error> {
    let known = [Pixel::NV12, Pixel::YUV420P, Pixel::YUVJ420P, Pixel::P010LE, Pixel::YUV420P10LE];
    if known.contains(&frame.format()) && frame.width() >= 16 && frame.height() >= 16 {
        Ok(())
    } else {
        Err(ff::Error::InvalidData)
    }
}

/// Reused between pictures.
fn scratch(frame: &mut Option<Video>, format: Pixel, w: u32, h: u32) -> &mut Video {
    if !frame.as_ref().is_some_and(|f| (f.format(), f.width(), f.height()) == (format, w, h)) {
        *frame = Some(Video::new(format, w, h));
    }
    frame.get_or_insert_with(Video::empty)
}

/// Draws a part of a frame upright into NV12 planes.
#[derive(Default)]
struct Painter {
    scaler: Scaler,
    scaled: Option<Video>,
}

impl Painter {
    /// `part` and `place` come from [`layout`].
    fn draw(
        &mut self,
        shot: &Shot,
        part: Rect,
        place: Rect,
        (y, uv): (&mut [u8], &mut [u8]),
        stride: usize,
    ) -> Result<(), ff::Error> {
        let Shot { frame, rotation, mirror, .. } = shot;
        let (w, h) = if rotation % 2 == 1 { (place.h, place.w) } else { (place.w, place.h) };
        let limited = frame.color_range() != ff::color::Range::JPEG
            && !matches!(frame.color_space(), ff::color::Space::BT470BG | ff::color::Space::SMPTE170M);
        let (from, part) = if frame.format() == Pixel::NV12 && (part.w, part.h) == (w, h) && limited {
            (frame, part)
        } else {
            let scaled = scratch(&mut self.scaled, Pixel::NV12, w, h);
            self.scaler.run(frame, part, scaled)?;
            (&*scaled, Rect { x: 0, y: 0, w, h })
        };
        let (w, h) = (w as usize, h as usize);
        let at = place.y as usize * stride + place.x as usize;
        let src = &from.data(0)[offset(from, 0, part.x, part.y)..];
        turn::<1>(src, from.stride(0), (w, h), *rotation, *mirror, &mut y[at..], stride);
        let at = (place.y / 2) as usize * stride + place.x as usize;
        let src = &from.data(1)[offset(from, 1, part.x, part.y)..];
        turn::<2>(src, from.stride(1), (w / 2, h / 2), *rotation, *mirror, &mut uv[at..], stride);
        Ok(())
    }
}

/// Size of a cropped picture without scaling, and the crop that gives just
/// these pixels. Scales only what has more than `max` pixels.
fn native(upright: (u32, u32), crop: Crop, max: u32) -> ((u32, u32), Crop) {
    let (uw, uh) = (upright.0 as f64, upright.1 as f64);
    let (w, h) = (crop.w * uw, crop.h * uh);
    let scale = (max as f64 / (w * h)).sqrt().min(1.);
    let (w, h) = (even(w * scale, upright.0), even(h * scale, upright.1));
    let (cw, ch) = ((w as f64 / scale / uw).min(1.), (h as f64 / scale / uh).min(1.));
    ((w, h), Crop { x: crop.x.min(1. - cw), y: crop.y.min(1. - ch), w: cw, h: ch })
}

/// Sprites on NV12 planes, only inside `place`. Their pixels have even places and sizes, because of the colour.
fn stamp(y: &mut [u8], uv: &mut [u8], stride: usize, place: Rect, sprites: &[Sprite]) {
    let (pw, ph) = (place.w as f64, place.h as f64);
    for s in sprites {
        if s.columns == 0 || ![s.x, s.y, s.cell].iter().all(|v| v.is_finite()) {
            continue;
        }
        let size = ((s.cell * ph / 2.).round() as i64).clamp(1, 40) * 2;
        let (columns, rows) = (s.columns as i64, (s.cells.len() / s.columns) as i64);
        let left = ((s.x.clamp(-1., 2.) * pw) as i64 - columns * size / 2) & !1;
        let top = ((s.y.clamp(-1., 2.) * ph) as i64 - rows * size) & !1;
        for (i, cell) in s.cells.iter().enumerate() {
            let Some([r, g, b]) = cell else { continue };
            let (x, at) = (left + i as i64 % columns * size, top + i as i64 / columns * size);
            if x < 0 || at < 0 || x + size > place.w as i64 || at + size > place.h as i64 {
                continue;
            }
            let [light, cb, cr] = to_yuv([*r, *g, *b].map(f32::from));
            let (x, at, size) = (x as usize + place.x as usize, at as usize + place.y as usize, size as usize);
            for row in at..at + size {
                y[row * stride + x..][..size].fill(light);
            }
            for row in at / 2..(at + size) / 2 {
                uv[row * stride + x..][..size].as_chunks_mut::<2>().0.fill([cb, cr]);
            }
        }
    }
}

/// The picture in its own size, for OBS.
#[derive(Default)]
pub struct Native(Painter);

impl Native {
    pub fn draw(
        &mut self,
        shot: &Shot,
        crop: Crop,
        sprites: &[Sprite],
        writer: &mut lenny_frames::Writer,
    ) -> Result<(u32, u32), ff::Error> {
        let Shot { frame, rotation, mirror, at } = shot;
        usable(frame)?;
        let (size, crop) = native(shot.upright(), crop, lenny_frames::MAX_PIXELS);
        let (part, place) = layout((frame.width(), frame.height()), *rotation, *mirror, crop, size, Fit::Fill);
        let time = lenny_frames::now().saturating_sub(at.elapsed().as_nanos() as u64);
        writer.write(size, time, |y, uv| {
            let stride = size.0 as usize;
            self.0.draw(shot, part, place, (&mut *y, &mut *uv), stride)?;
            stamp(y, uv, stride, place, sprites);
            Ok::<(), ff::Error>(())
        })?;
        Ok(size)
    }
}

/// What the system camera shows. The size never changes.
pub struct Canvas {
    w: u32,
    h: u32,
    y: Vec<u8>,
    uv: Vec<u8>,
    place: Option<Rect>,
    painter: Painter,
}

impl Canvas {
    /// Even sizes only.
    pub fn new(w: u32, h: u32) -> Self {
        let n = (w * h) as usize;
        let (y, uv) = (vec![16; n], vec![128; n / 2]);
        Self { w, h, y, uv, place: None, painter: Painter::default() }
    }

    pub fn frame(&self) -> Frame<'_> {
        let stride = self.w as usize;
        Frame { y: &self.y, y_stride: stride, uv: &self.uv, uv_stride: stride }
    }

    pub fn draw(&mut self, shot: &Shot, crop: Crop, fit: Fit, sprites: &[Sprite]) -> Result<(), ff::Error> {
        let Shot { frame, rotation, mirror, .. } = shot;
        usable(frame)?;
        let size = (frame.width(), frame.height());
        let (part, place) = layout(size, *rotation, *mirror, crop, (self.w, self.h), fit);
        if self.place != Some(place) {
            self.y.fill(16);
            self.uv.fill(128);
            self.place = Some(place);
        }
        self.painter.draw(shot, part, place, (&mut self.y, &mut self.uv), self.w as usize)?;
        stamp(&mut self.y, &mut self.uv, self.w as usize, place, sprites);
        Ok(())
    }

    /// The same picture for OBS.
    pub fn write(&self, writer: &mut lenny_frames::Writer) -> Result<(), ff::Error> {
        writer.write((self.w, self.h), lenny_frames::now(), |y, uv| {
            y.copy_from_slice(&self.y);
            uv.copy_from_slice(&self.uv);
            Ok(())
        })
    }

    /// The Lenny mark on a dark ground with a short text. With a step the sleeping cat, in place of the mark.
    pub fn draw_card(&mut self, text: Text, cat: Option<usize>) {
        let ground = if cat.is_some() { PANEL } else { GROUND };
        self.place = None;
        let (w, h) = (self.w as f32, self.h as f32);
        let unit = w.min(h);
        // The mark is 46 units wide, as in the app icon.
        let (scale, middle) = (unit * 0.2 / 46., (w / 2., h * 0.44));
        let text_scale = unit / 1080.;
        let text_top = h * 0.44 + unit * 0.17;
        let colour = |px: f32, py: f32| {
            let (x, y) = ((px - middle.0) / scale, (py - middle.1) / scale);
            let mix = |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
            // Half a pixel of blur on each side makes smooth edges.
            let cover = |distance: f32| (0.5 - distance * scale).clamp(0., 1.);
            let (white, blue) = mark(x, y);
            let c = mix(ground, WHITE, cover(white));
            let c = if cat.is_some() { ground } else { mix(c, BLUE, cover(blue)) };
            let light = text.at((px - w / 2.) / text_scale, (py - text_top) / text_scale);
            mix(c, MUTED, light)
        };
        let [y, cb, cr] = to_yuv(ground);
        self.y.fill(y);
        self.uv.as_chunks_mut::<2>().0.fill([cb, cr]);
        let stride = self.w as usize;
        let half_mark = unit * 0.1 + 2.;
        let half_text = Text::SIZE.0 as f32 / 2. * text_scale;
        let text_bottom = text_top + Text::SIZE.1 as f32 * text_scale;
        // Only where something is. In blocks of 2 x 2, which share a colour.
        for (left, right, top, bottom) in [
            (middle.0 - half_mark, middle.0 + half_mark, middle.1 - half_mark, middle.1 + half_mark),
            (middle.0 - half_text, middle.0 + half_text, text_top, text_bottom),
        ] {
            for y in (top as usize & !1..(bottom as usize).min(self.h as usize)).step_by(2) {
                for x in (left as usize & !1..(right as usize).min(stride)).step_by(2) {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let light = to_yuv(colour((x + dx) as f32 + 0.5, (y + dy) as f32 + 0.5))[0];
                        self.y[(y + dy) * stride + x + dx] = light;
                    }
                    let [_, cb, cr] = to_yuv(colour(x as f32 + 1., y as f32 + 1.));
                    self.uv[y / 2 * stride + x..][..2].copy_from_slice(&[cb, cr]);
                }
            }
        }
        if let Some(step) = cat {
            self.draw_cat(step, (unit / 108.) as usize & !1, (middle.1 + unit * 0.1) as usize & !1);
        }
    }

    /// The cat of the phone app (`Cat.kt`), asleep on the line `floor`. One of its pixels is `cell` wide, which is even.
    fn draw_cat(&mut self, step: usize, cell: usize, floor: usize) {
        const ART: &str = include_str!("../assets/cat-sleep.txt");
        const COLUMNS: usize = 43;
        const ROWS: usize = 28;
        const ZED: [&str; 4] = ["LLLL", "..L.", ".L..", "LLLL"];
        let cell = cell.max(2);
        let (Some(top), left) =
            (floor.checked_sub(ROWS * cell), (self.w as usize / 2).saturating_sub(COLUMNS * cell / 2) & !1)
        else {
            return;
        };
        let mut dot = |x: usize, y: isize, c: char| {
            let y = top as isize + y * cell as isize;
            if let (Some(rgb), Ok(y)) = (fur(c), usize::try_from(y)) {
                self.fill(left + x * cell, y, cell, to_yuv(rgb));
            }
        };
        // The upper half sinks and rises, in 4 seconds.
        let low = isize::from(step % 16 < 8);
        for (y, row) in ART.lines().enumerate().skip(13) {
            row.chars().enumerate().for_each(|(x, c)| dot(x, y as isize, c));
        }
        for (y, row) in ART.lines().enumerate().take(13) {
            row.chars().enumerate().for_each(|(x, c)| dot(x, y as isize + low, c));
        }
        for start in [0, 8] {
            let s = ((step + start) % 16) as f32 / 16.;
            if s < 0.85 {
                let (x, y) = (22. + (3. * (6. * s).sin()).round() + (6. * s).round(), -1 - (12. * s).round() as isize);
                for (dy, row) in ZED.iter().enumerate() {
                    row.chars().enumerate().for_each(|(dx, c)| dot(x as usize + dx, y + dy as isize, c));
                }
            }
        }
    }

    /// A square. Even place and size, because of the colour.
    fn fill(&mut self, x: usize, y: usize, size: usize, [light, cb, cr]: [u8; 3]) {
        let stride = self.w as usize;
        if x + size > stride || y + size > self.h as usize {
            return;
        }
        for row in y..y + size {
            self.y[row * stride + x..][..size].fill(light);
        }
        for row in y / 2..(y + size) / 2 {
            self.uv[row * stride + x..][..size].as_chunks_mut::<2>().0.fill([cb, cr]);
        }
    }
}

// `page`, `text`, `muted` and `accent` of Design.kt.
const GROUND: [f32; 3] = [11., 12., 15.];
/// `panel` of the dark theme: the black cat needs a lighter ground.
const PANEL: [f32; 3] = [43., 45., 49.];
const WHITE: [f32; 3] = [243., 245., 248.];
const MUTED: [f32; 3] = [142., 149., 162.];
const BLUE: [f32; 3] = [59., 130., 246.];

/// The colours of `Cat.kt`. `None`: nothing is there.
fn fur(c: char) -> Option<[f32; 3]> {
    Some(match c {
        'K' => [0., 0., 0.],
        'D' => [20., 21., 24.],
        'B' => [39., 39., 41.],
        'M' => [54., 54., 57.],
        'G' => [76., 76., 79.],
        'L' => MUTED,
        _ => return None,
    })
}

/// Distances to the white and the blue part of the mark. The middle is 0, 0.
fn mark(x: f32, y: f32) -> (f32, f32) {
    const HALF: f32 = 23.;
    const LINE: f32 = 3.034;
    // Two bars that meet in the corner at -HALF, -HALF.
    let corner = |x: f32, y: f32, len: f32| {
        let bar =
            |x: f32, y: f32| ((x + HALF - len / 2.).abs() - len / 2.).max((y + HALF - LINE / 2.).abs() - LINE / 2.);
        bar(x, y).min(bar(y, x))
    };
    let white = corner(x, y, 13.4).min(corner(-x, y, 13.4)).min(corner(-x, -y, 13.4));
    let ring = (x.hypot(y) - 12.82).abs() - LINE / 2.;
    (white, corner(x, -y, 23.).min(ring))
}

/// BT.709, limited range.
fn to_yuv([r, g, b]: [f32; 3]) -> [u8; 3] {
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let part = |v: f32| (128. + v * 224. / 255.).round() as u8;
    [(16. + y * 219. / 255.).round() as u8, part((b - y) / 1.8556), part((r - y) / 1.5748)]
}

/// Lines of `assets/text.gray`: Inter Medium 40 px, one byte of light per pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    Waiting,
    NoPicture,
    Rest,
}

impl Text {
    const SIZE: (usize, usize) = (640, 56);

    /// Smoothed light at a place, 0 to 1. 0, 0 is the middle of the top.
    fn at(self, x: f32, y: f32) -> f32 {
        const LINES: &[u8] = include_bytes!("../assets/text.gray");
        let (w, h) = Self::SIZE;
        let (x, y) = (x + w as f32 / 2. - 0.5, y - 0.5);
        if x < 0. || y < 0. || x >= (w - 1) as f32 || y >= (h - 1) as f32 {
            return 0.;
        }
        let (ix, iy, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
        let light = |dx, dy| LINES[(self as usize * h + iy + dy) * w + ix + dx] as f32 / 255.;
        let row = |dy| light(0, dy) * (1. - fx) + light(1, dy) * fx;
        row(0) * (1. - fy) + row(1) * fy
    }
}

/// Makes pictures for the window of Lenny.
#[derive(Default)]
pub struct Preview {
    scaler: Scaler,
    scaled: Option<Video>,
    count: u64,
}

impl Preview {
    pub fn draw(&mut self, shot: &Shot, max: (u32, u32)) -> Result<Picture, ff::Error> {
        let Shot { frame, rotation, mirror, .. } = shot;
        usable(frame)?;
        let (uw, uh) = shot.upright();
        // Never larger than the picture: the GPU does that for free.
        let scale = (max.0 as f64 / uw as f64).min(max.1 as f64 / uh as f64).min(1.);
        let size = |v: u32| ((v as f64 * scale).round() as u32).max(1);
        let (tw, th) = (size(uw), size(uh));
        let (w, h) = if rotation % 2 == 1 { (th, tw) } else { (tw, th) };
        let scaled = scratch(&mut self.scaled, Pixel::BGRA, w, h);
        let whole = Rect { x: 0, y: 0, w: frame.width(), h: frame.height() };
        self.scaler.fast = true;
        self.scaler.run(frame, whole, scaled)?;
        let mut bgra = crate::take_bgra((tw * th * 4) as usize);
        let size = (w as usize, h as usize);
        turn::<4>(scaled.data(0), scaled.stride(0), size, *rotation, *mirror, &mut bgra, tw as usize * 4);
        self.count += 1;
        Ok(Picture { w: tw, h: th, bgra, n: self.count })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: Crop = Crop { x: 0., y: 0., w: 1., h: 1. };
    const HD: (u32, u32) = (1920, 1080);

    fn rect(x: u32, y: u32, w: u32, h: u32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn bars_and_fill() {
        let on = |rotation, fit| layout(HD, rotation, false, WHOLE, HD, fit);
        assert_eq!(on(0, Fit::Bars), (rect(0, 0, 1920, 1080), rect(0, 0, 1920, 1080)));
        // Upright: the whole picture in the middle, with bars left and right.
        assert_eq!(on(1, Fit::Bars), (rect(0, 0, 1920, 1080), rect(656, 0, 608, 1080)));
        // Fill keeps the middle third of it.
        assert_eq!(on(1, Fit::Fill), (rect(656, 0, 608, 1080), rect(0, 0, 1920, 1080)));
        let (part, place) = layout((640, 480), 0, false, WHOLE, HD, Fit::Bars);
        assert_eq!((part, place), (rect(0, 0, 640, 480), rect(240, 0, 1440, 1080)));
    }

    #[test]
    fn crop_follows_the_upright_picture() {
        // The top left quarter of what the user sees.
        let quarter = Crop { x: 0., y: 0., w: 0.5, h: 0.5 };
        let part = |rotation, mirror| layout(HD, rotation, mirror, quarter, HD, Fit::Bars).0;
        assert_eq!(part(0, false), rect(0, 0, 960, 540));
        assert_eq!(part(0, true), rect(960, 0, 960, 540));
        assert_eq!(part(1, false), rect(0, 540, 960, 540));
        assert_eq!(part(1, true), rect(0, 0, 960, 540));
        assert_eq!(part(2, false), rect(960, 540, 960, 540));
        assert_eq!(part(3, false), rect(960, 0, 960, 540));
    }

    #[test]
    fn native_is_upright_and_only_scales_giants() {
        let max = lenny_frames::MAX_PIXELS;
        assert_eq!(native((1080, 1920), WHOLE, max), ((1080, 1920), WHOLE));
        assert_eq!(native((8192, 4320), WHOLE, max).0, (4096, 2160));
        for (step, rotation) in (0..200).zip((0..4).cycle()) {
            let at = step as f64 / 200.;
            let crop = Crop { x: 1. - 0.9 + at * 0.1, y: at * 0.3, w: 0.9 - at * 0.1, h: 0.7 - at * 0.3 };
            let upright = if rotation % 2 == 1 { (HD.1, HD.0) } else { HD };
            let (size, crop) = native(upright, crop, max);
            let (part, place) = layout(HD, rotation, step % 3 == 0, crop, size, Fit::Fill);
            let upright = if rotation % 2 == 1 { (part.h, part.w) } else { (part.w, part.h) };
            assert_eq!((upright, place), (size, rect(0, 0, size.0, size.1)), "no scaling");
        }
    }

    #[test]
    fn every_layout_is_even_and_inside() {
        for frame in [(16, 16), (1920, 1080), (1080, 1920), (3840, 2160), (639, 479)] {
            for out in [(160, 160), HD, (1080, 1920)] {
                for step in 0..200 {
                    let (rotation, mirror) = (step % 4, step % 3 == 0);
                    let at = step as f64 / 200.;
                    let crop = Crop { x: at * 0.9, y: 0.9 - at * 0.9, w: 0.1 + at * 0.1, h: 0.1 };
                    for fit in [Fit::Bars, Fit::Fill] {
                        let (p, o) = layout(frame, rotation as u8, mirror, crop, out, fit);
                        for v in [p.x, p.y, p.w, p.h, o.x, o.y, o.w, o.h] {
                            assert_eq!(v % 2, 0, "{frame:?} {out:?} {p:?} {o:?}");
                        }
                        assert!(p.w > 0 && p.h > 0 && p.x + p.w <= frame.0 && p.y + p.h <= frame.1);
                        assert!(o.w > 0 && o.h > 0 && o.x + o.w <= out.0 && o.y + o.h <= out.1);
                    }
                }
            }
        }
    }

    #[test]
    fn turns_clockwise_then_mirrors() {
        // 1 2 3
        // 4 5 6
        let src = [1, 2, 3, 0, 4, 5, 6, 0];
        let on = |rotation, mirror, w: usize| {
            let mut out = [0; 6];
            turn::<1>(&src, 4, (3, 2), rotation, mirror, &mut out, w);
            out
        };
        assert_eq!(on(0, false, 3), [1, 2, 3, 4, 5, 6]);
        assert_eq!(on(1, false, 2), [4, 1, 5, 2, 6, 3]);
        assert_eq!(on(2, false, 3), [6, 5, 4, 3, 2, 1]);
        assert_eq!(on(3, false, 2), [3, 6, 2, 5, 1, 4]);
        assert_eq!(on(0, true, 3), [3, 2, 1, 6, 5, 4]);
        assert_eq!(on(1, true, 2), [1, 4, 2, 5, 3, 6]);
        assert_eq!(on(2, true, 3), [4, 5, 6, 1, 2, 3]);
        assert_eq!(on(3, true, 2), [6, 3, 5, 2, 4, 1]);
    }

    #[test]
    fn large_turn_is_the_same_in_all_blocks() {
        let (w, h) = (100, 70);
        let src: Vec<u8> = (0..w * h * 2).map(|i| (i * 7 % 251) as u8).collect();
        let (mut a, mut b) = (vec![0; src.len()], vec![0; src.len()]);
        turn::<2>(&src, w * 2, (w, h), 1, false, &mut a, h * 2);
        turn::<2>(&a, h * 2, (h, w), 3, false, &mut b, w * 2);
        assert_eq!(src, b);
        assert_eq!(a[..2], src[(h - 1) * w * 2..][..2]);
    }

    #[test]
    fn card_has_a_blue_lower_left_corner() {
        let mut c = Canvas::new(1280, 720);
        c.draw_card(Text::Waiting, None);
        // The corner of the mark: 23 units of 720 * 0.2 / 46 px from its middle.
        let (left, bottom) = (640 - 72 + 3, 317 + 72 - 4);
        let blue = |x: usize, y: usize| c.uv[y / 2 * 1280 + x / 2 * 2];
        assert!(blue(left, bottom) > 180 && blue(left, 300) < 135);
        assert!(blue(640 + 72 - 3, bottom) < 135, "the lower right one is white");
        assert_eq!(c.y[0], 26, "dark, not black");
    }

    /// `CARD=<file>`: the card of a pause as a grey picture, to look at.
    #[test]
    fn card_picture() {
        let Some(file) = std::env::var_os("CARD") else { return };
        let mut c = Canvas::new(1280, 720);
        c.draw_card(Text::Rest, Some(3));
        std::fs::write(file, [b"P5 1280 720 255\n", &c.y[..]].concat()).unwrap();
    }

    #[test]
    fn the_cat_sleeps_on_every_size() {
        for (w, h) in [(160, 160), (640, 360), (1920, 1080), (1080, 1920), (3840, 2160)] {
            let mut c = Canvas::new(w, h);
            c.draw_card(Text::Rest, Some(0));
            let ground = c.y[0];
            assert_eq!(ground, to_yuv(PANEL)[0]);
            assert!(c.y.iter().filter(|y| **y == to_yuv([0.; 3])[0]).count() > 100, "{w}x{h}: no outline");
            let first = c.y.clone();
            c.draw_card(Text::Rest, Some(8));
            assert!(c.y != first, "it breathes");
            c.draw_card(Text::Rest, None);
            assert_eq!(c.y[0], to_yuv(GROUND)[0], "without the cat the mark");
        }
    }

    #[test]
    fn sprites_stay_in_the_picture() {
        let (w, h) = (640, 360);
        let place = rect(200, 0, 240, 360);
        for (x, at, cell) in [(0.5, 1., 0.02), (0., 0.5, 0.1), (1., 1.1, 0.05), (-9., 9., 9.), (f64::NAN, 0., 1.)] {
            let (mut y, mut uv) = (vec![16; w * h], vec![128; w * h / 2]);
            let sprite = Sprite { x, y: at, cell, columns: 5, cells: vec![Some([255, 0, 0]); 20] };
            stamp(&mut y, &mut uv, w, place, &[sprite]);
            let bars = |n: usize| !(200..440).contains(&(n % w));
            assert!(y.iter().enumerate().all(|(n, v)| *v == 16 || !bars(n)), "{x} {at} {cell}: over the bars");
            let red = y.iter().filter(|v| **v != 16).count();
            assert_eq!(red > 0, x.abs() <= 1., "{x} {at} {cell}: {red}");
            assert_eq!(uv.iter().filter(|v| **v != 128).count() * 2, red, "colour and light match");
        }
    }

    #[test]
    fn a_turned_frame_keeps_the_canvas_size() {
        let mut frame = Video::new(Pixel::YUV420P, 640, 360);
        for i in 0..3 {
            frame.data_mut(i).fill(if i == 0 { 200 } else { 128 });
        }
        let mut c = Canvas::new(1280, 720);
        for rotation in 0..4 {
            let shot = Shot { frame: frame.clone(), rotation, mirror: false, at: std::time::Instant::now() };
            c.draw(&shot, WHOLE, Fit::Bars, &[]).unwrap();
            assert_eq!((c.frame().y.len(), c.frame().uv.len()), (1280 * 720, 1280 * 360));
            assert!(c.y[360 * 1280 + 640].abs_diff(200) < 2);
            assert_eq!(c.y[360 * 1280 + 100], if rotation % 2 == 1 { 16 } else { c.y[360 * 1280 + 640] });

            let p = Preview::default().draw(&shot, (300, 300)).unwrap();
            assert_eq!((p.w, p.h), if rotation % 2 == 1 { (169, 300) } else { (300, 169) });
            assert_eq!(p.bgra.len(), (p.w * p.h * 4) as usize);
            assert_eq!(p.bgra[3], 255);
        }
    }
}
