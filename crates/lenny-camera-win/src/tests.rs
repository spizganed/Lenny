//! Drives the DLL the way Windows does: class factory, activation, source reader.
//! Only an administrator may create the memory outside of a service, so run them as one.

use std::time::{Duration, Instant};

use lenny_camera::shared::{FORMATS, OWNER};
use lenny_camera::{Format, Frame};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use super::*;
use crate::memory::Mapping;
use crate::source::media_type;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

fn activate(owner: &str) -> IMFActivate {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
        let mut factory = std::ptr::null_mut();
        DllGetClassObject(&GUID::from_u128(CLSID), &IClassFactory::IID, &mut factory).unwrap();
        let activate: IMFActivate = IClassFactory::from_raw(factory).CreateInstance(None).unwrap();
        activate.SetString(&GUID::from_u128(OWNER), &HSTRING::from(owner)).unwrap();
        activate
    }
}

fn open(source: &IMFMediaSourceEx, format: Format) -> IMFSourceReader {
    unsafe {
        // The reader shuts the source down at its end.
        let reader = MFCreateSourceReaderFromMediaSource(source, None).unwrap();
        reader.SetCurrentMediaType(VIDEO, None, &media_type(format).unwrap()).unwrap();
        reader
    }
}

/// The next picture as NV12 without gaps.
fn read(reader: &IMFSourceReader) -> Vec<u8> {
    for _ in 0..10 {
        let (mut flags, mut sample) = (0, None);
        unsafe { reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample)) }.unwrap();
        assert_eq!(flags & MF_SOURCE_READERF_ERROR.0 as u32, 0);
        let Some(sample) = sample else { continue };
        unsafe {
            assert!(sample.GetSampleTime().unwrap() > 0 && sample.GetSampleDuration().unwrap() > 0);
            let buffer: IMF2DBuffer = sample.GetBufferByIndex(0).unwrap().cast().unwrap();
            let mut picture = vec![0; buffer.GetContiguousLength().unwrap() as usize];
            buffer.ContiguousCopyTo(&mut picture).unwrap();
            return picture;
        }
    }
    panic!("no sample");
}

#[test]
fn an_app_sees_the_card_then_frames_then_the_card() {
    let sid = lenny_camera::user().unwrap();
    let activate = activate(&sid);
    let source = || unsafe { activate.ActivateObject::<IMFMediaSourceEx>() }.unwrap();
    // Between two formats the camera is closed too shortly for Lenny to see it.
    let mut running = false;
    for format in FORMATS {
        let luma = (format.w * format.h) as usize;
        let w = format.w as usize;
        let mut lenny = lenny_camera::connect(&sid, format);
        assert_eq!(lenny.in_use(), running);
        let reader = open(&source(), format);
        let first = read(&reader);
        assert_eq!(first.len(), luma * 3 / 2);
        // Later rounds may still get the last frame of the round before.
        let dark = first[..luma].iter().all(|&v| v == 26) && first[luma..].iter().all(|&v| v == 128);
        assert!(running || dark);
        // Lenny looks for the memory only from time to time.
        std::thread::sleep(Duration::from_millis(260));
        assert!(lenny.in_use());
        running = true;

        // Lenny writes at the rate of the format, and the app gets that rate.
        let (count, start) = (format.fps * 2, Instant::now());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 0..count + format.fps {
                    let (y, uv) = (vec![50 + n as u8; luma], vec![90; luma / 2]);
                    let frame = Frame { y: &y, y_stride: w, uv: &uv, uv_stride: w };
                    lenny.write(&frame).unwrap();
                    let next = start + Duration::from_secs(1) * (n + 1) / format.fps;
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            });
            let mut before = 0;
            let mut different = 0;
            for _ in 0..count {
                let picture = read(&reader);
                assert!(picture[..luma].iter().all(|&v| v == picture[0]), "a mixed frame");
                different += u32::from(picture[0] != before);
                before = picture[0];
            }
            let rate = f64::from(count) / start.elapsed().as_secs_f64();
            println!("{format:?}: {rate:.1} samples per second, {different} of {count} different");
            assert!(rate < f64::from(format.fps) * 1.15);
        });
    }

    // Lenny is gone for more than a second.
    let reader = open(&source(), FORMATS[2]);
    std::thread::sleep(Duration::from_millis(2200));
    while read(&reader)[..1280 * 720].iter().all(|&v| v != 226) {}
    drop(reader);
    std::thread::sleep(Duration::from_millis(1300));
    assert!(!lenny_camera::connect(&sid, FORMATS[2]).in_use());
}

#[test]
fn a_source_after_its_shutdown_is_replaced() {
    let activate = activate("S-1-1-0");
    let source = || unsafe { activate.ActivateObject::<IMFMediaSourceEx>() }.unwrap();
    let first = source();
    assert_eq!(first, source());
    unsafe {
        first.Shutdown().unwrap();
        assert_eq!(first.Shutdown().unwrap_err().code(), MF_E_SHUTDOWN);
        assert_eq!(first.CreatePresentationDescriptor().unwrap_err().code(), MF_E_SHUTDOWN);
    }
    let second = source();
    assert_ne!(first, second);
    // No memory for a group, but the camera works.
    assert_eq!(read(&open(&second, FORMATS[2])).len(), 1280 * 720 * 3 / 2);
    assert_eq!(unsafe { second.Shutdown() }.unwrap_err().code(), MF_E_SHUTDOWN);
}

#[test]
fn memory_is_only_for_persons() {
    for sid in
        ["", "S-1-1-0", "S-1-5-11", "S-1-5-21-1;;;WD)(A", "S-1-5-21-1\u{e9}", &format!("S-1-5-21-{}", "1".repeat(200))]
    {
        assert!(Mapping::create(sid).is_none(), "{sid}");
    }
}
