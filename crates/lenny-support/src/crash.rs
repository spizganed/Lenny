//! Crash records. A panic of the main thread, a fatal signal and an unhandled
//! Windows exception (a graphics driver, FFmpeg) leave a line `crash: pid ...`
//! in the log. The next start finds that the last run did not end well, and
//! turns the line into a [`Crash`] for the window to show. A process that was
//! only killed leaves no line, so nobody is told.

use std::fmt::{self, Write as _};
use std::fs::File;
use std::io::{Read, Seek, Write as _};
use std::path::Path;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const RUNNING: &str = "lenny.running";
const RECORD: &str = "last-crash.json";
/// Enough for the backtrace of a panic.
const LINES: usize = 60;
/// A panic in a callback of the system leaves a second one behind it, with a backtrace of its own.
const SEARCHED: usize = 4 * LINES;

static LOG: OnceLock<File> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Crash {
    /// UTC.
    pub time: String,
    /// The Lenny that crashed.
    pub version: String,
    /// What the crash left in the log.
    pub line: String,
    /// The log up to that line.
    pub log: String,
}

/// The last crash, until [`dismiss`].
pub fn last() -> Option<Crash> {
    serde_json::from_slice(&std::fs::read(crate::DIR.get()?.join(RECORD)).ok()?).ok()
}

/// The user has seen it.
pub fn dismiss() {
    if let Some(dir) = crate::DIR.get() {
        let _ = std::fs::remove_file(dir.join(RECORD));
    }
}

/// Marks a running Lenny: a locked file with its pid and version. The lock
/// ends with the process, however it ends.
pub struct Guard(Option<File>);

impl Drop for Guard {
    fn drop(&mut self) {
        // A panic of `main` is on its way through here.
        if let Some(file) = self.0.as_ref().filter(|_| !std::thread::panicking()) {
            let _ = file.set_len(0);
            // A child process that just starts can still hold a copy of the file.
            let _ = file.unlock();
        }
    }
}

/// Also returns what the last run left behind, if it did not end well.
pub(crate) fn begin(dir: &Path) -> (Guard, Option<String>) {
    let file = crate::private_file().read(true).write(true).truncate(false).open(dir.join(RUNNING));
    // Without the lock another Lenny runs, and the mark is its own.
    let Some(mut file) = file.ok().filter(|f| f.try_lock().is_ok()) else { return (Guard(None), None) };
    let mut old = String::new();
    let _ = file.read_to_string(&mut old);
    let last = old.split_once(' ').map(|(pid, version)| match record(dir, pid, version) {
        Some(line) => line,
        None => format!("pid {pid} was killed"),
    });
    let _ = file.set_len(0);
    let _ = file.rewind();
    let _ = write!(file, "{} {}", std::process::id(), crate::about::VERSION);
    (Guard(Some(file)), last)
}

/// Writes the record if the log shows a crash of `pid`. Returns its line.
fn record(dir: &Path, pid: &str, version: &str) -> Option<String> {
    let path = dir.join(crate::log::FILE);
    // A crash can cut a char in two.
    let log = String::from_utf8_lossy(&std::fs::read(&path).ok()?).into_owned();
    let lines: Vec<&str> = log.lines().collect();
    let key = format!("crash: pid {pid} ");
    // The first one is the cause.
    let (at, line) = (lines.len().saturating_sub(SEARCHED)..lines.len())
        .find_map(|i| Some((i, lines[i][lines[i].find(&key)?..].to_string())))?;
    let tail = &lines[(at + 1).saturating_sub(LINES)..=at];
    let crash = Crash {
        time: std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| jiff::Timestamp::try_from(t).ok())
            .map(|t| t.strftime("%Y-%m-%d %H:%M:%S UTC").to_string())
            .unwrap_or_default(),
        version: version.into(),
        line: line.clone(),
        log: tail.join("\n"),
    };
    let json = serde_json::to_vec(&crash).unwrap_or_default();
    // A record that cannot be written is still in the log.
    let _ =
        crate::private_file().write(true).truncate(true).open(dir.join(RECORD)).and_then(|mut f| f.write_all(&json));
    Some(line)
}

/// From now on, a crash of this process leaves its line.
pub(crate) fn catch(log: &Path) {
    if let Ok(file) = crate::private_file().append(true).open(log) {
        let _ = LOG.set(file);
    }
    std::panic::set_hook(Box::new(|info| {
        log::error!("{info}\n{}", std::backtrace::Backtrace::force_capture());
        // A panic elsewhere ends only its thread.
        if std::thread::current().name() == Some("main") {
            log::error!("crash: pid {} {}", std::process::id(), info.to_string().replace('\n', " "));
        }
    }));
    sys::install();
}

