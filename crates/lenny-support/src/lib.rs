//! What the desktop app needs around its main job: log, crash records, the
//! problem report, updates and the facts of the About page.

use std::fs::{DirBuilder, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub mod about;
pub mod crash;
pub mod log;
mod report;
mod system;
pub mod update;

pub use report::{issue_url, report};

/// Set by [`start`].
static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Starts the log and the crash records in `data_dir`. Call it first in
/// `main` and hold the result until `main` ends: without it the next start
/// takes the exit for a crash.
#[must_use = "dropping it right away marks a clean exit"]
pub fn start(data_dir: &Path) -> crash::Guard {
    let made = make_dir(data_dir);
    let _ = DIR.set(data_dir.to_path_buf());
    // Before the first new line: it reads what the last run left in the log.
    let (guard, last) = crash::begin(data_dir);
    crate::log::init(&data_dir.join(crate::log::FILE));
    if let Err(e) = made {
        ::log::error!("no data folder {}: {e}", data_dir.display());
    }
    ::log::info!("Lenny {} started, {}, {}", about::VERSION, update::InstallKind::here(), system::os());
    if let Some(last) = last {
        ::log::warn!("the last run ended badly: {last}");
    }
    crash::catch(&data_dir.join(crate::log::FILE));
    guard
}

/// Readable by its owner only.
fn make_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(dir)
}

/// Options for a new file that only its owner can read.
fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.create(true);
    options
}
