//! Lenny without its window: the tray icon, one Lenny at a time, the start
//! with the computer.

use std::fs::{self, File};
use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
#[cfg(not(windows))]
use std::time::Duration;

use async_channel::Sender;
use gpui_kit::App;
use lenny_support::update::InstallKind;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

/// The argument of the start with the computer: no window, only the tray icon.
pub const HIDDEN: &str = "--hidden";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ask {
    Show,
    Quit,
}

/// Open while this Lenny is the only one.
static LOCK: Mutex<Option<File>> = Mutex::new(None);

/// `false`: Lenny runs already, and shows its window now.
pub fn only_one(dir: &Path, asks: Sender<Ask>) -> io::Result<bool> {
    let lock = lock(dir, asks)?;
    let first = lock.is_some();
    *LOCK.lock().unwrap_or_else(PoisonError::into_inner) = lock;
    Ok(first)
}

/// The version that an update put in the place of this one.
pub fn restart(cx: &mut App) {
    // The new one must not take this one for a Lenny that runs.
    LOCK.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(program) = InstallKind::here().program()
        && let Err(e) = Command::new(&program).spawn()
    {
        log::error!("cannot start {}: {e}", program.display());
    }
    cx.quit();
}

fn lock(dir: &Path, asks: Sender<Ask>) -> io::Result<Option<File>> {
    fs::create_dir_all(dir)?;
    // Two files: on Windows nobody else can read a locked one.
    let (lock, port) = (File::create(dir.join("lock"))?, dir.join("port"));
    if lock.try_lock().is_err() {
        let port = fs::read_to_string(port)?.trim().parse::<u16>().map_err(io::Error::other)?;
        TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        return Ok(None);
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    fs::write(port, listener.local_addr()?.port().to_string())?;
    thread::Builder::new().name("one".into()).spawn(move || {
        // A connection says all there is to say.
        for _ in listener.incoming().flatten() {
            let _ = asks.send_blocking(Ask::Show);
        }
    })?;
    Ok(Some(lock))
}

static TRAY: AtomicBool = AtomicBool::new(false);

/// Without a tray icon nothing would show that Lenny still runs.
pub fn has_tray() -> bool {
    TRAY.load(SeqCst)
}

pub fn tray(asks: Sender<Ask>) {
    let run = move || match icon_on_tray(asks) {
        Ok(_icon) => {
            TRAY.store(true, SeqCst);
            wait();
        }
        Err(e) => log::warn!("no tray icon: {e}"),
    };
    if let Err(e) = thread::Builder::new().name("tray".into()).spawn(run) {
        log::warn!("no tray icon: {e}");
    }
}

fn icon_on_tray(asks: Sender<Ask>) -> Result<tray_icon::TrayIcon, Box<dyn std::error::Error>> {
    let (open, quit) = (MenuItem::new("Open Lenny", true, None), MenuItem::new("Quit", true, None));
    let menu = Menu::new();
    menu.append_items(&[&open, &quit])?;
    let (quit, clicked) = (quit.id().clone(), asks.clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = asks.send_blocking(if *e.id() == quit { Ask::Quit } else { Ask::Show });
    })));
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = clicked.send_blocking(Ask::Show);
        }
    }));
    let icon = TrayIconBuilder::new()
        .with_id("lenny")
        .with_title("Lenny")
        .with_tooltip("Lenny")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(Icon::from_rgba(mark(), SIDE as u32, SIDE as u32)?);
    Ok(icon.build()?)
}

const SIDE: usize = 64;

