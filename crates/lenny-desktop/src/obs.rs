//! The OBS plugin of an AppImage. The Windows installer puts it in place by itself.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// In the image, and where OBS looks for it.
fn places() -> Option<(PathBuf, PathBuf)> {
    let from = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let ours = from("APPDIR")?.join("usr/share/lenny/obs/lenny-obs.so");
    let config = from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")))?;
    ours.is_file().then(|| (ours, config.join("obs-studio/plugins/lenny-obs/bin/64bit/lenny-obs.so")))
}

/// The plugin is in OBS. `None`: this Lenny has none to give.
pub fn state() -> Option<bool> {
    places().map(|(_, theirs)| theirs.is_file())
}

pub fn install() -> io::Result<()> {
    let (ours, theirs) = places().ok_or(io::ErrorKind::NotFound)?;
    copy(&ours, &theirs)
}

/// After an update of Lenny the plugin has to be the new one too.
pub fn refresh() {
    if let Some((ours, theirs)) = places()
        && theirs.is_file()
        && fs::read(&ours).ok() != fs::read(&theirs).ok()
    {
        log::info!("OBS plugin updated: {:?}", copy(&ours, &theirs));
    }
}

/// OBS may have the old file open, so it is replaced and not written over.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let new = to.with_extension("new");
    fs::create_dir_all(to.parent().ok_or(io::ErrorKind::NotFound)?)?;
    fs::copy(from, &new)?;
    fs::rename(new, to)
}
