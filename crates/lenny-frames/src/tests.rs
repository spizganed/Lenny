use std::convert::Infallible;
use std::time::Instant;

use super::*;

const SOON: Duration = Duration::from_millis(20);

/// Each test has its own memory.
fn name(test: &str) -> String {
    format!("Lenny-test-{}-{test}", std::process::id())
}

fn pair(test: &str) -> (Reader, Writer) {
    let reader = Reader::new_as(&name(test)).unwrap();
    (reader, Writer::open_as(&name(test)).unwrap())
}

fn write(writer: &mut Writer, size: (u32, u32), value: u8) {
    let draw = |y: &mut [u8], uv: &mut [u8]| {
        y.fill(value);
        uv.fill(value);
        Ok::<_, Infallible>(())
    };
    writer.write(size, now(), draw).unwrap();
}

fn holds(p: &Picture, (w, h): (u32, u32), value: u8) -> bool {
    let (y, uv) = p.planes();
    let n = (w * h) as usize;
    (p.w, p.h, y.len(), uv.len()) == (w, h, n, n / 2) && y.iter().chain(uv).all(|&v| v == value)
}

#[test]
fn nothing_exists_without_a_reader() {
    let name = name("none");
    assert!(Writer::open_as(&name).is_err());
    let (a, b) = (Reader::new_as(&name).unwrap(), Reader::new_as(&name).unwrap());
    drop(a);
    assert!(Writer::open_as(&name).is_ok(), "one reader is left");
    drop(b);
    assert!(Writer::open_as(&name).is_err(), "the last one removes it");
}

#[test]
fn a_silent_reader_counts_as_gone() {
    let (mut reader, writer) = pair("silent");
    assert!(writer.in_use());
    reader.mapping.header().reader.store(now() - ALIVE.as_nanos() as u64, Relaxed);
    assert!(!writer.in_use() && Writer::open_as(&name("silent")).is_err());
    reader.next(&mut Picture::default(), Duration::ZERO);
    assert!(writer.in_use());
}

#[test]
fn the_size_can_change_with_every_picture() {
    let (mut reader, mut writer) = pair("size");
    let mut p = Picture::default();
    assert!(!reader.next(&mut p, SOON));
    for (i, size) in [(1920, 1080), (1080, 1920), (4096, 2160), (2, 2), (640, 480)].into_iter().enumerate() {
        write(&mut writer, size, i as u8);
        assert!(reader.next(&mut p, SOON) && holds(&p, size, i as u8), "{size:?}");
        assert!(!reader.next(&mut p, SOON), "each picture comes once");
    }
    for size in [(0, 0), (641, 480), (8192, 8192), (u32::MAX - 1, 2)] {
        write(&mut writer, size, 9);
        assert!(!reader.next(&mut p, Duration::ZERO), "{size:?}");
    }
}

#[test]
fn two_readers_see_the_same() {
    let (mut a, mut writer) = pair("two");
    let mut b = Reader::new_as(&name("two")).unwrap();
    let wait = |reader: &mut Reader| {
        let (start, mut p) = (Instant::now(), Picture::default());
        assert!(reader.next(&mut p, Duration::from_secs(10)) && holds(&p, (64, 64), 7));
        assert!(start.elapsed() < Duration::from_secs(5), "a new picture wakes the reader");
    };
    std::thread::scope(|s| {
        s.spawn(|| wait(&mut a));
        s.spawn(|| wait(&mut b));
        std::thread::sleep(Duration::from_millis(100));
        write(&mut writer, (64, 64), 7);
    });
}

#[test]
fn a_writer_that_dies_does_no_harm() {
    let (mut reader, mut writer) = pair("dies");
    let mut p = Picture::default();
    write(&mut writer, (64, 64), 1);
    assert!(reader.next(&mut p, SOON));
    let half = |y: &mut [u8], _: &mut [u8]| {
        y[..100].fill(2);
        Err(())
    };
    writer.write((64, 64), now(), half).unwrap_err();
    drop(writer);
    assert!(!reader.next(&mut p, SOON) && holds(&p, (64, 64), 1));
    let mut writer = Writer::open_as(&name("dies")).unwrap();
    for value in 3..9 {
        write(&mut writer, (64, 64), value);
        assert!(reader.next(&mut p, SOON) && holds(&p, (64, 64), value));
    }
}

#[test]
fn a_fast_writer_never_gives_a_torn_picture() {
    let (mut reader, mut writer) = pair("torn");
    let sizes = [(1280, 720), (720, 1280), (640, 480)];
    std::thread::scope(|s| {
        s.spawn(move || (0..=600).for_each(|i| write(&mut writer, sizes[i % 3], (i % 251) as u8)));
        let (mut p, mut whole) = (Picture::default(), 0);
        while reader.seen < 601 {
            if reader.next(&mut p, SOON) {
                assert!(sizes.contains(&(p.w, p.h)) && holds(&p, (p.w, p.h), p.planes().0[0]));
                whole += 1;
            }
        }
        assert!(whole > 0);
    });
}

#[test]
fn damaged_memory_is_refused() {
    let (mut reader, mut writer) = pair("damaged");
    let mut p = Picture::default();
    let mapping = Mapping::open(&name("damaged")).unwrap();
    let header = mapping.header();
    write(&mut writer, (64, 64), 1);
    let slot = &header.slots[1];
    for (w, h) in [(0, 0), (63, 64), (64, 16386), (16384, 16384), (u32::MAX, u32::MAX), (1 << 31, 1 << 31)] {
        slot.w.store(w, Relaxed);
        slot.h.store(h, Relaxed);
        reader.seen = 0;
        assert!(!reader.next(&mut p, Duration::ZERO), "{w}x{h}");
    }
    // Garbage everywhere.
    unsafe { mapping.at().write_bytes(0xff, HEADER) };
    assert!(!reader.next(&mut p, Duration::ZERO));
    // The next pictures repair it.
    for value in 1..5 {
        write(&mut writer, (64, 64), value);
        assert!(reader.next(&mut p, SOON) && holds(&p, (64, 64), value));
    }
}
