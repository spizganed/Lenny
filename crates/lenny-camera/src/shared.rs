//! The memory between the app and the camera DLL on Windows.
//!
//! The DLL creates it in the Frame Server service, the app opens it. Three slots hold NV12 frames without gaps.
//! The app is the only writer of frames. Neither side trusts the content: all offsets are constants, and what the
//! memory says is only compared.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*, fence};

use crate::{Error, Format, Frame, frame};

/// COM class of the camera in the DLL.
pub const CLSID: u128 = 0xd5151381_a8c8_4da5_a0fe_bd1418ba5191;
/// Attribute of the virtual camera with the SID of the user that created it.
pub const OWNER: u128 = 0x92e741a0_337b_42a1_ade7_15d6e82672de;

/// Attribute of the virtual camera: 1 when upright formats come first.
pub const UPRIGHT: u128 = 0x3c1f0a5e_6d0b_4b7e_9a39_58c2f7d1e604;

const WIDE: usize = 4;
/// What the camera offers. Apps that do not choose take the first.
pub const FORMATS: [Format; 8] = [
    Format { w: 1920, h: 1080, fps: 30 },
    Format { w: 1920, h: 1080, fps: 60 },
    Format { w: 1280, h: 720, fps: 30 },
    Format { w: 1280, h: 720, fps: 60 },
    Format { w: 1080, h: 1920, fps: 30 },
    Format { w: 1080, h: 1920, fps: 60 },
    Format { w: 720, h: 1280, fps: 30 },
    Format { w: 720, h: 1280, fps: 60 },
];

/// [`FORMATS`] in the order for this camera.
pub fn formats(upright: bool) -> [Format; 8] {
    let mut all = FORMATS;
    if upright {
        all.rotate_left(WIDE);
    }
    all
}

const MAGIC: u32 = u32::from_le_bytes(*b"LNNY");
/// Change it with every change of the layout. It is also in the name, so an old DLL and a new app never meet.
const VERSION: u32 = 1;

const SLOTS: usize = 3;
const HEADER: usize = 4096;
const SLOT: usize = (1920usize * 1080 * 3 / 2).next_multiple_of(4096);
pub const SIZE: usize = HEADER + SLOTS * SLOT;

/// A sign of life, from the app in a frame or from the DLL, counts for this long.
const ALIVE_MS: u64 = 1000;

/// Name of the memory. `sid` keeps users apart.
pub fn name(sid: &str) -> String {
    format!("Global\\Lenny-camera-{VERSION}-{sid}")
}

/// All fields are atomic, because the other process writes at any time.
#[repr(C)]
struct Header {
    magic: AtomicU32,
    version: AtomicU32,
    /// Size of the picture that the camera app chose, see [`pack`].
    wanted: AtomicU32,
    _pad: u32,
    /// Number of finished frames. Frame `n` is in slot `n % SLOTS`.
    frames: AtomicU64,
    /// Time of the last sign of life of the DLL.
    reader: AtomicU64,
    slots: [Slot; SLOTS],
}

#[repr(C)]
struct Slot {
    /// Odd while the app writes the slot.
    sequence: AtomicU32,
    size: AtomicU32,
    time: AtomicU64,
}

const _: () = assert!(size_of::<Header>() <= HEADER);

/// `now` can be a little older than `sign`, because the other side works at the same time.
fn alive(sign: u64, now: u64) -> bool {
    now.abs_diff(sign) < ALIVE_MS
}

fn pack(w: u32, h: u32) -> u32 {
    w << 16 | h
}

/// Where a frame goes: the planes of a video buffer, whose rows may have gaps.
pub struct Target<'a> {
    pub y: &'a mut [u8],
    pub uv: &'a mut [u8],
    pub stride: usize,
}

/// View on the memory. All times are `GetTickCount64`, which both sides share.
pub struct Memory(*mut u8);

// SAFETY: a pointer to memory that all threads may use, with atomics for everything but the pictures.
unsafe impl Send for Memory {}
unsafe impl Sync for Memory {}

impl Memory {
    /// # Safety
    /// `at` points to [`SIZE`] writable bytes, on a page boundary, for as long as the value lives.
    pub unsafe fn new(at: *mut u8) -> Self {
        Self(at)
    }

    fn header(&self) -> &Header {
        // SAFETY: `new` promises the space, every bit pattern is valid, and the fields are atomic.
        unsafe { &*self.0.cast() }
    }

    fn picture(&self, slot: usize) -> *mut u8 {
        assert!(slot < SLOTS);
        // SAFETY: inside SIZE.
        unsafe { self.0.add(HEADER + slot * SLOT) }
    }

    fn valid(&self) -> bool {
        self.header().magic.load(Acquire) == MAGIC && self.header().version.load(Relaxed) == VERSION
    }

    /// DLL: an app opened the camera with this size.
    pub fn start(&self, w: u32, h: u32, now: u64) {
        let header = self.header();
        header.wanted.store(pack(w, h), Relaxed);
        header.version.store(VERSION, Relaxed);
        header.magic.store(MAGIC, Release);
        self.alive(now);
    }

