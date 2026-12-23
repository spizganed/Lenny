//! The logger: stderr and `lenny.log` in the data folder. `LENNY_LOG` sets
//! the level (`error` to `trace`), the default is `info`. Other crates show
//! from `warn` up.
//!
//! People paste the log into public issues, so [`redact`] cleans each line
//! before it is written.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use log::{LevelFilter, Log, Metadata, Record};

pub(crate) const FILE: &str = "lenny.log";
/// A bigger file moves to `lenny.log.old`.
const LIMIT: u64 = 1024 * 1024;

struct Logger {
    level: LevelFilter,
    file: Option<Mutex<LogFile>>,
}

impl Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        let ours = m.target().starts_with("lenny");
        m.level() <= if ours { self.level } else { self.level.min(LevelFilter::Warn) }
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S%.3f");
        let line = redact(&format!("{now} {} {}: {}", r.level(), r.target(), r.args()));
        // Not `eprintln!`: it panics when stderr is closed.
        let _ = writeln!(io::stderr(), "{line}");
        if let Some(file) = &self.file {
            file.lock().unwrap_or_else(|e| e.into_inner()).write(&line);
        }
    }

    fn flush(&self) {}
}

pub(crate) fn init(path: &Path) {
    let level = std::env::var("LENNY_LOG").ok().and_then(|v| v.parse().ok()).unwrap_or(LevelFilter::Info);
    let file = LogFile::open(path);
    let failed = file.as_ref().err().map(io::Error::to_string);
    if log::set_boxed_logger(Box::new(Logger { level, file: file.ok().map(Mutex::new) })).is_err() {
        return;
    }
    log::set_max_level(level);
    if let Some(e) = failed {
        log::error!("no log file: {e}");
    }
}

struct LogFile {
    path: PathBuf,
    file: File,
    /// Counted here, so a line costs no look at the disk.
    size: u64,
}

impl LogFile {
    fn open(path: &Path) -> io::Result<Self> {
        let file = crate::private_file().append(true).open(path)?;
        Ok(Self { path: path.into(), size: file.metadata()?.len(), file })
    }

    fn write(&mut self, line: &str) {
        if self.size > LIMIT {
            // After a failure too, or each line would try again.
            self.size = 0;
            if let Err(e) = self.rotate() {
                let _ = writeln!(self.file, "the log does not rotate: {e}");
            }
        }
        if writeln!(self.file, "{line}").is_ok() {
            self.size += line.len() as u64 + 1;
        }
    }

    /// Copies and empties the file. After a rename the crash handler and a
    /// second Lenny would go on in the old one.
    fn rotate(&self) -> io::Result<()> {
        // A second Lenny may have done it already.
        if std::fs::metadata(&self.path)?.len() > LIMIT {
            std::fs::copy(&self.path, self.path.with_extension("log.old"))?;
            // Windows cannot empty a file through a handle that only appends.
            OpenOptions::new().write(true).truncate(true).open(&self.path)?;
        }
        Ok(())
    }
}

/// `text` without what a public issue must not show: the home folder becomes
/// `~`, an IP address keeps only its kind, `lenny://` links and strings that
/// look like keys go. Names of phones and people are not found.
pub fn redact(text: &str) -> String {
    static HOME: OnceLock<Option<String>> = OnceLock::new();
    let home = HOME.get_or_init(|| {
        let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        std::env::var(name).ok().filter(|h| h.len() > 1)
    });
    let text = match home {
        Some(home) if cfg!(windows) => hide_windows_home(text, home),
        Some(home) => text.replace(home, "~"),
        None => text.to_string(),
    };
    let text = hide_links(&text);
    let text = words(&text, |c| c.is_ascii_hexdigit() || c == ':' || c == '.', hide_v6);
    let text = words(&text, |c| c.is_ascii_digit() || c == '.', hide_v4);
    words(&text, |c| c.is_ascii_alphanumeric() || "+/_=-".contains(c), hide_secret)
}

