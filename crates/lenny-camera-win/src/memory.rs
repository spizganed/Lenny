//! Creates the memory that Lenny writes its frames into.
//!
//! No service of our own is needed: this DLL runs in session 0, where everybody may create `Global\` memory, and
//! Lenny only opens it, which needs no privilege but the access list below.

use std::ops::Deref;

use lenny_camera::shared::{self, Memory};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Memory::*;
use windows::core::{Error, HSTRING, Result};

pub struct Mapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    memory: Memory,
}

// SAFETY: handles and views belong to the process, not to a thread.
unsafe impl Send for Mapping {}

impl Mapping {
    /// `owner` comes from an attribute that any program can set for a camera of its own. A false one only makes
    /// memory for the user that it names.
    pub fn create(owner: &str) -> Option<Self> {
        // An account of a person, local or in Entra. Never a group such as Everyone. Also keeps the text below safe.
        let person = owner.starts_with("S-1-5-21-") || owner.starts_with("S-1-12-1-");
        if !person || owner.len() > 184 || !owner[1..].bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return None;
        }
        Self::open(owner).ok()
    }

    fn open(owner: &str) -> Result<Self> {
        // SYSTEM and LOCAL SERVICE, where Windows runs this DLL, may do everything. Lenny may map the memory to read
        // and write it. Nobody else has access. The label lets Lenny write to an object of a service.
        let rights = HSTRING::from(format!("D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;0x6;;;{owner})S:(ML;;NW;;;ME)"));
        unsafe {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&rights, SDDL_REVISION_1, &mut descriptor, None)?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let (name, access) = (HSTRING::from(shared::name(owner)), FILE_MAP_READ | FILE_MAP_WRITE);
            let size = shared::SIZE as u32;
            let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&attributes), PAGE_READWRITE, 0, size, &name)
                // It can exist, because Lenny keeps it while the camera is closed. Then these rights are enough.
                .or_else(|_| OpenFileMappingW(access.0, false, &name));
            LocalFree(Some(HLOCAL(descriptor.0)));
            let handle = handle?;
            // Fails if the memory exists and is smaller.
            let view = MapViewOfFile(handle, access, 0, 0, shared::SIZE);
            if view.Value.is_null() {
                let e = Error::from_thread();
                let _ = CloseHandle(handle);
                return Err(e);
            }
            Ok(Self { handle, view, memory: Memory::new(view.Value.cast()) })
        }
    }
}

impl Deref for Mapping {
    type Target = Memory;

    fn deref(&self) -> &Memory {
        &self.memory
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}
