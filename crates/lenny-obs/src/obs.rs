//! The few parts of libobs that a video source needs. The same in OBS 30 to 33.

use std::ffi::{c_char, c_int, c_void};

/// Opaque.
#[repr(C)]
pub struct Source(c_void);

pub const INPUT: c_int = 0;
/// Frames come from a thread of the source.
pub const ASYNC_VIDEO: u32 = 1 << 2 | 1;
/// A copy in another scene is the same source, as with other cameras.
pub const DO_NOT_DUPLICATE: u32 = 1 << 7;
pub const DONT_SHOW_PROPERTIES: u32 = 1 << 16;
pub const ICON_CAMERA: c_int = 9;
pub const FORMAT_NV12: c_int = 2;
pub const COLOUR_709: c_int = 2;
pub const RANGE_LIMITED: c_int = 1;
pub const LOG_WARNING: c_int = 200;
pub const LOG_INFO: c_int = 300;

/// The start of `obs_source_info`. OBS takes the size and fills the rest with zeros.
#[repr(C)]
pub struct SourceInfo {
    pub id: *const c_char,
    pub kind: c_int,
    pub flags: u32,
    pub get_name: extern "C" fn(*mut c_void) -> *const c_char,
    pub create: extern "C" fn(*mut c_void, *mut Source) -> *mut c_void,
    pub destroy: extern "C" fn(*mut c_void),
    /// `get_width` to `audio_mix`: not needed.
    pub other: [usize; 31],
    pub icon: c_int,
}

/// `obs_source_frame2`
#[repr(C)]
pub struct Frame {
    pub data: [*const u8; 8],
    pub linesize: [u32; 8],
    pub width: u32,
    pub height: u32,
    pub timestamp: u64,
    pub format: c_int,
    pub range: c_int,
    pub color_matrix: [f32; 16],
    pub color_range_min: [f32; 3],
    pub color_range_max: [f32; 3],
    pub flip: bool,
    pub flags: u8,
    pub trc: u8,
}

// On Linux the names are found when OBS loads the plugin. On Windows they are imports of obs.dll.
#[cfg_attr(windows, link(name = "obs", kind = "raw-dylib"))]
unsafe extern "C" {
    pub fn blog(level: c_int, format: *const c_char, ...);
    pub fn obs_register_source_s(info: *const SourceInfo, size: usize);
    pub fn obs_source_output_video2(source: *mut Source, frame: *const Frame);
    pub fn obs_source_set_async_unbuffered(source: *mut Source, unbuffered: bool);
    pub fn video_format_get_parameters(
        colour: c_int,
        range: c_int,
        matrix: *mut f32,
        min: *mut f32,
        max: *mut f32,
    ) -> bool;
}

// As a C compiler lays them out on 64-bit Linux and Windows.
const _: () = {
    use std::mem::offset_of;
    assert!(offset_of!(SourceInfo, destroy) == 32 && offset_of!(SourceInfo, icon) == 288);
    assert!(offset_of!(Frame, timestamp) == 104 && offset_of!(Frame, color_matrix) == 120);
    assert!(offset_of!(Frame, trc) == 210 && size_of::<Frame>() == 216);
};
