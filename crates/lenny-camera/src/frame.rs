//! Copies, scales and converts NV12 pictures.

use crate::{Error, Frame};

impl Frame<'_> {
    /// Every function below may index the planes after this check.
    pub(crate) fn check(&self, w: u32, h: u32) -> Result<(), Error> {
        let (w, h) = (w as usize, h as usize);
        let fits = |plane: &[u8], stride: usize, rows: usize| {
            stride >= w && stride.checked_mul(rows - 1).and_then(|n| n.checked_add(w)).is_some_and(|n| plane.len() >= n)
        };
        if fits(self.y, self.y_stride, h) && fits(self.uv, self.uv_stride, h / 2) {
            Ok(())
        } else {
            Err(Error::Failed(format!("The picture is smaller than {w}x{h}")))
        }
    }
}

/// The largest size of the shape `from` in `to`. A row or two of difference does not count.
fn inside(from: (u32, u32), to: (u32, u32)) -> (usize, usize) {
    let (fw, fh, tw, th) = (u64::from(from.0), u64::from(from.1), u64::from(to.0), u64::from(to.1));
    let (w, h) = if fw * th > fh * tw { (tw, tw * fh / fw) } else { (th * fw / fh, th) };
    let near = |a: u64, b: u64| if a + 4 > b { b } else { (a & !1).max(2) };
    (near(w, tw) as usize, near(h, th) as usize)
}

/// Copies the frame of size `from` into NV12 planes of size `to` without gaps between the rows. Another shape gets
/// black bars.
pub(crate) fn fit(frame: &Frame, from: (u32, u32), to: (u32, u32), y: &mut [u8], uv: &mut [u8]) {
    let (w, h) = (from.0 as usize, from.1 as usize);
    let (tw, th) = (to.0 as usize, to.1 as usize);
    let (iw, ih) = inside(from, to);
    if (iw, ih) != (tw, th) {
        y.fill(16);
        uv.fill(128);
    }
    // Even, for the colours.
    let (left, top) = ((tw - iw) / 4 * 2, (th - ih) / 4 * 2);
    let (y, uv) = (&mut y[top * tw + left..], &mut uv[top / 2 * tw + left..]);
    if (w, h) == (iw, ih) {
        for (src, stride, dst, rows) in [(frame.y, frame.y_stride, y, h), (frame.uv, frame.uv_stride, uv, h / 2)] {
            for (src, dst) in src.chunks(stride).zip(dst.chunks_mut(tw)).take(rows) {
                dst[..w].copy_from_slice(&src[..w]);
            }
        }
    } else {
        scale::<1>(frame.y, frame.y_stride, (w, h), y, tw, (iw, ih));
        scale::<2>(frame.uv, frame.uv_stride, (w / 2, h / 2), uv, tw, (iw / 2, ih / 2));
    }
}

/// Bilinear, for `N` bytes per pixel.
fn scale<const N: usize>(
    src: &[u8],
    stride: usize,
    (w, h): (usize, usize),
    dst: &mut [u8],
    dst_stride: usize,
    (tw, th): (usize, usize),
) {
    // The source position of the middle of a pixel, in 1/256 pixel.
    let at = |i: usize, from: usize, to: usize| {
        let p = (((2 * i + 1) * from * 128) / to).saturating_sub(128);
        (p / 256, (p / 256 + 1).min(from - 1), p % 256)
    };
    for (ty, row) in dst.chunks_mut(dst_stride).take(th).enumerate() {
        let (y0, y1, fy) = at(ty, h, th);
        let (top, bottom) = (&src[y0 * stride..][..w * N], &src[y1 * stride..][..w * N]);
        for (tx, out) in row[..tw * N].as_chunks_mut::<N>().0.iter_mut().enumerate() {
            let (x0, x1, fx) = at(tx, w, tw);
            for (c, out) in out.iter_mut().enumerate() {
                let mix = |row: &[u8]| row[x0 * N + c] as usize * (256 - fx) + row[x1 * N + c] as usize * fx;
                *out = ((mix(top) * (256 - fy) + mix(bottom) * fy + (1 << 15)) >> 16) as u8;
            }
        }
    }
}

