//! The memory in which Lenny hands its picture to the OBS plugin.
//!
//! A [`Reader`] in OBS creates it. The [`Writer`] in Lenny only opens it, so without OBS there is nothing. Three slots
//! hold upright NV12 pictures (BT.709, limited range) without gaps, each in its own size. Neither side trusts the
//! content: all offsets are constants, and sizes are checked.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod platform;
#[cfg(test)]
mod tests;

use std::io;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*, fence};
use std::time::Duration;

use platform::Mapping;
/// Nanoseconds on a clock that all programs share. It is also the clock of OBS.
pub use platform::now;

/// The number changes with every change of the layout, so an old plugin and a new app never meet.
const NAME: &str = "Lenny-frames-1";
const SLOTS: usize = 3;
const HEADER: usize = 4096;
/// Larger pictures must be made smaller.
pub const MAX_PIXELS: u32 = 4096 * 2160;
/// A few rows more, for sizes that were rounded up.
const SLOT: usize = 4096 * 2176 * 3 / 2;
const SIZE: usize = HEADER + SLOTS * SLOT;

/// A picture or a sign of life counts for this long.
const ALIVE: Duration = Duration::from_secs(1);

/// `then` can be a little later than `now`, because the other side works at the same time.
pub fn fresh(then: u64, now: u64) -> bool {
    now.abs_diff(then) < ALIVE.as_nanos() as u64
}

/// All fields are atomic, because the other process writes at any time. Zeros are a valid start.
#[repr(C)]
struct Header {
    /// Number of the newest picture. Picture `n` is in slot `n % SLOTS`. Readers sleep on it.
    newest: AtomicU32,
    /// Time of the last sign of life of a reader.
    reader: AtomicU64,
    slots: [Slot; SLOTS],
}

#[repr(C)]
struct Slot {
    /// Odd while the picture is not whole.
    sequence: AtomicU32,
    w: AtomicU32,
    h: AtomicU32,
    time: AtomicU64,
}

const _: () = assert!(size_of::<Header>() <= HEADER);

fn bytes(w: u32, h: u32) -> Option<usize> {
    let even = |v: u32| (2..=16384).contains(&v) && v.is_multiple_of(2);
    (even(w) && even(h)).then(|| w as usize * h as usize * 3 / 2).filter(|&n| n <= SLOT)
}

impl Mapping {
    fn header(&self) -> &Header {
        // SAFETY: a mapping has SIZE bytes from a page boundary, every bit pattern is valid, the fields are atomic.
        unsafe { &*self.at().cast() }
    }

    fn picture(&self, slot: usize) -> *mut u8 {
        assert!(slot < SLOTS);
        // SAFETY: inside SIZE.
        unsafe { self.at().add(HEADER + slot * SLOT) }
    }
}

pub struct Writer(Mapping);

impl Writer {
    /// Fails while no OBS reads.
    pub fn open() -> io::Result<Self> {
        Self::open_as(NAME)
    }

    fn open_as(name: &str) -> io::Result<Self> {
        let writer = Self(Mapping::open(name)?);
        if !writer.in_use() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        writer.0.reserve()?;
        Ok(writer)
    }

    pub fn in_use(&self) -> bool {
        fresh(self.0.header().reader.load(Relaxed), now())
    }

    /// `draw` fills the two planes, whose rows are `w` bytes long. If it fails, nobody sees the picture.
    pub fn write<E>(
        &mut self,
        (w, h): (u32, u32),
        time: u64,
        draw: impl FnOnce(&mut [u8], &mut [u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let Some(size) = bytes(w, h) else { return Ok(()) };
        let header = self.0.header();
        let n = header.newest.load(Relaxed).wrapping_add(1);
        let index = n as usize % SLOTS;
        let slot = &header.slots[index];
        // Already odd if a writer died here.
        let sequence = slot.sequence.load(Relaxed) | 1;
        slot.sequence.store(sequence, Relaxed);
        fence(Release);
        let luma = size / 3 * 2;
        // SAFETY: `bytes` keeps the size inside the slot. Only one Lenny runs, and only it writes pictures.
        let (y, uv) = unsafe {
            let at = self.0.picture(index);
            (std::slice::from_raw_parts_mut(at, luma), std::slice::from_raw_parts_mut(at.add(luma), size - luma))
        };
        draw(y, uv)?;
        slot.w.store(w, Relaxed);
        slot.h.store(h, Relaxed);
        slot.time.store(time, Relaxed);
        slot.sequence.store(sequence.wrapping_add(1), Release);
        self.0.publish(&header.newest, n);
        Ok(())
    }
}

/// A copy of one picture. The rows of both planes are `w` bytes long.
#[derive(Default)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    /// When it was decoded, on the clock of [`now`].
    pub time: u64,
    data: Vec<u8>,
}

impl Picture {
    pub fn planes(&self) -> (&[u8], &[u8]) {
        self.data.split_at(self.data.len() / 3 * 2)
    }
}

pub struct Reader {
    mapping: Mapping,
    seen: u32,
}

impl Reader {
    pub fn new() -> io::Result<Self> {
        Self::new_as(NAME)
    }

    fn new_as(name: &str) -> io::Result<Self> {
        let reader = Self { mapping: Mapping::create(name)?, seen: 0 };
        reader.mapping.header().reader.store(now(), Relaxed);
        Ok(reader)
    }

    /// Waits for a picture that is newer than the last one. False if none came in time or it was not whole.
    /// Call it again at once: Lenny writes only while somebody does.
    pub fn next(&mut self, picture: &mut Picture, timeout: Duration) -> bool {
        let header = self.mapping.header();
        header.reader.store(now(), Relaxed);
        if header.newest.load(Acquire) == self.seen {
            self.mapping.wait(&header.newest, self.seen, timeout);
        }
        let newest = header.newest.load(Acquire);
        if newest == self.seen {
            return false;
        }
        self.seen = newest;
        self.copy(newest as usize % SLOTS, picture)
    }

    fn copy(&self, index: usize, picture: &mut Picture) -> bool {
        let slot = &self.mapping.header().slots[index];
        let sequence = slot.sequence.load(Acquire);
        let (w, h) = (slot.w.load(Relaxed), slot.h.load(Relaxed));
        let Some(size) = bytes(w, h).filter(|_| sequence.is_multiple_of(2)) else { return false };
        (picture.w, picture.h, picture.time) = (w, h, slot.time.load(Relaxed));
        picture.data.resize(size, 0);
        // SAFETY: `bytes` keeps the size inside the slot. The app may write at the same time; bytes have no invalid
        // values, and the sequence tells.
        unsafe { self.mapping.picture(index).copy_to_nonoverlapping(picture.data.as_mut_ptr(), size) };
        fence(Acquire);
        slot.sequence.load(Relaxed) == sequence
    }
}