/// The logo in RGBA, in the 940 units of `parts::paint_mark`.
fn mark() -> Vec<u8> {
    const FINE: usize = 4;
    let colour = |x: f32, y: f32| -> Option<[u8; 3]> {
        let corner = |x: f32, y: f32, arm: f32| (x < 62. && y < arm) || (y < 62. && x < arm);
        let (right, down) = (940. - x, 940. - y);
        let ring = ((x - 470.).hypot(y - 470.) - 262.).abs() < 31.;
        if ring || corner(x, down, 470.) {
            Some([59, 130, 246])
        } else if corner(x, y, 274.) || corner(right, y, 274.) || corner(right, down, 274.) {
            Some([243, 245, 248])
        } else {
            None
        }
    };
    let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
    for i in 0..SIDE * SIDE {
        let (mut sum, mut hits) = ([0; 3], 0);
        for j in 0..FINE * FINE {
            let at = |big: usize, small: usize| ((big * FINE + small) as f32 + 0.5) * 940. / (SIDE * FINE) as f32;
            if let Some(c) = colour(at(i % SIDE, j % FINE), at(i / SIDE, j / FINE)) {
                hits += 1;
                sum.iter_mut().zip(c).for_each(|(s, c)| *s += c as usize);
            }
        }
        rgba.extend(sum.map(|s| (s / hits.max(1)) as u8));
        rgba.push((hits * 255 / (FINE * FINE)) as u8);
    }
    rgba
}

/// The icon lives as long as its thread, which on Windows also has to handle its messages.
fn wait() {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, TranslateMessage};
        let mut message = MSG::default();
        // SAFETY: `message` is a valid place for one message of this thread.
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    #[cfg(not(windows))]
    loop {
        thread::sleep(Duration::MAX);
    }
}

/// This program. An AppImage runs from a folder that is another one each time.
fn program() -> io::Result<PathBuf> {
    std::env::var_os("APPIMAGE").map_or_else(std::env::current_exe, |p| Ok(p.into()))
}

/// Makes the system start Lenny at login, or not. Also after an update, which may have moved the program.
#[cfg(not(windows))]
pub fn autostart(on: bool) -> io::Result<()> {
    let from = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let config = from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")));
    let dir = config.ok_or(io::ErrorKind::NotFound)?.join("autostart");
    let path = dir.join("io.github.spizganed.Lenny.desktop");
    if !on {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(dir)?;
    fs::write(path, entry(&program()?.to_string_lossy()))
}

#[cfg(not(windows))]
fn entry(program: &str) -> String {
    // The rules of the Desktop Entry spec: quoted, and escaped twice.
    let mut quoted = String::new();
    for c in program.chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(["\\\\", c.encode_utf8(&mut [0; 4])]),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=Lenny\nIcon=io.github.spizganed.Lenny\nExec=\"{quoted}\" {HIDDEN}\n"
    )
}

#[cfg(windows)]
pub fn autostart(on: bool) -> io::Result<()> {
    let run = windows_registry::CURRENT_USER.create(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    if on {
        run.set_string("Lenny", format!("\"{}\" {HIDDEN}", program()?.display()))?;
    } else if run.get_string("Lenny").is_ok() {
        run.remove_value("Lenny")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_lenny_shows_the_first() {
        let dir = std::env::temp_dir().join(format!("lenny-one-{}", std::process::id()));
        let (tx, asks) = async_channel::unbounded();
        let first = lock(&dir, tx.clone()).unwrap();
        assert!(first.is_some());
        assert!(lock(&dir, tx.clone()).unwrap().is_none());
        assert_eq!(asks.recv_blocking(), Ok(Ask::Show));
        drop(first);
        assert!(lock(&dir, tx).unwrap().is_some(), "a dead Lenny holds nothing");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_mark_has_a_blue_lower_left_corner() {
        let m = mark();
        let at = |x: usize, y: usize| &m[(y * SIDE + x) * 4..][..4];
        assert_eq!(at(1, SIDE - 2), [59, 130, 246, 255]);
        assert_eq!(at(SIDE - 2, 1), [243, 245, 248, 255]);
        assert_eq!(at(SIDE / 2, SIDE / 2)[3], 0);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_strange_path_stays_one_word() {
        let e = entry("/home/a b/$x/100%/lenny");
        assert!(e.contains("Exec=\"/home/a b/\\\\$x/100%%/lenny\" --hidden\n"), "{e}");
    }
}
