//! The PipeWire camera, for apps that do not read v4l2 devices.
//!
//! The thread of the node owns all PipeWire objects. [`Node::write`] leaves a frame and wakes it.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::properties::properties;
use pw::spa::param::ParamType;
use pw::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
use pw::spa::param::video::VideoFormat;
use pw::spa::pod::{Object, Pod, Property, Value, serialize::PodSerializer};
use pw::spa::sys;
use pw::spa::utils::{Direction, Fraction, Id, Rectangle, SpaTypes};
use pw::stream::{Stream, StreamFlags, StreamState};

use crate::{Error, Format, Frame, frame};

enum Message {
    Frame,
    Quit,
}

pub struct Node {
    name: String,
    format: Format,
    shared: Arc<Shared>,
    thread: Option<(JoinHandle<()>, pw::channel::Sender<Message>)>,
    next_try: Instant,
}

struct Shared {
    /// NV12 without gaps.
    picture: Mutex<Vec<u8>>,
    reading: AtomicBool,
}

type Ready = mpsc::Sender<Result<(), String>>;

impl Node {
    pub fn open(name: &str, format: Format) -> Result<Self, Error> {
        let mut picture = vec![16; (format.w * format.h) as usize];
        picture.resize(picture.len() * 3 / 2, 128);
        let mut node = Self {
            name: name.into(),
            format,
            shared: Arc::new(Shared { picture: Mutex::new(picture), reading: AtomicBool::new(false) }),
            thread: None,
            next_try: Instant::now(),
        };
        let ready = node.start();
        match ready.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => Ok(node),
            Ok(Err(e)) => Err(Error::Failed(format!("PipeWire does not take the camera: {e}"))),
            Err(_) => Err(Error::Failed("PipeWire does not answer".into())),
        }
    }

    fn start(&mut self) -> mpsc::Receiver<Result<(), String>> {
        self.stop();
        self.next_try = Instant::now() + Duration::from_secs(5);
        let (ready, answer) = mpsc::channel();
        let (messages, inbox) = pw::channel::channel();
        let (name, format, shared) = (self.name.clone(), self.format, self.shared.clone());
        let thread = std::thread::Builder::new().name("lenny-pipewire".into()).spawn(move || {
            if let Err(e) = run(&name, format, &shared, &ready, inbox) {
                let _ = ready.send(Err(e.to_string()));
            }
            shared.reading.store(false, Relaxed);
        });
        // Without a thread `ready` is gone, and the caller sees that.
        self.thread = thread.ok().map(|thread| (thread, messages));
        answer
    }

    fn stop(&mut self) {
        if let Some((thread, messages)) = self.thread.take() {
            let _ = messages.send(Message::Quit);
            let _ = thread.join();
        }
    }

    pub fn write(&mut self, frame: &Frame) -> Result<(), Error> {
        let Format { w, h, .. } = self.format;
        frame.check(w, h)?;
        // PipeWire started again, for example after an update.
        if self.thread.as_ref().is_none_or(|(thread, _)| thread.is_finished()) && Instant::now() >= self.next_try {
            self.start();
        }
        if let Some((_, messages)) = self.thread.as_ref().filter(|_| self.in_use()) {
            let mut picture = self.shared.picture.lock().unwrap_or_else(PoisonError::into_inner);
            let (y, uv) = picture.split_at_mut((w * h) as usize);
            frame::fit(frame, (w, h), (w, h), y, uv);
            drop(picture);
            let _ = messages.send(Message::Frame);
        }
        Ok(())
    }

    pub fn in_use(&self) -> bool {
        self.shared.reading.load(Relaxed)
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(
    name: &str,
    format: Format,
    shared: &Arc<Shared>,
    ready: &Ready,
    inbox: pw::channel::Receiver<Message>,
) -> Result<(), pw::Error> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let quit = mainloop.clone();
    let _core = core
        .add_listener_local()
        .error(move |id, _, _, _| {
            if id == pw::core::PW_ID_CORE {
                quit.quit();
            }
        })
        .register();

    // Browsers list a node only with this role, a name and a description.
    let properties = properties! {
        *pw::keys::MEDIA_CLASS => "Video/Source",
        *pw::keys::MEDIA_ROLE => "Camera",
        *pw::keys::NODE_NAME => "lenny-camera",
        *pw::keys::NODE_DESCRIPTION => name,
    };
    let stream = pw::stream::StreamRc::new(core, name, properties)?;
    let (quit, told, state) = (mainloop.clone(), ready.clone(), shared.clone());
    let _stream = stream
        .add_local_listener_with_user_data(shared.clone())
        .state_changed(move |_, _, _, new| {
            state.reading.store(new == StreamState::Streaming, Relaxed);
            match new {
                StreamState::Paused => drop(told.send(Ok(()))),
                StreamState::Error(e) => {
                    let _ = told.send(Err(e));
                    quit.quit();
                }
                _ => {}
            }
        })
        .process(move |stream, shared| fill(stream, format, shared))
        .register()?;

    let (format_param, buffers_param) = (format_param(format), buffers_param(format));
    let params = [&format_param, &buffers_param].map(|bytes| Pod::from_bytes(bytes).expect("a whole pod"));
    // Driver: our frames set the pace, not a sound card.
    stream.connect(Direction::Output, None, StreamFlags::DRIVER | StreamFlags::MAP_BUFFERS, &mut { params })?;

    let (quit, sender) = (mainloop.clone(), stream.clone());
    let _inbox = inbox.attach(mainloop.loop_(), move |message| match message {
        Message::Frame => drop(sender.trigger_process()),
        Message::Quit => quit.quit(),
    });
    mainloop.run();
    Ok(())
}

