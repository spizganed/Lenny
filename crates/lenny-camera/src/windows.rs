//! Windows 11: registers the virtual camera of `lenny-camera-win` and writes frames into its memory.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE, HLOCAL, LocalFree, REGDB_E_CLASSNOTREG};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{GUID, HRESULT, HSTRING, PWSTR, Result};

use crate::shared::{self, Memory};
use crate::{Camera, Error, Format, Frame};

/// Smart App Control stopped a file without a known signature.
const BLOCKED: HRESULT = HRESULT::from_win32(4551);

struct Output {
    format: Format,
    /// Name of the memory.
    name: HSTRING,
    mapping: Option<Mapping>,
    next_try: Instant,
}

pub fn open(name: &str, format: Format) -> std::result::Result<Box<dyn Camera>, Error> {
    if !registered() {
        return Err(not_registered());
    }
    let sid = user().map_err(explain)?;
    let owner = HSTRING::from(&sid);
    let upright = u32::from(format.h > format.w);
    with_camera(name, move |camera| unsafe {
        // Windows takes new attributes also when the camera exists already. Apps see the new order when they open it.
        camera.SetString(&GUID::from_u128(shared::OWNER), &owner)?;
        camera.SetUINT32(&GUID::from_u128(shared::UPRIGHT), upright)?;
        camera.Start(None)
    })
    .map_err(explain)?;
    Ok(connect(&sid, format))
}

/// The part of [`open`] that needs no registered camera.
pub fn connect(sid: &str, format: Format) -> Box<dyn Camera> {
    Box::new(Output { format, name: shared::name(sid).into(), mapping: None, next_try: Instant::now() })
}

/// Takes the camera of this Windows user away. For the uninstaller: the camera outlives the app.
pub fn remove(name: &str) -> std::result::Result<(), Error> {
    with_camera(name, |camera| match unsafe { camera.Remove() } {
        // It never existed.
        Err(e) if e.code() == MF_E_INVALIDREQUEST => Ok(()),
        result => result,
    })
    .map_err(explain)
}

/// Runs in an own thread, because the caller may live in another COM apartment, for example a window.
fn with_camera(name: &str, work: impl FnOnce(&IMFVirtualCamera) -> Result<()> + Send) -> Result<()> {
    let name = HSTRING::from(name);
    let run = move || unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        // The camera stays when Lenny exits or crashes. Then the DLL shows its card, and calls go on.
        // The same arguments always give the same camera.
        let camera = MFCreateVirtualCamera(
            MFVirtualCameraType_SoftwareCameraSource,
            MFVirtualCameraLifetime_System,
            MFVirtualCameraAccess_CurrentUser,
            &name,
            &HSTRING::from(format!("{{{:?}}}", GUID::from_u128(shared::CLSID))),
            None,
        );
        let result = camera.and_then(|camera| {
            let result = work(&camera);
            let _ = camera.Shutdown();
            result
        });
        let _ = MFShutdown();
        result
    };
    std::thread::scope(|scope| {
        let thread = scope.spawn(|| unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let result = run();
            CoUninitialize();
            result
        });
        thread.join().unwrap_or_else(|_| Err(windows::Win32::Foundation::E_UNEXPECTED.into()))
    })
}

fn registered() -> bool {
    let key = HSTRING::from(format!(r"Software\Classes\CLSID\{{{:?}}}\InprocServer32", GUID::from_u128(shared::CLSID)));
    let mut path = [0u16; 1024];
    let mut size = size_of_val(&path) as u32;
    let data = Some(path.as_mut_ptr().cast());
    let result = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &key, None, RRF_RT_REG_SZ, None, data, Some(&mut size)) };
    let length = path.iter().position(|&c| c == 0).unwrap_or(0);
    result.is_ok() && PathBuf::from(String::from_utf16_lossy(&path[..length])).is_file()
}

fn not_registered() -> Error {
    // The version is part of the file name, because Windows keeps the old DLL open during an update.
    let dll = std::env::current_exe().ok().and_then(|exe| {
        let files = std::fs::read_dir(exe.parent()?).ok()?.flatten().map(|file| file.path());
        let ours = |path: &PathBuf| {
            path.extension().is_some_and(|e| e == "dll")
                && path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("lenny_camera_win"))
        };
        files.filter(ours).max()
    });
    match dll {
        Some(dll) => Error::Missing {
            why: "The camera of Lenny is not registered in Windows".into(),
            fix: Some(vec!["regsvr32".into(), "/s".into(), dll.to_string_lossy().into_owned()]),
        },
        None => Error::Missing { why: "The camera of Lenny is not installed. Install Lenny again".into(), fix: None },
    }
}

fn explain(e: windows::core::Error) -> Error {
    let missing = |why: &str| Error::Missing { why: why.into(), fix: None };
    match e.code() {
        E_ACCESSDENIED => missing(
            "Windows does not let apps use cameras. Open Settings, Privacy & security, Camera, and turn on camera \
             access, also for desktop apps",
        ),
        BLOCKED => missing(
            "Smart App Control blocks the camera of Lenny, because Lenny has no paid signature. You can turn it off \
             in Windows Security, App & browser control",
        ),
        REGDB_E_CLASSNOTREG => not_registered(),
        _ => Error::Failed(format!("Windows did not start the camera: {e}")),
    }
}

/// SID of the user of this process, as text.
pub fn user() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // TOKEN_USER and the longest SID need 84 bytes.
        let mut buffer = [0u64; 32];
        let size = size_of_val(&buffer) as u32;
        let got = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), size, &mut 0);
        let _ = CloseHandle(token);
        got?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid?)
    }
}

struct Mapping {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    memory: Memory,
}

// SAFETY: handles and views belong to the process, not to a thread.
unsafe impl Send for Mapping {}

impl Mapping {
    fn open(name: &HSTRING) -> Option<Self> {
        unsafe {
            let access = FILE_MAP_READ | FILE_MAP_WRITE;
            let handle = OpenFileMappingW(access.0, false, name).ok()?;
            // Fails if the memory is smaller.
            let view = MapViewOfFile(handle, access, 0, 0, shared::SIZE);
            if view.Value.is_null() {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(Self { handle, view, memory: Memory::new(view.Value.cast()) })
        }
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

impl Output {
    /// The memory exists only after an app opened the camera for the first time.
    fn memory(&mut self) -> Option<&Memory> {
        if self.mapping.is_none() && Instant::now() >= self.next_try {
            self.next_try = Instant::now() + Duration::from_millis(250);
            self.mapping = Mapping::open(&self.name);
        }
        self.mapping.as_ref().map(|mapping| &mapping.memory)
    }
}

impl Camera for Output {
    fn write(&mut self, frame: &Frame) -> std::result::Result<(), Error> {
        let format = self.format;
        frame.check(format.w, format.h)?;
        match self.memory() {
            Some(memory) => memory.write(frame, format, unsafe { GetTickCount64() }),
            None => Ok(()),
        }
    }

    fn in_use(&mut self) -> bool {
        self.memory().is_some_and(|memory| memory.in_use(unsafe { GetTickCount64() }))
    }
}
