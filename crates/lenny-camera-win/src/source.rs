//! The media source: one live NV12 stream.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, PoisonError};

use lenny_camera::Format;
use lenny_camera::shared::{FORMATS, formats};
use windows::Win32::Foundation::{E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, ERROR_SET_NOT_FOUND, S_OK};
use windows::Win32::Media::KernelStreaming::{IKsControl, IKsControl_Impl, KSIDENTIFIER, PINNAME_VIDEO_CAPTURE};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{ComObject, GUID, IUnknown, Interface, Ref, Result, implement};

use crate::guard;
use crate::stream::Stream;

#[implement(IMFMediaSourceEx, IMFGetService, IKsControl)]
pub struct Source {
    queue: IMFMediaEventQueue,
    attributes: IMFAttributes,
    presentation: IMFPresentationDescriptor,
    stream: ComObject<Stream>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    shutdown: bool,
    /// Windows knows the stream from an earlier start.
    announced: bool,
}

pub fn new_attributes() -> Result<IMFAttributes> {
    let mut attributes = None;
    unsafe { MFCreateAttributes(&mut attributes, 8)? };
    attributes.ok_or_else(|| E_OUTOFMEMORY.into())
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

pub fn media_type(Format { w, h, fps }: Format) -> Result<IMFMediaType> {
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        kind.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        kind.SetUINT32(&MF_MT_FIXED_SIZE_SAMPLES, 1)?;
        kind.SetUINT32(&MF_MT_SAMPLE_SIZE, w * h * 3 / 2)?;
        kind.SetUINT32(&MF_MT_DEFAULT_STRIDE, w)?;
        kind.SetUINT32(&MF_MT_AVG_BITRATE, w * h * 12 * fps)?;
        kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(kind)
    }
}

/// The format that an app chose.
fn chosen(descriptor: &IMFStreamDescriptor) -> Result<Format> {
    let (size, rate) = unsafe {
        let kind = descriptor.GetMediaTypeHandler()?.GetCurrentMediaType()?;
        (kind.GetUINT64(&MF_MT_FRAME_SIZE)?, kind.GetUINT64(&MF_MT_FRAME_RATE)?)
    };
    let same = |f: &&Format| pair(f.w, f.h) == size && pair(f.fps, 1) == rate;
    FORMATS.iter().find(same).copied().ok_or_else(|| MF_E_INVALIDMEDIATYPE.into())
}

impl Source {
    pub fn create(attributes: IMFAttributes, owner: Option<String>, upright: bool) -> Result<IMFMediaSourceEx> {
        let order = formats(upright);
        let types = order.iter().map(|&f| media_type(f).map(Some)).collect::<Result<Vec<_>>>()?;
        let stream_attributes = new_attributes()?;
        let (descriptor, presentation, queue) = unsafe {
            let descriptor = MFCreateStreamDescriptor(0, &types)?;
            descriptor.GetMediaTypeHandler()?.SetCurrentMediaType(types[0].as_ref())?;
            for target in [&stream_attributes, &descriptor.cast()?] {
                target.SetGUID(&MF_DEVICESTREAM_STREAM_CATEGORY, &PINNAME_VIDEO_CAPTURE)?;
                target.SetUINT32(&MF_DEVICESTREAM_STREAM_ID, 0)?;
                target.SetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED, 1)?;
                let color = MFFrameSourceTypes_Color.0 as u32;
                target.SetUINT32(&MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES, color)?;
            }
            let presentation = MFCreatePresentationDescriptor(Some(&[Some(descriptor.clone())]))?;
            presentation.SelectStream(0)?;
            (descriptor, presentation, MFCreateEventQueue()?)
        };
        let stream = ComObject::new(Stream::new(descriptor, stream_attributes, owner, order[0])?);
        let source: IMFMediaSourceEx =
            Self { queue, attributes, presentation, stream: stream.clone(), state: Mutex::default() }.into();
        stream.set_source(source.cast()?);
        Ok(source)
    }

    /// The state, or an error after the shutdown.
    fn live(&self) -> Result<MutexGuard<'_, State>> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.shutdown { Err(MF_E_SHUTDOWN.into()) } else { Ok(state) }
    }

    fn event(&self, kind: MF_EVENT_TYPE, value: &PROPVARIANT) -> Result<()> {
        unsafe { self.queue.QueueEventParamVar(kind.0 as u32, &GUID::zeroed(), S_OK, value) }
    }
}