/// NV12 to YUYV. Two rows share one row of colour.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn yuyv(frame: &Frame, w: u32, out: &mut [u8]) {
    let w = w as usize;
    for (i, out) in out.chunks_exact_mut(w * 2).enumerate() {
        let y = &frame.y[i * frame.y_stride..][..w];
        let uv = &frame.uv[i / 2 * frame.uv_stride..][..w];
        let (out, y, uv) = (out.as_chunks_mut().0, y.as_chunks().0, uv.as_chunks().0);
        for ((out, &[y0, y1]), &[u, v]) in out.iter_mut().zip(y).zip(uv) {
            *out = [y0, u, y1, v];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_finds_short_planes() {
        let (y, uv) = ([0; 6 * 3 + 4], [0; 6 + 4]);
        let frame = |y, y_stride, uv, uv_stride| Frame { y, y_stride, uv, uv_stride }.check(4, 4);
        assert!(frame(&y, 6, &uv, 6).is_ok());
        assert!(frame(&y[1..], 6, &uv, 6).is_err());
        assert!(frame(&y, 6, &uv[1..], 6).is_err());
        assert!(frame(&y, 3, &uv, 6).is_err());
        assert!(frame(&y, usize::MAX, &uv, 6).is_err());
    }

    #[test]
    fn fit_drops_the_padding() {
        let frame = Frame { y: &[1, 2, 9, 3, 4], y_stride: 3, uv: &[5, 6, 9], uv_stride: 3 };
        let (mut y, mut uv) = ([0; 4], [0; 2]);
        fit(&frame, (2, 2), (2, 2), &mut y, &mut uv);
        assert_eq!((y, uv), ([1, 2, 3, 4], [5, 6]));
    }

    #[test]
    fn scaling_keeps_flat_areas_and_channels() {
        let (sy, suv) = (vec![100; 48 * 26], [40u8, 200].repeat(24 * 13));
        let frame = Frame { y: &sy, y_stride: 48, uv: &suv, uv_stride: 48 };
        for (w, h) in [(24, 14), (72, 40), (2, 2)] {
            let (mut y, mut uv) = (vec![0; w * h], vec![0; w * h / 2]);
            fit(&frame, (48, 26), (w as u32, h as u32), &mut y, &mut uv);
            assert!(y.iter().all(|&v| v == 100));
            assert!(uv.chunks(2).all(|v| v == [40, 200]));
        }
    }

    #[test]
    fn another_shape_gets_bars() {
        let frame = Frame { y: &[200; 32 * 18], y_stride: 32, uv: &[90; 32 * 9], uv_stride: 32 };
        // Smaller, and in the same size: two ways through the code.
        for (w, h, bar) in [(16, 32, 11), (32, 64, 22)] {
            let (mut y, mut uv) = (vec![0; w * h], vec![0; w * h / 2]);
            fit(&frame, (32, 18), (w as u32, h as u32), &mut y, &mut uv);
            let lit = |plane: &[u8], v| plane.chunks(w).map(|row| row.iter().all(|&p| p == v)).collect::<Vec<_>>();
            let rows = lit(&y, 200);
            assert_eq!(rows.iter().filter(|&&r| r).count(), 18 * w / 32 / 2 * 2, "{w}x{h}");
            assert!(rows.iter().position(|&r| r).is_some_and(|at| at.is_multiple_of(2) && at.abs_diff(bar) <= 1));
            assert_eq!(lit(&uv, 90).iter().filter(|&&r| r).count(), 18 * w / 32 / 2);
            assert!(y[..w].iter().all(|&v| v == 16) && uv[..w].iter().all(|&v| v == 128));
        }
        // 1366x768 is 16:9 for people.
        assert_eq!(inside((1920, 1080), (1366, 768)), (1366, 768));
        assert_eq!(inside((1080, 1920), (1920, 1080)), (606, 1080));
    }

    #[test]
    fn scaling_keeps_the_direction_of_a_ramp() {
        let sy: Vec<u8> = (0..8).flat_map(|_| (0..16).map(|x| x * 16)).collect();
        let frame = Frame { y: &sy, y_stride: 16, uv: &[128; 64], uv_stride: 16 };
        let (mut y, mut uv) = (vec![0; 8 * 4], vec![0; 8 * 2]);
        fit(&frame, (16, 8), (8, 4), &mut y, &mut uv);
        assert_eq!(y[..8], [8, 40, 72, 104, 136, 168, 200, 232]);
    }

    #[test]
    fn yuyv_shares_colour_between_two_rows() {
        let frame = Frame { y: &[1, 2, 3, 4], y_stride: 2, uv: &[7, 8], uv_stride: 2 };
        let mut out = [0; 8];
        yuyv(&frame, 2, &mut out);
        assert_eq!(out, [1, 7, 2, 8, 3, 7, 4, 8]);
    }
}
