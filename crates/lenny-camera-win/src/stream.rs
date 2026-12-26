//! The video stream. Windows asks for samples, and a thread of the stream answers each request when it is time.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lenny_camera::Format;
use lenny_camera::shared::Target;
use windows::Win32::Foundation::{E_UNEXPECTED, S_OK};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::{GUID, IUnknown, Interface, Ref, Result, implement};

use crate::guard;
use crate::memory::Mapping;
use crate::source::{events, media_type};

/// More open requests than this are a mistake of the caller.
const REQUESTS: usize = 64;
/// Samples that apps may hold at the same time.
const SAMPLES: u32 = 10;

#[implement(IMFMediaStream2)]
pub struct Stream {
    descriptor: IMFStreamDescriptor,
    pub attributes: IMFAttributes,
    shared: Arc<Shared>,
}

/// What the thread also needs.
struct Shared {
    queue: IMFMediaEventQueue,
    /// SID of the user of this camera.
    owner: Option<String>,
    state: Mutex<State>,
    changed: Condvar,
}

// SAFETY: the objects of Media Foundation in here may be used from every thread, and the rest has a lock.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

struct State {
    /// Number of the current run. A thread of another run ends itself.
    run: u64,
    running: bool,
    shutdown: bool,
    format: Format,
    /// The tokens of the requests.
    requests: VecDeque<Option<IUnknown>>,
    /// Windows wants the way back to the source. The shutdown breaks this circle.
    source: Option<IMFMediaSource>,
}

impl Stream {
    pub fn new(
        descriptor: IMFStreamDescriptor,
        attributes: IMFAttributes,
        owner: Option<String>,
        format: Format,
    ) -> Result<Self> {
        let state = State {
            run: 0,
            running: false,
            shutdown: false,
            format,
            requests: VecDeque::with_capacity(REQUESTS),
            source: None,
        };
        let queue = unsafe { MFCreateEventQueue()? };
        let shared = Arc::new(Shared { queue, owner, state: Mutex::new(state), changed: Condvar::new() });
        Ok(Self { descriptor, attributes, shared })
    }

    pub fn set_source(&self, source: IMFMediaSource) {
        self.shared.lock().source = Some(source);
    }

    pub fn event(&self, kind: MF_EVENT_TYPE) -> Result<()> {
        let time = PROPVARIANT::from(unsafe { MFGetSystemTime() });
        unsafe { self.shared.queue.QueueEventParamVar(kind.0 as u32, &GUID::zeroed(), S_OK, &time) }
    }

    pub fn start(&self, format: Format) -> Result<()> {
        // The preparation is not under the lock, so a slow start never holds a request.
        let allocator: IMFVideoSampleAllocatorEx = unsafe {
            let mut out = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut out)?;
            IMFVideoSampleAllocatorEx::from_raw(out)
        };
        unsafe { allocator.InitializeSampleAllocator(SAMPLES, &media_type(format)?)? };
        // Without memory the camera still works and shows the card. That is so in the process of Lenny, where
        // Windows also loads this DLL, but which may not create the memory.
        let memory = self.shared.owner.as_deref().and_then(Mapping::create);

        let mut state = self.shared.live()?;
        let run = state.run + 1;
        let worker = Worker { shared: self.shared.clone(), run, format, allocator, memory };
        std::thread::Builder::new().name("lenny-camera".into()).spawn(move || worker.work())?;
        state.requests.clear();
        (state.run, state.running, state.format) = (run, true, format);
        self.shared.changed.notify_all();
        Ok(())
    }

    /// False if it did not run.
    pub fn stop(&self) -> bool {
        self.shared.lock().stop(&self.shared.changed)
    }

    pub fn shutdown(&self) {
        let source = {
            let mut state = self.shared.lock();
            state.stop(&self.shared.changed);
            state.shutdown = true;
            state.source.take()
        };
        // Not under the lock: it can be the last reference.
        drop(source);
        let _ = unsafe { self.shared.queue.Shutdown() };
    }
}

