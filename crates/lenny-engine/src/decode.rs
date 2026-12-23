//! H.264 and HEVC with FFmpeg: the GPU when it can, else the CPU.

use std::ffi::{c_int, c_void};

use ffmpeg_next as ff;
use ffmpeg_next::ffi;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use lenny_proto::message::Codec;
use lenny_proto::video::Header;
use serde::{Deserialize, Serialize};

use crate::probe::Tested;

/// A GPU decoder of the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Api {
    Nvdec,
    Vaapi,
    D3d11,
}

impl Api {
    /// Those that this kind of system may have, best first.
    pub fn here() -> &'static [Self] {
        if cfg!(windows) { &[Self::D3d11, Self::Nvdec] } else { &[Self::Nvdec, Self::Vaapi] }
    }

    fn kind(self) -> ffi::AVHWDeviceType {
        match self {
            Self::Nvdec => ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
            Self::Vaapi => ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
            Self::D3d11 => ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nvdec => "NVDEC",
            Self::Vaapi => "VA-API",
            Self::D3d11 => "D3D11VA",
        }
    }
}

/// FFmpeg prints every damaged frame. Errors come back as values too.
fn quiet() {
    ff::log::set_level(ff::log::Level::Fatal);
}

/// An `AVBufferRef` of a hardware device.
struct Device(*mut ffi::AVBufferRef);

impl Device {
    fn open(api: Api) -> Option<Self> {
        let mut device = std::ptr::null_mut();
        // SAFETY: a valid out pointer; null asks for the default device.
        let code =
            unsafe { ffi::av_hwdevice_ctx_create(&mut device, api.kind(), std::ptr::null(), std::ptr::null_mut(), 0) };
        (code >= 0).then_some(Self(device))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the reference is ours.
        unsafe { ffi::av_buffer_unref(&mut self.0) };
    }
}

/// Goes down the list of APIs when one fails, and stays there: a GPU that
/// fails on this stream will fail again.
pub struct Decoder {
    tested: Tested,
    /// For `codec`. When it is empty, the CPU decodes.
    apis: Vec<Api>,
    /// Of the first of `apis`. Opened early, it can take 200 ms.
    device: Option<Device>,
    open: Option<Open>,
    codec: Codec,
    config: Vec<u8>,
    failures: u32,
}

impl Decoder {
    pub fn new(tested: &Tested) -> Self {
        quiet();
        let apis = tested.h264.clone();
        let device = apis.first().and_then(|api| Device::open(*api));
        let tested = tested.clone();
        Self { tested, apis, device, open: None, codec: Codec::H264, config: vec![], failures: 0 }
    }

    /// For the test of one API: fails where [`Decoder::new`] goes on to the next.
    pub fn only(api: Api, codec: Codec) -> Option<Strict> {
        quiet();
        let device = Device::open(api)?;
        Some(Strict { open: Open::new(codec, Some((api, &device))).ok()?, _device: device })
    }

    /// As "NVDEC" or "CPU".
    pub fn label(&self) -> &'static str {
        self.apis.first().map_or("CPU", |api| api.label())
    }

    /// Gives the newest picture, in memory. After an error only a keyframe helps.
    pub fn decode(&mut self, h: &Header, config: &[u8], data: &[u8]) -> Result<Option<Video>, ff::Error> {
        if h.key && (self.codec != h.codec || self.config != config) {
            self.open = None;
            self.config = config.into();
            if self.codec != h.codec {
                self.codec = h.codec;
                let before = self.apis.first().copied();
                self.apis = self.tested.of(h.codec).into();
                if self.apis.first().copied() != before {
                    self.device = self.apis.first().and_then(|api| Device::open(*api));
                }
            }
        }
        loop {
            let error = match self.try_decode(h, data) {
                Ok(picture) => {
                    if picture.is_some() {
                        self.failures = 0;
                    }
                    return Ok(picture);
                }
                Err(e) => e,
            };
            self.failures += 1;
            let never_worked = self.open.as_ref().is_none_or(|o| !o.worked);
            if !self.apis.is_empty() && (h.key && never_worked || self.failures >= 3) {
                let failed = self.apis.remove(0);
                self.open = None;
                self.failures = 0;
                self.device = self.apis.first().and_then(|api| Device::open(*api));
                log::warn!("{} failed ({error}), trying {}", failed.label(), self.label());
                if h.key {
                    continue;
                }
            } else if self.failures >= 3 {
                self.open = None;
                self.failures = 0;
            } else if let Some(open) = &mut self.open {
                open.decoder.flush();
                open.pending = 0;
            }
            return Err(error);
        }
    }

    fn try_decode(&mut self, h: &Header, data: &[u8]) -> Result<Option<Video>, ff::Error> {
        let open = match &mut self.open {
            Some(open) => open,
            None => {
                let gpu = match (self.apis.first(), &self.device) {
                    (Some(api), Some(device)) => Some((*api, device)),
                    (None, _) => None,
                    (Some(_), None) => return Err(ff::Error::DecoderNotFound),
                };
                self.open.insert(Open::new(self.codec, gpu)?)
            }
        };
        open.run(&packet(h, if h.key { &self.config } else { &[] }, data))
    }
}

/// One decoder without a way out.
pub struct Strict {
    open: Open,
    _device: Device,
}

