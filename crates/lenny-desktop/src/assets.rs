//! Icons: Lucide (ISC), the set of the phone app.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

macro_rules! icons {
    ($($name:ident = $file:literal),* $(,)?) => {
        $(pub const $name: &str = concat!("lenny/", $file, ".svg");)*
        fn own(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("lenny/", $file, ".svg") => Some(include_bytes!(concat!("../assets/icons/", $file, ".svg"))),)*
                _ => None,
            }
        }
    };
}

icons! {
    USB = "usb", WIFI = "wifi", PHONE = "smartphone", CLOSE = "x", SETTINGS = "settings-2", LIGHT = "flashlight",
    SLIDERS = "sliders-horizontal", POWER = "power", TURN = "rotate-cw-square", MIRROR = "flip-horizontal-2",
    FRAME = "crop", VIDEO = "video", BATTERY = "battery-medium", CHARGING = "battery-charging",
    DOWNLOAD = "download", SCALE = "scale", REFRESH = "refresh-cw", GITHUB = "github", DONE = "circle-check",
    HEART = "heart", PAUSE = "pause", PLAY = "play", DOWN = "chevron-down", UP = "chevron-up", KEYS = "keyboard",
    PANEL = "panel-right", LOCK = "lock", INFO = "info",
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match own(path) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            // The window buttons of the kit.
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}