impl State {
    fn stop(&mut self, changed: &Condvar) -> bool {
        self.run += 1;
        self.requests.clear();
        changed.notify_all();
        std::mem::replace(&mut self.running, false)
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The state, or an error after the shutdown.
    fn live(&self) -> Result<MutexGuard<'_, State>> {
        let state = self.lock();
        if state.shutdown { Err(MF_E_SHUTDOWN.into()) } else { Ok(state) }
    }
}

events!(Stream_Impl, this => this.shared.queue);

impl IMFMediaStream_Impl for Stream_Impl {
    fn GetMediaSource(&self) -> Result<IMFMediaSource> {
        self.shared.live()?.source.clone().ok_or_else(|| MF_E_SHUTDOWN.into())
    }

    fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
        drop(self.shared.live()?);
        Ok(self.descriptor.clone())
    }

    fn RequestSample(&self, token: Ref<IUnknown>) -> Result<()> {
        guard(|| {
            let mut state = self.shared.live()?;
            if !state.running {
                return Err(MF_E_MEDIA_SOURCE_WRONGSTATE.into());
            }
            if state.requests.len() == REQUESTS {
                return Err(MF_E_NOTACCEPTING.into());
            }
            state.requests.push_back(token.cloned());
            self.shared.changed.notify_all();
            Ok(())
        })
    }
}

impl IMFMediaStream2_Impl for Stream_Impl {
    fn SetStreamState(&self, value: MF_STREAM_STATE) -> Result<()> {
        guard(|| {
            let (running, format) = {
                let state = self.shared.live()?;
                (state.running, state.format)
            };
            match value {
                MF_STREAM_STATE_RUNNING if running => Ok(()),
                MF_STREAM_STATE_RUNNING => self.start(format),
                MF_STREAM_STATE_STOPPED => {
                    self.stop();
                    Ok(())
                }
                _ => Err(MF_E_INVALID_STATE_TRANSITION.into()),
            }
        })
    }

    fn GetStreamState(&self) -> Result<MF_STREAM_STATE> {
        let running = self.shared.live()?.running;
        Ok(if running { MF_STREAM_STATE_RUNNING } else { MF_STREAM_STATE_STOPPED })
    }
}

/// The thread of one run.
struct Worker {
    shared: Arc<Shared>,
    run: u64,
    format: Format,
    allocator: IMFVideoSampleAllocatorEx,
    memory: Option<Mapping>,
}

// SAFETY: as for `Shared`.
unsafe impl Send for Worker {}

fn now() -> u64 {
    unsafe { GetTickCount64() }
}

impl Worker {
    fn work(self) {
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Err(e) = guard(|| self.answer()) {
            let queue = &self.shared.queue;
            let _ = unsafe {
                queue.QueueEventParamVar(MEError.0 as u32, &GUID::zeroed(), e.code(), &PROPVARIANT::default())
            };
        }
        let _ = unsafe { self.allocator.UninitializeSampleAllocator() };
        if com.is_ok() {
            unsafe { CoUninitialize() };
        }
    }