/// Puts the newest picture into a buffer of the reader. Without a free buffer the frame is lost for it.
fn fill(stream: &Stream, format: Format, shared: &Shared) {
    let Some(mut buffer) = stream.dequeue_buffer() else { return };
    let Some(data) = buffer.datas_mut().first_mut() else { return };
    let picture = shared.picture.lock().unwrap_or_else(PoisonError::into_inner);
    let size = match data.data().and_then(|target| target.get_mut(..picture.len())) {
        Some(target) => {
            target.copy_from_slice(&picture);
            picture.len() as u32
        }
        None => 0,
    };
    let chunk = data.chunk_mut();
    *chunk.offset_mut() = 0;
    *chunk.stride_mut() = format.w as i32;
    *chunk.size_mut() = size;
}

fn pod(kind: SpaTypes, id: ParamType, properties: Vec<Property>) -> Vec<u8> {
    let object = Value::Object(Object { type_: kind.as_raw(), id: id.as_raw(), properties });
    let (cursor, _) = PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &object).expect("memory is enough");
    cursor.into_inner()
}

fn format_param(Format { w, h, fps }: Format) -> Vec<u8> {
    let id = |key: FormatProperties, value| Property::new(key.as_raw(), Value::Id(Id(value)));
    pod(
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        vec![
            id(FormatProperties::MediaType, MediaType::Video.as_raw()),
            id(FormatProperties::MediaSubtype, MediaSubtype::Raw.as_raw()),
            id(FormatProperties::VideoFormat, VideoFormat::NV12.as_raw()),
            Property::new(FormatProperties::VideoSize.as_raw(), Value::Rectangle(Rectangle { width: w, height: h })),
            Property::new(FormatProperties::VideoFramerate.as_raw(), Value::Fraction(Fraction { num: fps, denom: 1 })),
            id(FormatProperties::VideoColorRange, sys::SPA_VIDEO_COLOR_RANGE_16_235),
            id(FormatProperties::VideoColorMatrix, sys::SPA_VIDEO_COLOR_MATRIX_BT709),
            id(FormatProperties::VideoTransferFunction, sys::SPA_VIDEO_TRANSFER_BT709),
            id(FormatProperties::VideoColorPrimaries, sys::SPA_VIDEO_COLOR_PRIMARIES_BT709),
        ],
    )
}

fn buffers_param(Format { w, h, .. }: Format) -> Vec<u8> {
    let int = |key, value| Property::new(key, Value::Int(value));
    pod(
        SpaTypes::ObjectParamBuffers,
        ParamType::Buffers,
        vec![
            int(sys::SPA_PARAM_BUFFERS_blocks, 1),
            int(sys::SPA_PARAM_BUFFERS_size, (w * h * 3 / 2) as i32),
            int(sys::SPA_PARAM_BUFFERS_stride, w as i32),
            int(sys::SPA_PARAM_BUFFERS_dataType, 1 << sys::SPA_DATA_MemFd | 1 << sys::SPA_DATA_MemPtr),
        ],
    )
}
