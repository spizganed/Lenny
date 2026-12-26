//! The object that Windows creates first. It receives the attributes of the virtual camera, then makes the source.

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

use lenny_camera::shared::{OWNER, UPRIGHT};
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_NOTIMPL, E_POINTER};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::core::{BOOL, GUID, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement};

use crate::guard;
use crate::source::{Source, new_attributes};

#[implement(IClassFactory)]
pub struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        guard(|| {
            if iid.is_null() || out.is_null() {
                return Err(E_POINTER.into());
            }
            unsafe { *out = std::ptr::null_mut() };
            if outer.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let activate: IMFActivate = Activate { store: new_attributes()?, source: Mutex::new(None) }.into();
            unsafe { activate.query(iid, out) }.ok()
        })
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        // The DLL stays loaded anyway.
        Ok(())
    }
}

#[implement(IMFActivate)]
struct Activate {
    store: IMFAttributes,
    source: Mutex<Option<IMFMediaSourceEx>>,
}

impl IMFActivate_Impl for Activate_Impl {
    fn ActivateObject(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        guard(|| {
            if iid.is_null() || out.is_null() {
                return Err(E_POINTER.into());
            }
            unsafe { *out = std::ptr::null_mut() };
            let mut source = self.source.lock().unwrap_or_else(PoisonError::into_inner);
            // The same source until somebody shuts it down. Then this call fails.
            let alive = source.take().filter(|source| unsafe { source.GetCharacteristics() }.is_ok());
            let current = match alive {
                Some(current) => current,
                None => {
                    let attributes = new_attributes()?;
                    unsafe { self.store.CopyAllItems(&attributes)? };
                    {
                        let upright = unsafe { self.store.GetUINT32(&GUID::from_u128(UPRIGHT)) }.is_ok_and(|v| v == 1);
                        Source::create(attributes, self.owner(), upright)?
                    }
                }
            };
            unsafe { source.insert(current).query(iid, out) }.ok()
        })
    }

    // Windows asks for exactly this answer from a camera source.
    fn ShutdownObject(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn DetachObject(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl Activate {
    /// SID of the user of this camera, as Lenny wrote it.
    fn owner(&self) -> Option<String> {
        let mut text = [0u16; 200];
        let mut length = 0;
        unsafe { self.store.GetString(&GUID::from_u128(OWNER), &mut text, Some(&mut length)) }.ok()?;
        String::from_utf16(text.get(..length as usize)?).ok()
    }
}

/// Methods of `IMFAttributes` that go to the store with all their arguments.
macro_rules! forward {
    ($($name:ident($($arg:ident: $kind:ty $(=> $raw:expr)?),*) $(-> $out:ty)?;)*) => {
        impl IMFAttributes_Impl for Activate_Impl {
            $(forward!(@ $name($($arg: $kind $(=> $raw)?),*) $(-> $out)?);)*
        }
    };
    (@ $name:ident($($arg:ident: $kind:ty $(=> $raw:expr)?),*)) => {
        fn $name(&self, $($arg: $kind),*) -> Result<()> {
            $($(let $arg = $raw;)?)*
            unsafe { (Interface::vtable(&self.store).$name)(self.store.as_raw(), $($arg),*) }.ok()
        }
    };
    (@ $name:ident($($arg:ident: $kind:ty $(=> $raw:expr)?),*) -> $out:ty) => {
        fn $name(&self, $($arg: $kind),*) -> Result<$out> {
            $($(let $arg = $raw;)?)*
            let mut out = <$out>::default();
            unsafe { (Interface::vtable(&self.store).$name)(self.store.as_raw(), $($arg,)* &mut out) }.ok()?;
            Ok(out)
        }
    };
}

type Key = *const GUID;

fn raw<T: Interface>(value: &Ref<T>) -> *mut c_void {
    value.as_ref().map_or(std::ptr::null_mut(), Interface::as_raw)
}

forward! {
    GetItem(key: Key, value: *mut PROPVARIANT);
    GetItemType(key: Key) -> MF_ATTRIBUTE_TYPE;
    CompareItem(key: Key, value: *const PROPVARIANT) -> BOOL;
    Compare(other: Ref<IMFAttributes> => raw(&other), kind: MF_ATTRIBUTES_MATCH_TYPE) -> BOOL;
    GetUINT32(key: Key) -> u32;
    GetUINT64(key: Key) -> u64;
    GetDouble(key: Key) -> f64;
    GetGUID(key: Key) -> GUID;
    GetStringLength(key: Key) -> u32;
    GetString(key: Key, value: PWSTR, size: u32, length: *mut u32);
    GetAllocatedString(key: Key, value: *mut PWSTR, length: *mut u32);
    GetBlobSize(key: Key) -> u32;
    GetBlob(key: Key, value: *mut u8, size: u32, length: *mut u32);
    GetAllocatedBlob(key: Key, value: *mut *mut u8, length: *mut u32);
    GetUnknown(key: Key, iid: *const GUID, value: *mut *mut c_void);
    SetItem(key: Key, value: *const PROPVARIANT);
    DeleteItem(key: Key);
    DeleteAllItems();
    SetUINT32(key: Key, value: u32);
    SetUINT64(key: Key, value: u64);
    SetDouble(key: Key, value: f64);
    SetGUID(key: Key, value: *const GUID);
    SetString(key: Key, value: &PCWSTR => *value);
    SetBlob(key: Key, value: *const u8, size: u32);
    SetUnknown(key: Key, value: Ref<IUnknown> => raw(&value));
    LockStore();
    UnlockStore();
    GetCount() -> u32;
    GetItemByIndex(index: u32, key: *mut GUID, value: *mut PROPVARIANT);
    CopyAllItems(target: Ref<IMFAttributes> => raw(&target));
}