    fn answer(&self) -> Result<()> {
        let Format { w, h, fps } = self.format;
        let interval = Duration::from_secs(1) / fps;
        let start = Instant::now();
        let (mut last, mut seen) = (None::<Instant>, None);
        if let Some(memory) = &self.memory {
            memory.start(w, h, now());
        }
        loop {
            if let Some(memory) = &self.memory {
                memory.alive(now());
            }
            {
                let state = self.shared.lock();
                if state.run != self.run {
                    return Ok(());
                }
                if state.requests.is_empty() {
                    // Not longer, because the app must see the sign of life.
                    drop(self.shared.changed.wait_timeout(state, Duration::from_millis(250)));
                    continue;
                }
            }
            let newest = self.memory.as_ref().and_then(|memory| memory.newest(w, h, now()));
            let repeats = newest.is_some() && newest == seen;
            let gap = match newest {
                // Lenny is there but has no new frame: the last one again, before the app thinks the camera hangs.
                Some(_) if repeats => Duration::from_millis(250),
                // Frames arrive a bit early or late. A quarter of tolerance keeps each of them.
                Some(_) => interval * 3 / 4,
                None => interval,
            };
            let wait = last.map_or(Duration::ZERO, |last| gap.saturating_sub(last.elapsed()));
            if !wait.is_zero() {
                std::thread::sleep(if repeats { wait.min(Duration::from_millis(2)) } else { wait });
                continue;
            }
            // The words only after a while: at the start Lenny needs a moment to see that the camera is open.
            let words = start.elapsed() > Duration::from_secs(2);
            let sample = match unsafe { self.allocator.AllocateSample() } {
                Ok(sample) if self.fill(&sample, newest, words)? => sample,
                Err(e) if e.code() != MF_E_SAMPLEALLOCATOR_EMPTY => return Err(e),
                // The apps hold all samples, or Lenny changed the frame meanwhile.
                _ => {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                }
            };

            let mut state = self.shared.lock();
            if state.run != self.run {
                return Ok(());
            }
            let Some(token) = state.requests.pop_front() else { continue };
            unsafe {
                sample.SetSampleTime(MFGetSystemTime())?;
                sample.SetSampleDuration((interval.as_nanos() / 100) as i64)?;
                match token {
                    Some(token) => sample.SetUnknown(&MFSampleExtension_Token, &token)?,
                    // The sample was used before.
                    None => drop(sample.DeleteItem(&MFSampleExtension_Token)),
                }
                self.shared.queue.QueueEventParamUnk(MEMediaSample.0 as u32, &GUID::zeroed(), S_OK, &sample)?;
            }
            (last, seen) = (Some(Instant::now()), newest);
        }
    }

    /// Puts frame `newest` into the sample, or the card if there is none. False if the frame changed meanwhile.
    fn fill(&self, sample: &IMFSample, newest: Option<u64>, words: bool) -> Result<bool> {
        let (w, h) = (self.format.w as usize, self.format.h as usize);
        unsafe {
            let buffer = sample.GetBufferByIndex(0)?;
            let picture: IMF2DBuffer2 = buffer.cast()?;
            let (mut first, mut start) = (std::ptr::null_mut(), std::ptr::null_mut());
            let (mut pitch, mut length) = (0, 0);
            picture.Lock2DSize(MF2DBuffer_LockFlags_Write, &mut first, &mut pitch, &mut start, &mut length)?;
            let stride = usize::try_from(pitch).unwrap_or(0);
            let room = length as usize - (first as usize).saturating_sub(start as usize).min(length as usize);
            let good = !first.is_null() && stride >= w && stride * h * 3 / 2 <= room;
            let whole = good && {
                let y = std::slice::from_raw_parts_mut(first, stride * h);
                let uv = std::slice::from_raw_parts_mut(first.add(stride * h), stride * h / 2);
                let target = Target { y, uv, stride };
                match (newest, &self.memory) {
                    (Some(n), Some(memory)) => memory.read(n, self.format.w, self.format.h, target),
                    _ => {
                        card(target, w, words);
                        true
                    }
                }
            };
            picture.Unlock2D()?;
            if !good {
                return Err(E_UNEXPECTED.into());
            }
            buffer.SetCurrentLength(picture.GetContiguousLength()?)?;
            Ok(whole)
        }
    }
}

/// "Lenny is not running", grey, one byte per pixel.
const WORDS: &[u8; 640 * 120] = include_bytes!("card.gray");

/// A dark picture with the words in the middle.
fn card(target: Target, w: usize, words: bool) {
    let Target { y, uv, stride } = target;
    y.fill(26);
    uv.fill(128);
    if words {
        let h = y.len() / stride;
        let rows = y.chunks_exact_mut(stride).skip((h - 120) / 2);
        for (row, words) in rows.zip(WORDS.as_chunks::<640>().0) {
            for (y, &grey) in row[(w - 640) / 2..].iter_mut().zip(words) {
                *y = (26 + usize::from(grey) * 200 / 255) as u8;
            }
        }
    }
}