    /// DLL: the camera is still open.
    pub fn alive(&self, now: u64) {
        self.header().reader.store(now, Relaxed);
    }

    /// DLL: number of the newest frame, if the app runs and writes this size.
    pub fn newest(&self, w: u32, h: u32, now: u64) -> Option<u64> {
        let n = self.header().frames.load(Acquire);
        let slot = &self.header().slots[(n % SLOTS as u64) as usize];
        let fresh = alive(slot.time.load(Relaxed), now);
        (self.valid() && n != 0 && slot.size.load(Relaxed) == pack(w, h) && fresh).then_some(n)
    }

    /// DLL: copies frame `n`. False if the app wrote the slot meanwhile; then the target holds parts of two frames.
    pub fn read(&self, n: u64, w: u32, h: u32, target: Target) -> bool {
        let (rows, w) = (h as usize, w as usize);
        let Target { y, uv, stride } = target;
        let fits = |plane: &[u8], rows: usize| plane.len() >= stride * (rows - 1) + w;
        if w * rows * 3 / 2 > SLOT || stride < w || !fits(y, rows) || !fits(uv, rows / 2) {
            return false;
        }
        let index = (n % SLOTS as u64) as usize;
        let slot = &self.header().slots[index];
        let sequence = slot.sequence.load(Acquire);
        if !sequence.is_multiple_of(2) || slot.size.load(Relaxed) != pack(w as u32, h) {
            return false;
        }
        for (plane, rows, skipped) in [(y, rows, 0), (uv, rows / 2, rows)] {
            for (i, row) in plane.chunks_mut(stride).take(rows).enumerate() {
                let row = &mut row[..w];
                // SAFETY: the check at the top keeps all rows inside the slot. The app may write at the same time;
                // bytes have no invalid values, and the sequence tells.
                unsafe { self.picture(index).add((skipped + i) * w).copy_to_nonoverlapping(row.as_mut_ptr(), w) };
            }
        }
        fence(Acquire);
        slot.sequence.load(Relaxed) == sequence
    }

    /// App: an app has the camera open.
    pub fn in_use(&self, now: u64) -> bool {
        self.valid() && alive(self.header().reader.load(Relaxed), now)
    }