/// Compares char by char, ignoring case and the kind of slash, so a name
/// outside ASCII never splits a char. `\\`, as `{:?}` prints it, counts as one.
fn hide_windows_home(text: &str, home: &str) -> String {
    let fold = |c: char| if c == '/' { '\\' } else { c };
    let same = |a: char, b: char| fold(a).to_lowercase().eq(fold(b).to_lowercase());
    let matched = |s: &str| {
        let mut chars = s.char_indices().peekable();
        for h in home.chars() {
            let (_, c) = chars.next()?;
            if !same(c, h) {
                return None;
            }
            if c == '\\' {
                chars.next_if(|&(_, next)| next == '\\');
            }
        }
        Some(chars.next().map_or(s.len(), |(i, _)| i))
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let n = matched(rest);
        out.push(if n.is_some() { '~' } else { c });
        rest = &rest[n.unwrap_or(c.len_utf8())..];
    }
    out
}

/// A link holds a token, the addresses and the name of the computer.
fn hide_links(text: &str) -> String {
    let mut parts = text.split("lenny://");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        out += "lenny://...";
        let end = part.find(|c: char| c.is_whitespace() || "\"'`<>()".contains(c));
        out += &part[end.unwrap_or(part.len())..];
    }
    out
}

/// Gives each run of chars that `belongs` to `hide`, which returns a text to
/// put in its place. A run glued to a letter, as `d::f` in `std::fs`, is
/// left alone.
fn words(text: &str, belongs: impl Fn(char) -> bool, hide: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(&belongs) {
        out += &rest[..start];
        rest = &rest[start..];
        let end = rest.find(|c| !belongs(c)).unwrap_or(rest.len());
        let letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let glued = letter(out.chars().next_back()) || letter(rest[end..].chars().next());
        match hide(&rest[..end]) {
            Some(new) if !glued => out += &new,
            _ => out += &rest[..end],
        }
        rest = &rest[end..];
    }
    out + rest
}

fn hide_v6(run: &str) -> Option<String> {
    // The end of a sentence, or `address: text`.
    let word = run.trim_end_matches('.');
    let word = word.strip_suffix(':').filter(|w| !w.ends_with(':')).unwrap_or(word);
    let parts: Vec<_> = word.split(':').collect();
    // A MAC address or a fingerprint.
    if parts.len() >= 6 && parts.iter().all(|p| p.len() == 2) {
        return Some(run.replace(word, "xx:xx"));
    }
    let ip: Ipv6Addr = word.parse().ok()?;
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(run.replace(word, &kind_v4(v4)));
    }
    let kind = match ip.segments()[0] {
        _ if ip.is_loopback() || ip.is_unspecified() => return None,
        0xfe80..=0xfebf => "fe80::x",
        0xfc00..=0xfdff => "fd00::x",
        _ => "x::x",
    };
    Some(run.replace(word, kind))
}

fn hide_v4(run: &str) -> Option<String> {
    let word = run.trim_matches('.');
    Some(run.replace(word, &kind_v4(word.parse().ok()?)))
}

fn kind_v4(ip: Ipv4Addr) -> String {
    match ip.octets() {
        [127, ..] | [0, 0, 0, 0] | [255, 255, 255, 255] => return ip.to_string(),
        [192, 168, ..] => "192.168.x.x",
        [10, ..] => "10.x.x.x",
        [172, 16..=31, ..] => "172.16.x.x",
        [169, 254, ..] => "169.254.x.x",
        _ => "x.x.x.x",
    }
    .into()
}

