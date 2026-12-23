//! A file in the runtime folder of the user, which is memory.
//!
//! In a folder of its own, so that a Flatpak can be given just that. Each reader holds a shared lock. The last one
//! removes the file, because its memory would stay in use otherwise.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Error};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::Duration;

use crate::{HEADER, SIZE};

pub struct Mapping {
    at: *mut u8,
    file: File,
    /// Set for readers.
    remove: Option<PathBuf>,
}

// SAFETY: a pointer to memory that all threads may use.
unsafe impl Send for Mapping {}

fn path(name: &str) -> io::Result<PathBuf> {
    if cfg!(test) {
        // A test run over ssh or in CI has no runtime folder.
        return Ok(std::env::temp_dir().join("lenny-test").join(name));
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(runtime).join("lenny").join(name))
}

/// Without real memory behind it, a write would kill the process when the folder is full.
fn reserve(file: &File, size: usize) -> io::Result<()> {
    // SAFETY: a plain call on an open file.
    match unsafe { libc::posix_fallocate(file.as_raw_fd(), 0, size as libc::off_t) } {
        0 => Ok(()),
        e => Err(Error::from_raw_os_error(e)),
    }
}

impl Mapping {
    pub fn create(name: &str) -> io::Result<Self> {
        let path = path(name)?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        loop {
            let options = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).clone();
            let file = options.open(&path)?;
            file.lock_shared()?;
            // The last reader can have removed it before the lock.
            if file.metadata()?.nlink() == 0 {
                continue;
            }
            reserve(&file, HEADER)?;
            if file.metadata()?.len() < SIZE as u64 {
                file.set_len(SIZE as u64)?;
            }
            return Self::map(file, Some(path));
        }
    }

    pub fn open(name: &str) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path(name)?)?;
        if file.metadata()?.len() < SIZE as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Self::map(file, None)
    }

    fn map(file: File, remove: Option<PathBuf>) -> io::Result<Self> {
        let access = libc::PROT_READ | libc::PROT_WRITE;
        // SAFETY: a new mapping at a place that the system chooses.
        let at = unsafe { libc::mmap(null_mut(), SIZE, access, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if at == libc::MAP_FAILED {
            return Err(Error::last_os_error());
        }
        Ok(Self { at: at.cast(), file, remove })
    }

    pub fn at(&self) -> *mut u8 {
        self.at
    }

    pub fn reserve(&self) -> io::Result<()> {
        reserve(&self.file, SIZE)
    }

    pub fn publish(&self, newest: &AtomicU32, n: u32) {
        newest.store(n, Release);
        // SAFETY: the address is valid. Not a private futex: the readers are other processes.
        unsafe { libc::syscall(libc::SYS_futex, newest.as_ptr(), libc::FUTEX_WAKE, i32::MAX) };
    }

    /// Returns at once if `newest` is not `seen`. Can return early.
    pub fn wait(&self, newest: &AtomicU32, seen: u32, timeout: Duration) {
        let time = libc::timespec { tv_sec: timeout.as_secs() as _, tv_nsec: timeout.subsec_nanos() as _ };
        // SAFETY: both addresses are valid during the call.
        unsafe { libc::syscall(libc::SYS_futex, newest.as_ptr(), libc::FUTEX_WAIT, seen, &time, null::<u32>(), 0) };
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: mapped in `map`, and no reference outlives this value.
        unsafe { libc::munmap(self.at.cast(), SIZE) };
        if let Some(path) = self.remove.take().filter(|_| self.file.try_lock().is_ok()) {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn now() -> u64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: a valid place for the result. This clock always exists.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}
