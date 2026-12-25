//! What the window remembers: `window.json` in the data folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::look::Theme;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: Theme,
    /// The first start is over.
    pub guided: bool,
    /// Closing the window leaves Lenny in the tray.
    pub stay: bool,
    /// The cat in the window. The one in the calls belongs to the phone.
    pub cat: bool,
    /// The controls beside the picture.
    pub panel: bool,
    /// Start with the computer.
    pub autostart: bool,
    /// Look for updates once a day.
    pub updates: bool,
    /// When that was, in seconds since 1970.
    pub looked: u64,
    /// The version the user put off.
    pub later: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            guided: false,
            stay: true,
            cat: true,
            panel: true,
            autostart: false,
            updates: true,
            looked: 0,
            later: String::new(),
        }
    }
}

impl Prefs {
    pub fn load(dir: &Path) -> Self {
        std::fs::read(dir.join("window.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let done = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(dir.join("window.json"), serde_json::to_vec(self).unwrap_or_default()));
        if let Err(e) = done {
            log::warn!("window.json: {e}");
        }
    }
}

pub fn data_dir() -> PathBuf {
    let from = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        return from("LOCALAPPDATA").unwrap_or_else(std::env::temp_dir).join("Lenny");
    }
    from("XDG_DATA_HOME")
        .or_else(|| Some(from("HOME")?.join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("lenny")
}