/// Tokens, keys and fingerprints in base64 or hex: long, and the kind of
/// char changes all the time. Words and paths change it rarely.
fn hide_secret(run: &str) -> Option<String> {
    let kind = |c: u8| (c.is_ascii_digit(), c.is_ascii_uppercase());
    let random = |s: &str| {
        let changes =
            s.as_bytes().windows(2).filter(|w| w.iter().all(u8::is_ascii_alphanumeric) && kind(w[0]) != kind(w[1]));
        changes.count() * 4 >= s.len()
    };
    // `/` is in base64 and in paths, so a run is looked at in parts.
    let found = run.split('/').any(|part| part.len() >= 20 && random(part));
    found.then(|| {
        let parts = run.split('/').map(|part| if part.len() >= 4 && random(part) { "[secret]" } else { part });
        parts.collect::<Vec<_>>().join("/")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str, want: &str) {
        assert_eq!(redact(text), want);
    }

    fn same(text: &str) {
        clean(text, text);
    }

    #[test]
    fn addresses_keep_their_kind() {
        clean("phone at 192.0.2.23:47474.", "phone at x.x.x.x:47474.");
        clean("[192.0.2.5, 198.51.100.4]", "[x.x.x.x, x.x.x.x]");
        clean("from 203.0.113.9: closed", "from x.x.x.x: closed");
        let kinds = [
            ([192, 168, 1, 23], "192.168.x.x"),
            ([10, 0, 0, 5], "10.x.x.x"),
            ([172, 20, 10, 2], "172.16.x.x"),
            ([172, 32, 0, 1], "x.x.x.x"),
            ([169, 254, 3, 4], "169.254.x.x"),
        ];
        for (ip, kind) in kinds {
            assert_eq!(kind_v4(ip.into()), kind);
        }
        clean("[fe80::1c2b:3aff%wlan0]:47474", "[fe80::x%wlan0]:47474");
        clean("peer 2001:db8::8a2e:370:7334: gone", "peer x::x: gone");
        clean("::ffff:192.0.2.23 and fd12:3456::1", "x.x.x.x and fd00::x");
        clean("wlan0 a4:5e:60:c2:01:ff", "wlan0 xx:xx");
        same("listening on 0.0.0.0:47474, adb at 127.0.0.1:5037 and [::1]");
    }

    #[test]
    fn versions_times_and_paths_stay() {
        same("2026-12-23 22:41:07.123 INFO lenny_engine::decode: FFmpeg 9.1, driver 32.0.15.6094");
        same("at std::fs::File::open (/usr/lib/x86_64-linux-gnu/libpipewire-0.3.so.0)");
        same("H264_VAAPI 1920x1080 yuv420p10le Win32_System_Threading ERROR_ACCESS_DENIED");
        same("ffmpeg-next-9.1.0/src/codec/decoder/video.rs:123:45");
    }

    #[test]
    fn links_lose_everything() {
        clean(
            "code \"lenny://c?v=2&p=47474&f=abc&h=192.0.2.5&t=q&n=Ann%27s%20PC\" shown",
            "code \"lenny://...\" shown",
        );
    }

    #[test]
    fn keys_and_tokens_go() {
        clean("token=aB1aB1aB1aB1aB1aB1aB1", "[secret]");
        clean("f 3Zq9-Xw_81LkPmVb7TgRz2NcYh5JdQs6WtEa0UoKi4M end", "f [secret] end");
        clean("sha256 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08", "sha256 [secret]");
        clean("k aB3dE5gH7jK9mN1pQ3sT5v/xY7zA9b+C1=", "k [secret]/[secret]");
    }

    #[test]
    fn a_windows_home_matches_any_case_and_slash() {
        let hide = |text| hide_windows_home(text, r"C:\Users\İrem Öz");
        assert_eq!(hide(r"c:\users\İREM öz\Videos and C:/Users/İrem Öz/x ü"), r"~\Videos and ~/x ü");
        assert_eq!(hide(r#""C:\\Users\\İrem Öz\\Lenny""#), r#""~\\Lenny""#);
        assert_eq!(hide(r"C:\Users\İre"), r"C:\Users\İre");
    }

    #[test]
    fn a_full_log_moves_to_one_older_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, "a".repeat(LIMIT as usize)).unwrap();
        let mut log = LogFile::open(&path).unwrap();
        let mut crash = File::options().append(true).open(&path).unwrap();
        log.write("old");
        log.write("new");
        writeln!(crash, "crash").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\ncrash\n");
        assert!(std::fs::read_to_string(dir.path().join("lenny.log.old")).unwrap().ends_with("old\n"));
    }
}