    /// App: writes the next frame, in the size that the camera app chose.
    pub fn write(&self, frame: &Frame, format: Format, now: u64) -> Result<(), Error> {
        frame.check(format.w, format.h)?;
        let header = self.header();
        let wanted = header.wanted.load(Relaxed);
        // The DLL makes the header valid. Another version or garbage: write nothing.
        let Some(to) = FORMATS.iter().find(|f| pack(f.w, f.h) == wanted).filter(|_| self.valid()) else {
            return Ok(());
        };
        let n = header.frames.load(Relaxed).wrapping_add(1);
        let index = (n % SLOTS as u64) as usize;
        let slot = &header.slots[index];
        // Already odd if an earlier Lenny crashed here.
        let sequence = slot.sequence.load(Relaxed) | 1;
        slot.sequence.store(sequence, Relaxed);
        fence(Release);
        let luma = (to.w * to.h) as usize;
        // SAFETY: inside the slot, because every size in FORMATS fits. Only this process writes pictures.
        let (y, uv) = unsafe {
            let at = self.picture(index);
            (std::slice::from_raw_parts_mut(at, luma), std::slice::from_raw_parts_mut(at.add(luma), luma / 2))
        };
        frame::fit(frame, (format.w, format.h), (to.w, to.h), y, uv);
        slot.size.store(wanted, Relaxed);
        slot.time.store(now, Relaxed);
        slot.sequence.store(sequence.wrapping_add(1), Release);
        header.frames.store(n, Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Format = Format { w: 1280, h: 720, fps: 30 };

    #[repr(align(4096))]
    #[derive(Clone)]
    struct Page(#[allow(dead_code)] [u8; 4096]);

    /// The memory, with the camera open in 720p at time 5000.
    fn memory() -> (Vec<Page>, Memory) {
        let mut pages = vec![Page([0; 4096]); SIZE / 4096];
        // SAFETY: the pages live as long as the view.
        let memory = unsafe { Memory::new(pages.as_mut_ptr().cast()) };
        memory.start(HD.w, HD.h, 5000);
        (pages, memory)
    }

    fn write(memory: &Memory, value: u8, now: u64) {
        let (y, uv) = (vec![value; 1280 * 720], vec![value; 1280 * 360]);
        memory.write(&Frame { y: &y, y_stride: 1280, uv: &uv, uv_stride: 1280 }, HD, now).unwrap();
    }

    /// Reads into rows with gaps and gives the pixels back.
    fn read(memory: &Memory, n: u64, w: u32, h: u32) -> Option<Vec<u8>> {
        let stride = w as usize + 64;
        let (mut y, mut uv) = (vec![7; stride * h as usize], vec![7; stride * h as usize / 2]);
        let whole = memory.read(n, w, h, Target { y: &mut y, uv: &mut uv, stride });
        whole.then(|| {
            assert!(y.chunks(stride).chain(uv.chunks(stride)).all(|row| row[w as usize..].iter().all(|&v| v == 7)));
            y.chunks(stride).chain(uv.chunks(stride)).flat_map(|row| row[..w as usize].to_vec()).collect()
        })
    }

    #[test]
    fn frames_arrive_in_order() {
        let (_pages, memory) = memory();
        assert_eq!(memory.newest(1280, 720, 5000), None);
        for n in 1..=7 {
            write(&memory, n * 10, 5000);
            assert_eq!(memory.newest(1280, 720, 5100), Some(n.into()));
            let picture = read(&memory, n.into(), 1280, 720).unwrap();
            assert!(picture.len() == 1280 * 720 * 3 / 2 && picture.iter().all(|&v| v == n * 10));
        }
    }

    #[test]
    fn a_silent_app_or_dll_counts_as_gone() {
        let (_pages, memory) = memory();
        write(&memory, 1, 5000);
        assert!(memory.newest(1280, 720, 5999).is_some());
        assert!(memory.newest(1280, 720, 6000).is_none());
        assert!(memory.newest(1280, 720, 4990).is_some());
        assert!(memory.newest(1280, 720, 4000).is_none(), "a time in the future is garbage");
        assert!(memory.in_use(5999));
        assert!(!memory.in_use(6000));
        memory.alive(6500);
        assert!(memory.in_use(7000));
    }

    #[test]
    fn torn_frames_are_refused() {
        let (_pages, memory) = memory();
        write(&memory, 1, 5000);
        let sequence = &memory.header().slots[1].sequence;
        assert_eq!(sequence.load(Relaxed), 2);
        sequence.store(3, Relaxed);
        assert!(read(&memory, 1, 1280, 720).is_none());
        // The writer died there. The next one that takes the slot repairs it.
        for value in 2..=4 {
            write(&memory, value, 5000);
        }
        assert_eq!(sequence.load(Relaxed), 4);
        assert!(read(&memory, 4, 1280, 720).unwrap().iter().all(|&v| v == 4));
    }

    #[test]
    fn a_fast_writer_never_gives_a_mixed_frame() {
        let (_pages, memory) = memory();
        std::thread::scope(|scope| {
            scope.spawn(|| (0..120u8).for_each(|value| write(&memory, value, 5000)));
            let mut whole = 0;
            while memory.newest(1280, 720, 5000).unwrap_or(0) < 120 {
                let n = memory.newest(1280, 720, 5000).unwrap_or(0);
                if let Some(picture) = read(&memory, n, 1280, 720).filter(|_| n != 0) {
                    assert!(picture.iter().all(|&v| v == picture[0]));
                    whole += 1;
                }
            }
            assert!(whole > 0);
        });
    }

    #[test]
    fn a_corrupt_header_is_harmless() {
        let (_pages, memory) = memory();
        write(&memory, 1, 5000);
        let header = memory.header();
        header.frames.store(u64::MAX, Relaxed);
        assert!(memory.newest(1280, 720, 5000).is_none(), "that slot is empty");
        write(&memory, 2, 5000);
        assert!(memory.newest(1280, 720, 5000).is_none(), "the count starts again at 0");
        write(&memory, 3, 5000);
        assert_eq!(memory.newest(1280, 720, 5000), Some(1));

        header.wanted.store(pack(65535, 65535), Relaxed);
        write(&memory, 4, 5000);
        assert_eq!(header.frames.load(Relaxed), 1, "no frame for a size that is not on the list");

        for field in [&header.version, &header.magic] {
            memory.start(1280, 720, 5000);
            assert!(memory.newest(1280, 720, 5000).is_some());
            field.store(99, Relaxed);
            assert!(memory.newest(1280, 720, 5000).is_none());
            assert!(!memory.in_use(5000));
            write(&memory, 5, 5000);
            assert_eq!(header.frames.load(Relaxed), 1);
        }
    }

    #[test]
    fn another_size_is_not_read_and_the_next_frame_has_it() {
        let (_pages, memory) = memory();
        write(&memory, 1, 5000);
        memory.start(1920, 1080, 5000);
        assert!(memory.newest(1920, 1080, 5000).is_none());
        assert!(read(&memory, 1, 1920, 1080).is_none());
        write(&memory, 50, 5000);
        assert_eq!(memory.newest(1920, 1080, 5000), Some(2));
        assert!(read(&memory, 2, 1920, 1080).unwrap().iter().all(|&v| v == 50));
        assert!(read(&memory, 2, 8192, 8192).is_none(), "larger than a slot");
    }

    #[test]
    fn a_short_target_is_refused() {
        let (_pages, memory) = memory();
        write(&memory, 1, 5000);
        let (mut y, mut uv) = (vec![0; 1280 * 720], vec![0; 1280 * 360]);
        assert!(!memory.read(1, 1280, 720, Target { y: &mut y, uv: &mut uv, stride: 1000 }));
        assert!(!memory.read(1, 1280, 720, Target { y: &mut y[..1280 * 719 + 5], uv: &mut uv, stride: 1280 }));
        assert!(!memory.read(1, 1280, 720, Target { y: &mut y[..1280 * 700], uv: &mut uv, stride: 1280 }));
    }
}
