#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod background;
mod cat;
mod connect;
mod demo;
mod help;
mod live;
mod look;
mod obs;
mod panels;
mod parts;
mod play;
mod prefs;
mod puppet;
mod settings;
mod stage;
mod tools;

use std::path::Path;
use std::sync::Arc;

use async_channel::Receiver;
use background::Ask;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px, size};
use lenny_engine::Engine;

fn main() {
    // First: the engine starts this program again to try a GPU decoder, which may crash.
    lenny_engine::decoder_test();
    let demo = std::env::args().find_map(|a| a.strip_prefix("--demo").map(|k| k.trim_start_matches('=').to_string()));
    let dir = match &demo {
        // A demo must not touch the real settings.
        Some(_) => std::env::temp_dir().join("lenny-demo"),
        None => prefs::data_dir(),
    };
    let (ask, asks) = async_channel::unbounded();
    let first = demo.is_some() || {
        let first = background::only_one(&dir, ask.clone());
        if matches!(first, Ok(false)) {
            return;
        }
        first.is_ok()
    };
    // Until the end of `main`: without it the next start takes this exit for a crash.
    let _running = demo.is_none().then(|| lenny_support::start(&dir));
    if !first {
        log::warn!("cannot tell if Lenny runs twice");
    }
    let real = demo.is_none();
    let hidden = std::env::args().any(|a| a == background::HIDDEN);
    // `on_window_closed` below decides: Lenny can stay in the tray.
    let app = gpui_kit::application().with_assets(assets::Assets).with_quit_mode(QuitMode::Explicit);
    app.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        look::fonts(cx);
        let (tx, wakes) = async_channel::bounded(1);
        let wake: lenny_engine::Wake = Arc::new(move || {
            // Full: a wake is on its way already.
            let _ = tx.try_send(());
        });
        let engine = match &demo {
            Some(kind) => demo::Demo::start(kind, wake),
            None => {
                background::tray(ask);
                if prefs::Prefs::load(&dir).autostart
                    && let Err(e) = background::autostart(true)
                {
                    log::warn!("start with the computer: {e}");
                }
                lenny_engine::start(
                    lenny_engine::Config {
                        data_dir: dir.clone(),
                        name: computer_name(),
                        app_version: env!("CARGO_PKG_VERSION").into(),
                        port: lenny_proto::PORT,
                    },
                    wake,
                )
            }
        };
        let folder = dir.clone();
        cx.on_window_closed(move |cx, _| {
            let stay = background::has_tray() && prefs::Prefs::load(&folder).stay;
            if cx.windows().is_empty() && !stay {
                cx.quit();
            }
        })
        .detach();
        if !hidden {
            open(&engine, &wakes, &dir, real, cx);
        }
        cx.spawn(async move |cx| {
            while let Ok(ask) = asks.recv().await {
                cx.update(|cx| match (ask, cx.windows().first()) {
                    (Ask::Quit, _) => cx.quit(),
                    (Ask::Show, Some(window)) => {
                        let _ = window.update(cx, |_, window, _| window.activate_window());
                    }
                    (Ask::Show, None) => open(&engine, &wakes, &dir, real, cx),
                });
            }
        })
        .detach();
    });
}

fn open(engine: &Arc<dyn Engine>, wakes: &Receiver<()>, dir: &Path, real: bool, cx: &mut App) {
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
    let (engine, wakes, dir) = (engine.clone(), wakes.clone(), dir.to_owned());
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| app::Lenny::new(engine, wakes, dir, real, window, cx))
    })
    .detach_and_log_err(cx);
}

fn computer_name() -> String {
    gethostname::gethostname().into_string().ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "Computer".into())
}
