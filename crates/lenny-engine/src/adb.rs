//! USB: the phone connects to its own port 47474 and `adb reverse` carries it
//! here. Speaks to the adb server that runs, never replaces or stops it.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use lenny_proto::PORT;

use crate::Usb;
use crate::engine::Shared;
use crate::probe::no_window;
use crate::tls::lock;

const SERVER: ([u8; 4], u16) = ([127, 0, 0, 1], 5037);

/// Follows plugging in and out until the engine stops.
pub fn watch(shared: &Shared, port: u16) {
    // Once: a user who stops the server does not want it back.
    let mut may_start = true;
    while !shared.stopping() {
        let usb = match track(shared, port) {
            Err(e) if e.kind() == ErrorKind::ConnectionRefused => match find() {
                None => Usb::NoAdb,
                Some(adb) if std::mem::take(&mut may_start) => {
                    log::info!("USB: starting the adb server");
                    start(&adb);
                    continue;
                }
                Some(_) => Usb::Nothing,
            },
            _ => Usb::Nothing,
        };
        show(shared, usb);
        shared.sleep(Duration::from_secs(5));
    }
}

fn track(shared: &Shared, port: u16) -> io::Result<()> {
    let mut adb = connect()?;
    // The engine closes it to stop this thread.
    *lock(&shared.adb) = Some(adb.try_clone()?);
    if shared.stopping() {
        return Ok(());
    }
    ask(&mut adb, "host:track-devices-l")?;
    let mut ready: Vec<String> = vec![];
    loop {
        let list = read_text(&mut adb)?;
        let phones: Vec<Device> = list.lines().filter_map(Device::parse).collect();
        ready.retain(|serial| phones.iter().any(|d| d.serial == *serial && d.state == "device"));
        for d in phones.iter().filter(|d| d.state == "device") {
            if !ready.iter().any(|serial| serial == d.serial) {
                match reverse(d.serial, port) {
                    Ok(()) => ready.push(d.serial.into()),
                    Err(e) => log::warn!("adb reverse on {}: {e}", d.name),
                }
            }
        }
        let usb = if let Some(d) = phones.iter().find(|d| ready.iter().any(|serial| serial == d.serial)) {
            Usb::Ready { name: d.name.clone() }
        } else if phones.iter().any(|d| d.state == "unauthorized") {
            Usb::Unauthorized
        } else {
            Usb::Nothing
        };
        show(shared, usb);
    }
}

fn show(shared: &Shared, usb: Usb) {
    if shared.with(|i| std::mem::replace(&mut i.snap.usb, usb.clone()) != usb) {
        log::info!("USB: {usb:?}");
    }
}

fn reverse(serial: &str, port: u16) -> io::Result<()> {
    let mut adb = connect()?;
    adb.set_read_timeout(Some(Duration::from_secs(5)))?;
    ask(&mut adb, &format!("host:transport:{serial}"))?;
    ask(&mut adb, &format!("reverse:forward:tcp:{PORT};tcp:{port}"))?;
    // The first answer is for the request, this one for its result.
    okay(&mut adb)
}

fn connect() -> io::Result<TcpStream> {
    TcpStream::connect_timeout(&SocketAddr::from(SERVER), Duration::from_secs(2))
}

fn ask(adb: &mut (impl Read + Write), request: &str) -> io::Result<()> {
    adb.write_all(format!("{:04x}{request}", request.len()).as_bytes())?;
    okay(adb)
}

fn okay(adb: &mut impl Read) -> io::Result<()> {
    let mut status = [0; 4];
    adb.read_exact(&mut status)?;
    match &status {
        b"OKAY" => Ok(()),
        b"FAIL" => Err(io::Error::other(read_text(adb)?)),
        _ => Err(ErrorKind::InvalidData.into()),
    }
}

/// Four hex digits, then as many bytes.
fn read_text(adb: &mut impl Read) -> io::Result<String> {
    let mut len = [0; 4];
    adb.read_exact(&mut len)?;
    let len = std::str::from_utf8(&len).ok().and_then(|s| usize::from_str_radix(s, 16).ok());
    let mut text = vec![0; len.ok_or(ErrorKind::InvalidData)?];
    adb.read_exact(&mut text)?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

#[derive(Debug, PartialEq)]
struct Device<'a> {
    serial: &'a str,
    state: &'a str,
    name: String,
}

impl<'a> Device<'a> {
    /// `None` for emulators and phones on wireless debugging: they are not on USB.
    fn parse(line: &'a str) -> Option<Self> {
        let mut words = line.split_whitespace();
        let (serial, state) = (words.next()?, words.next()?);
        if serial.starts_with("emulator-") || serial.contains([':', '.']) {
            return None;
        }
        let name = words.find_map(|w| w.strip_prefix("model:")).unwrap_or("Phone").replace('_', " ");
        Some(Self { serial, state, name })
    }
}

fn find() -> Option<PathBuf> {
    let env = |name, below: &str| std::env::var_os(name).map(|v| PathBuf::from(v).join(below));
    let sdks = [
        env("ANDROID_HOME", ""),
        env("ANDROID_SDK_ROOT", ""),
        env("LOCALAPPDATA", "Android/Sdk"),
        env("HOME", "Android/Sdk"),
    ];
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(sdks.into_iter().flatten().map(|sdk| sdk.join("platform-tools")))
        .map(|dir| dir.join(if cfg!(windows) { "adb.exe" } else { "adb" }))
        .find(|p| p.is_file())
}

fn start(adb: &PathBuf) {
    let mut command = Command::new(adb);
    command.arg("start-server").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    no_window(&mut command);
    if let Err(e) = command.status() {
        log::warn!("adb start-server: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_list() {
        let list = "1A2B3C  device usb:1-2 product:oriole model:Pixel_6 device:oriole transport_id:3\n\
                    9Z      unauthorized usb:1-3 transport_id:4\n\
                    192.0.2.9:5555 device product:x model:X device:x transport_id:5\n\
                    adb-1A2B._adb-tls-connect._tcp device product:x model:X\n\
                    emulator-5554 device product:sdk model:sdk transport_id:6\n\n";
        let found: Vec<_> = list.lines().filter_map(Device::parse).collect();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], Device { serial: "1A2B3C", state: "device", name: "Pixel 6".into() });
        assert_eq!(found[1].state, "unauthorized");
    }

    #[test]
    fn answers() {
        assert!(okay(&mut &b"OKAY"[..]).is_ok());
        assert_eq!(okay(&mut &b"FAIL0005no go"[..]).unwrap_err().to_string(), "no go");
        assert!(okay(&mut &b"what"[..]).is_err());
        assert!(read_text(&mut &b"zzzz"[..]).is_err());
        assert_eq!(read_text(&mut &b"0000"[..]).unwrap(), "");
    }
}
