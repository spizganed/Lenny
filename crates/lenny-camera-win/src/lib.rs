//! The camera DLL. Windows loads it into the Frame Server service, which also serves all real webcams, so:
//! no panic leaves a COM method, nothing here waits for the app, and shared memory is never trusted.
#![cfg(windows)]
#![allow(non_snake_case)]

#[cfg(panic = "abort")]
compile_error!("A panic must not stop the service of all cameras: build with panic = \"unwind\"");

mod activate;
mod memory;
mod source;
mod stream;
#[cfg(test)]
mod tests;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use lenny_camera::shared::CLSID;
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, E_POINTER, E_UNEXPECTED, HMODULE, S_FALSE, S_OK};
use windows::Win32::System::Com::IClassFactory;
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, REG_SZ, RegDeleteTreeW, RegSetKeyValueW};
use windows::core::{GUID, HRESULT, HSTRING, Interface, PCWSTR, Result, w};

/// Runs the body of a COM method. A panic becomes an error code.
fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
}

fn code(result: Result<()>) -> HRESULT {
    result.map_or_else(|e| e.code(), |()| S_OK)
}

/// Any address inside this DLL.
static LOADED: u16 = 0;

/// This DLL. With `flags` it can also stay loaded for good.
fn module(flags: u32) -> Result<HMODULE> {
    let mut module = HMODULE::default();
    let here = PCWSTR(&raw const LOADED);
    unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | flags, here, &mut module)? };
    Ok(module)
}

/// # Safety
/// COM calls it with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    code(guard(|| {
        if class.is_null() || iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() };
        if unsafe { *class } != GUID::from_u128(CLSID) {
            return Err(CLASS_E_CLASSNOTAVAILABLE.into());
        }
        // Our thread may still run when the last object is gone.
        module(GET_MODULE_HANDLE_EX_FLAG_PIN)?;
        let factory: IClassFactory = activate::Factory.into();
        unsafe { factory.query(iid, out) }.ok()
    }))
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

fn class_key() -> String {
    format!(r"Software\Classes\CLSID\{{{:?}}}", GUID::from_u128(CLSID))
}

/// `regsvr32 lenny_camera_win.dll`, as administrator. The file must be where the services of Windows can read it.
#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    code(guard(|| {
        let mut path = [0u16; 1024];
        let length = unsafe { GetModuleFileNameW(Some(module(0)?), &mut path) } as usize;
        if length == 0 || length == path.len() {
            return Err(E_UNEXPECTED.into());
        }
        let set = |key: String, name: PCWSTR, value: &[u16]| {
            let value: Vec<u16> = value.iter().copied().chain([0]).collect();
            let size = size_of_val(&value[..]) as u32;
            let data = Some(value.as_ptr().cast());
            unsafe { RegSetKeyValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), name, REG_SZ.0, data, size) }.ok()
        };
        let server = class_key() + r"\InprocServer32";
        set(class_key(), PCWSTR::null(), &HSTRING::from("Lenny camera"))?;
        set(server.clone(), PCWSTR::null(), &path[..length])?;
        set(server, w!("ThreadingModel"), &HSTRING::from("Both"))
    }))
}

/// `regsvr32 /u`: also takes the camera of this Windows user away. Other users keep a camera that does not start.
#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    code(guard(|| {
        let _ = lenny_camera::remove("Lenny");
        unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, &HSTRING::from(class_key())) }.ok()
    }))
}