impl Strict {
    pub fn decode(&mut self, h: &Header, data: &[u8]) -> Result<Option<Video>, ff::Error> {
        self.open.run(&packet(h, &[], data))
    }
}

/// A keyframe goes in as one packet with its parameter sets.
fn packet(h: &Header, config: &[u8], data: &[u8]) -> ff::Packet {
    let mut packet = ff::Packet::new(config.len() + data.len());
    if let Some(bytes) = packet.data_mut() {
        bytes[..config.len()].copy_from_slice(config);
        bytes[config.len()..].copy_from_slice(data);
    }
    packet.set_pts(Some(h.pts_us));
    if h.key {
        packet.set_flags(ff::packet::Flags::KEY);
    }
    packet
}

struct Open {
    decoder: ff::decoder::Video,
    /// The format of frames that are still on the GPU.
    on_gpu: Option<Pixel>,
    worked: bool,
    pending: u32,
}

impl Open {
    fn new(codec: Codec, gpu: Option<(Api, &Device)>) -> Result<Self, ff::Error> {
        let id = match codec {
            Codec::H264 => ff::codec::Id::H264,
            Codec::Hevc => ff::codec::Id::HEVC,
        };
        let codec = ff::decoder::find(id).ok_or(ff::Error::DecoderNotFound)?;
        let mut context = ff::codec::Context::new_with_codec(codec);
        context.set_flags(ff::codec::Flags::LOW_DELAY);
        // Frame threads would hold back a picture each.
        context.set_threading(ff::threading::Config {
            kind: ff::threading::Type::Slice,
            count: if gpu.is_some() { 1 } else { 0 },
        });
        let mut on_gpu = None;
        // SAFETY: a context that is ours and not open yet. The config list of
        // a codec is static. `av_buffer_ref` gives the context a reference of its own.
        unsafe {
            let raw = context.as_mut_ptr();
            // A frame with an error is not shown: a still picture looks better than a broken one.
            (*raw).err_recognition = ffi::AV_EF_EXPLODE as c_int;
            // An 8K picture. More is an attack on the memory.
            (*raw).max_pixels = 8192 * 4320;
            if let Some((api, device)) = gpu {
                let format = hw_format(codec.as_ptr(), api).ok_or(ff::Error::DecoderNotFound)?;
                (*raw).hw_device_ctx = ffi::av_buffer_ref(device.0);
                (*raw).opaque = format as c_int as isize as *mut c_void;
                (*raw).get_format = Some(pick_format);
                (*raw).extra_hw_frames = 4;
                on_gpu = Some(Pixel::from(format));
            }
        }
        Ok(Self { decoder: context.decoder().video()?, on_gpu, worked: false, pending: 0 })
    }

    fn run(&mut self, packet: &ff::Packet) -> Result<Option<Video>, ff::Error> {
        self.decoder.send_packet(packet)?;
        self.pending += 1;
        let mut newest = None;
        loop {
            let mut frame = Video::empty();
            match self.decoder.receive_frame(&mut frame) {
                Ok(()) => {
                    newest = Some(frame);
                    self.pending = self.pending.saturating_sub(1);
                }
                Err(ff::Error::Other { errno: ff::util::error::EAGAIN }) => break,
                Err(e) => return Err(e),
            }
        }
        if self.pending > 16 {
            // Takes frames and gives none back.
            return Err(ff::Error::InvalidData);
        }
        let Some(frame) = newest else { return Ok(None) };
        let frame = if self.on_gpu.is_some() { download(&frame)? } else { frame };
        if !self.worked {
            self.worked = true;
            if self.pending > 0 {
                log::warn!("the stream holds back {} frames, the encoder reorders", self.pending);
            }
        }
        Ok(Some(frame))
    }
}

fn hw_format(codec: *const ffi::AVCodec, api: Api) -> Option<ffi::AVPixelFormat> {
    // SAFETY: `codec` is a static codec of FFmpeg, the list ends with null.
    (0..)
        .map(|i| unsafe { ffi::avcodec_get_hw_config(codec, i).as_ref() })
        .take_while(Option::is_some)
        .flatten()
        .find_map(|c| {
            let by_device = c.methods & ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as c_int != 0;
            (by_device && c.device_type == api.kind()).then_some(c.pix_fmt)
        })
}

/// Takes the GPU format or fails. FFmpeg would go on in software on one
/// thread, and nobody would know.
unsafe extern "C" fn pick_format(
    context: *mut ffi::AVCodecContext,
    mut formats: *const ffi::AVPixelFormat,
) -> ffi::AVPixelFormat {
    // SAFETY: FFmpeg gives a valid context and a list that ends with NONE.
    // `opaque` holds the format set in `Open::new`.
    unsafe {
        let want = (*context).opaque as isize as c_int;
        while *formats != ffi::AVPixelFormat::AV_PIX_FMT_NONE && *formats as c_int != want {
            formats = formats.add(1);
        }
        *formats
    }
}

fn download(from: &Video) -> Result<Video, ff::Error> {
    let mut to = Video::empty();
    // SAFETY: two valid frames; FFmpeg allocates the planes of `to`.
    let code = unsafe {
        match ffi::av_hwframe_transfer_data(to.as_mut_ptr(), from.as_ptr(), 0) {
            0.. => ffi::av_frame_copy_props(to.as_mut_ptr(), from.as_ptr()),
            code => code,
        }
    };
    if code < 0 { Err(code.into()) } else { Ok(to) }
}
