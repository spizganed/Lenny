//! Named memory and two named events. Windows removes them with the last handle.
//!
//! One event cannot wake several readers without a race. So picture `n` sets event `n % 2` and clears the other one,
//! which is the one that readers wait for next.

use std::io;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForSingleObject};
use windows::core::{Error, HSTRING, Owned, Result, w};

use crate::SIZE;

pub struct Mapping {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    events: [Owned<HANDLE>; 2],
    _memory: Owned<HANDLE>,
}

// SAFETY: handles and views belong to the process, not to a thread.
unsafe impl Send for Mapping {}

impl Mapping {
    pub fn create(name: &str) -> io::Result<Self> {
        Ok(Self::new(name, true)?)
    }

    pub fn open(name: &str) -> io::Result<Self> {
        Ok(Self::new(name, false)?)
    }

    fn new(name: &str, create: bool) -> Result<Self> {
        let named = |part: &str| HSTRING::from(format!("Local\\{name}{part}"));
        let access = FILE_MAP_READ | FILE_MAP_WRITE;
        unsafe {
            // Often OBS runs as administrator and Lenny does not. So whoever sits at the computer gets access, but
            // no program in a sandbox: the label keeps those from reading and writing.
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            let rights = w!("D:P(A;;GA;;;IU)(A;;GA;;;SY)(A;;GA;;;BA)S:(ML;;NRNW;;;ME)");
            ConvertStringSecurityDescriptorToSecurityDescriptorW(rights, SDDL_REVISION_1, &mut descriptor, None)?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let memory = if create {
                let size = SIZE as u32;
                CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&attributes), PAGE_READWRITE, 0, size, &named(""))
            } else {
                OpenFileMappingW(access.0, false, &named(""))
            };
            let event = |part| CreateEventW(Some(&attributes), true, false, &named(part)).map(|e| Owned::new(e));
            let events = event("-0").and_then(|e| Ok([e, event("-1")?]));
            LocalFree(Some(HLOCAL(descriptor.0)));
            let memory = Owned::new(memory?);
            let events = events?;
            // Fails if the memory exists and is smaller.
            let view = MapViewOfFile(*memory, access, 0, 0, SIZE);
            if view.Value.is_null() {
                return Err(Error::from_thread());
            }
            Ok(Self { view, events, _memory: memory })
        }
    }

    pub fn at(&self) -> *mut u8 {
        self.view.Value.cast()
    }

    /// Windows did that when it made the memory.
    pub fn reserve(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn publish(&self, newest: &AtomicU32, n: u32) {
        unsafe {
            // Before the number: a reader that sees `n` must not find this event set.
            let _ = ResetEvent(*self.events[(n as usize + 1) % 2]);
            newest.store(n, Release);
            let _ = SetEvent(*self.events[n as usize % 2]);
        }
    }

    /// Can return early or miss a picture when two come at once. The next one wakes it.
    pub fn wait(&self, _: &AtomicU32, seen: u32, timeout: Duration) {
        unsafe { WaitForSingleObject(*self.events[(seen as usize + 1) % 2], timeout.as_millis() as u32) };
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
        }
    }
}

pub fn now() -> u64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    let read = |f: unsafe fn(*mut i64) -> Result<()>| {
        let mut v = 0;
        // SAFETY: a valid place for the result. These never fail on Windows 11.
        let _ = unsafe { f(&mut v) };
        v
    };
    let frequency = *FREQUENCY.get_or_init(|| read(QueryPerformanceFrequency).max(1));
    (read(QueryPerformanceCounter) as u128 * 1_000_000_000 / frequency as u128) as u64
}