/// A place for `write!` in a broken process, which must not allocate.
struct Line {
    bytes: [u8; 256],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self { bytes: [0; 256], len: 0 }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(self.bytes.len() - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

#[cfg(unix)]
mod sys {
    use std::os::fd::AsRawFd;

    use super::*;

    /// Only calls what is safe in a signal handler.
    extern "C" fn on_signal(signal: libc::c_int) {
        let mut line = Line::new();
        // SAFETY: async-signal-safe.
        let _ = writeln!(line, "crash: pid {} signal {signal}", unsafe { libc::getpid() });
        if let Some(log) = LOG.get() {
            // SAFETY: the file stays open for the life of the process.
            unsafe { libc::write(log.as_raw_fd(), line.as_bytes().as_ptr().cast(), line.as_bytes().len()) };
        }
        // SAFETY: takes the default action, as without us.
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }

    pub fn install() {
        for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGABRT] {
            // SAFETY: a zeroed sigaction is valid, and the handler has the right type. SA_ONSTACK: Rust gives each
            // of its threads a second stack, so an overflow of the first one is caught too.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as usize;
                action.sa_flags = libc::SA_NODEFER | libc::SA_RESETHAND | libc::SA_ONSTACK;
                libc::sigemptyset(&mut action.sa_mask);
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(windows)]
mod sys {
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};
    use windows::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
        GetModuleHandleExW,
    };
    use windows::core::PCWSTR;

    use super::*;

    pub fn install() {
        // SAFETY: the filter has the right type.
        unsafe { SetUnhandledExceptionFilter(Some(filter)) };
    }

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        const EXECUTE_HANDLER: i32 = 1;
        // SAFETY: Windows passes valid pointers, null is checked.
        let record = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) };
        let (code, address) = record.map_or((0, 0), |r| (r.ExceptionCode.0, r.ExceptionAddress as usize));
        let mut line = Line::new();
        let _ = write!(line, "crash: pid {} exception {code:#010x}", std::process::id());
        module(address, &mut line);
        let _ = writeln!(line);
        if let Some(mut log) = LOG.get() {
            let _ = log.write_all(line.as_bytes());
        }
        EXECUTE_HANDLER
    }

    /// Adds ` in <file>+<offset>`: which driver or library it was.
    fn module(address: usize, line: &mut Line) {
        let mut module = HMODULE::default();
        let mut path = [0u16; 260];
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        // SAFETY: the address is only looked up.
        let len = unsafe {
            if GetModuleHandleExW(flags, PCWSTR(address as *const u16), &mut module).is_err() {
                return;
            }
            GetModuleFileNameW(Some(module), &mut path) as usize
        };
        let path = &path[..len];
        let name = path.iter().rposition(|&c| c == u16::from(b'\\')).map_or(0, |i| i + 1);
        let _ = line.write_str(" in ");
        for c in char::decode_utf16(path[name..].iter().copied()) {
            let _ = line.write_char(c.unwrap_or('?'));
        }
        let _ = write!(line, "+{:#x}", address - module.0 as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_crash_line_makes_a_record() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let running = dir.join(RUNNING);
        assert_eq!(begin(dir).1, None);
        assert_eq!(std::fs::read_to_string(&running).unwrap(), "", "a clean exit");

        std::fs::write(&running, "42 2.0.0").unwrap();
        std::fs::write(dir.join(crate::log::FILE), "x INFO started\ncrash: pid 4 signal 6\n").unwrap();
        assert_eq!(begin(dir).1.unwrap(), "pid 42 was killed");
        assert!(!dir.join(RECORD).exists());

        std::fs::write(&running, "42 2.0.0").unwrap();
        std::fs::write(dir.join(crate::log::FILE), "one\ncrash: pid 42 signal 11\nmore\ncrash: pid 42 cannot unwind\n")
            .unwrap();
        let (guard, last) = begin(dir);
        assert_eq!(last.unwrap(), "crash: pid 42 signal 11");
        let crash: Crash = serde_json::from_slice(&std::fs::read(dir.join(RECORD)).unwrap()).unwrap();
        assert_eq!((&*crash.version, &*crash.line), ("2.0.0", "crash: pid 42 signal 11"));
        assert!(crash.time.ends_with("UTC") && crash.log == "one\ncrash: pid 42 signal 11");

        // A second Lenny does not take the mark of the first.
        assert!(begin(dir).0.0.is_none());
        drop(guard);
        assert_eq!(begin(dir).1, None);
    }

    /// Runs this test again as a process that crashes.
    #[cfg(unix)]
    #[test]
    fn a_real_crash_shows_at_the_next_start() {
        const ENV: &str = "LENNY_TEST_CRASH";
        if let Some(dir) = std::env::var_os(ENV) {
            let _guard = crate::start(Path::new(&dir));
            // SAFETY: the crash is the point.
            unsafe { libc::raise(libc::SIGSEGV) };
        }
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash::tests::a_real_crash_shows_at_the_next_start"])
            .env(ENV, dir.path())
            .output()
            .unwrap()
            .status;
        assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), Some(libc::SIGSEGV));
        assert!(begin(dir.path()).1.unwrap().ends_with("signal 11"));
    }
}
