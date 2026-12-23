#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod connect;
mod demo;
mod live;
mod look;
mod panels;
mod parts;
mod prefs;
mod stage;
mod tools;

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px, size};

fn main() {
    // First: the engine starts this program again to try a GPU decoder, which may crash.
    lenny_engine::decoder_test();
    let demo = std::env::args().find_map(|a| a.strip_prefix("--demo").map(|k| k.trim_start_matches('=').to_string()));
    let dir = match &demo {
        // A demo must not touch the real settings.
        Some(_) => std::env::temp_dir().join("lenny-demo"),
        None => prefs::data_dir(),
    };
    gpui_kit::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        gpui_kit::init(cx);
        look::fonts(cx);
        let (tx, wakes) = async_channel::bounded(1);
        let wake: lenny_engine::Wake = Arc::new(move || {
            // Full: a wake is on its way already.
            let _ = tx.try_send(());
        });
        let engine = match &demo {
            Some(kind) => demo::Demo::start(kind, wake),
            None => lenny_engine::start(
                lenny_engine::Config {
                    data_dir: dir.clone(),
                    name: computer_name(),
                    app_version: env!("CARGO_PKG_VERSION").into(),
                    port: lenny_proto::PORT,
                },
                wake,
            ),
        };
        // `LENNY_SIZE=800x600`, for pictures of the window.
        let (w, h) = std::env::var("LENNY_SIZE")
            .ok()
            .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
            .unwrap_or((1120., 720.));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(w), px(h)), cx))),
            titlebar: Some(TitlebarOptions {
                title: Some("Lenny".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("io.github.spizganed.Lenny".into()),
            window_min_size: Some(size(px(380.), px(300.))),
            // The picture must run at full rate also when a call has the focus.
            inactive_frame_interval: None,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| app::Lenny::new(engine, wakes, dir, window, cx))
        })
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
    });
}

fn computer_name() -> String {
    gethostname::gethostname().into_string().ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "Computer".into())
}
