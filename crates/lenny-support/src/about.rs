//! The facts of the About page.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB: &str = "https://github.com/spizganed/Lenny";
pub const RELEASES: &str = "https://github.com/spizganed/Lenny/releases";
pub const ISSUES: &str = "https://github.com/spizganed/Lenny/issues";
pub const KOFI: &str = "https://ko-fi.com/spizganed";

/// What Lenny is made of, with the licence texts.
pub const LICENCES: &[(&str, &str)] = &[
    ("Lenny: GPL-3.0", include_str!("../../../LICENSE")),
    ("FFmpeg: GPL-2.0 or later", include_str!("../licences/FFmpeg.txt")),
    ("Inter, font: OFL 1.1", include_str!("../../../android/licenses/Inter-OFL.txt")),
    ("Space Grotesk, font: OFL 1.1", include_str!("../../../android/licenses/SpaceGrotesk-OFL.txt")),
    ("Lucide, icons: ISC", include_str!("../licences/Lucide-ISC.txt")),
    ("Rust libraries", include_str!("../licences/rust.txt")),
];