/// `IMFMediaEventGenerator`, which is a queue of Media Foundation. No lock is held, because `GetEvent` can wait, and
/// the queue has its own error after a shutdown.
macro_rules! events {
    ($object:ty, $this:ident => $queue:expr) => {
        impl IMFMediaEventGenerator_Impl for $object {
            fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
                let $this = self;
                unsafe { $queue.GetEvent(flags.0) }
            }

            fn BeginGetEvent(&self, callback: Ref<IMFAsyncCallback>, state: Ref<IUnknown>) -> Result<()> {
                let $this = self;
                unsafe { $queue.BeginGetEvent(callback.as_ref(), state.as_ref()) }
            }

            fn EndGetEvent(&self, result: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
                let $this = self;
                unsafe { $queue.EndGetEvent(result.as_ref()) }
            }

            fn QueueEvent(
                &self,
                kind: u32,
                extended: *const GUID,
                status: windows::core::HRESULT,
                value: *const PROPVARIANT,
            ) -> Result<()> {
                let $this = self;
                unsafe { $queue.QueueEventParamVar(kind, extended, status, value) }
            }
        }
    };
}
pub(crate) use events;

events!(Source_Impl, this => this.queue);

impl IMFMediaSource_Impl for Source_Impl {
    fn GetCharacteristics(&self) -> Result<u32> {
        drop(self.live()?);
        Ok(MFMEDIASOURCE_IS_LIVE.0 as u32)
    }

    fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
        drop(self.live()?);
        unsafe { self.presentation.Clone() }
    }

    fn Start(
        &self,
        presentation: Ref<IMFPresentationDescriptor>,
        time_format: *const GUID,
        _position: *const PROPVARIANT,
    ) -> Result<()> {
        guard(|| {
            let mut state = self.live()?;
            if unsafe { time_format.as_ref() }.is_some_and(|format| *format != GUID::zeroed()) {
                return Err(MF_E_UNSUPPORTED_TIME_FORMAT.into());
            }
            let (mut selected, mut descriptor) = (false.into(), None);
            unsafe { presentation.ok()?.GetStreamDescriptorByIndex(0, &mut selected, &mut descriptor)? };
            if let Some(descriptor) = descriptor.filter(|_| selected.as_bool()) {
                self.stream.start(chosen(&descriptor)?)?;
                let kind = if state.announced { MEUpdatedStream } else { MENewStream };
                let stream: IUnknown = self.stream.to_interface();
                unsafe { self.queue.QueueEventParamUnk(kind.0 as u32, &GUID::zeroed(), S_OK, &stream)? };
                state.announced = true;
                self.stream.event(MEStreamStarted)?;
            } else {
                self.stream.stop();
            }
            self.event(MESourceStarted, &PROPVARIANT::from(unsafe { MFGetSystemTime() }))
        })
    }

    fn Stop(&self) -> Result<()> {
        guard(|| {
            let _state = self.live()?;
            if self.stream.stop() {
                self.stream.event(MEStreamStopped)?;
            }
            self.event(MESourceStopped, &PROPVARIANT::default())
        })
    }

    fn Pause(&self) -> Result<()> {
        drop(self.live()?);
        Err(MF_E_INVALID_STATE_TRANSITION.into())
    }

    fn Shutdown(&self) -> Result<()> {
        guard(|| {
            self.live()?.shutdown = true;
            self.stream.shutdown();
            unsafe { self.queue.Shutdown() }
        })
    }
}

impl IMFMediaSourceEx_Impl for Source_Impl {
    fn GetSourceAttributes(&self) -> Result<IMFAttributes> {
        drop(self.live()?);
        Ok(self.attributes.clone())
    }

    fn GetStreamAttributes(&self, stream: u32) -> Result<IMFAttributes> {
        drop(self.live()?);
        if stream == 0 { Ok(self.stream.attributes.clone()) } else { Err(MF_E_INVALIDSTREAMNUMBER.into()) }
    }

    fn SetD3DManager(&self, _: Ref<IUnknown>) -> Result<()> {
        // Our frames are in normal memory, like those of a USB webcam.
        Err(E_NOTIMPL.into())
    }
}

impl IMFGetService_Impl for Source_Impl {
    fn GetService(&self, _: *const GUID, _: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() };
        Err(MF_E_UNSUPPORTED_SERVICE.into())
    }
}

/// Windows asks for this error from a camera without controls.
fn no_controls() -> Result<()> {
    Err(ERROR_SET_NOT_FOUND.to_hresult().into())
}

impl IKsControl_Impl for Source_Impl {
    fn KsProperty(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
        no_controls()
    }

    fn KsMethod(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
        no_controls()
    }

    fn KsEvent(&self, _: *const KSIDENTIFIER, _: u32, _: *mut c_void, _: u32, _: *mut u32) -> Result<()> {
        no_controls()
    }
}
