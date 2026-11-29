// No console window behind the GUI in release builds on Windows.
#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod api;
mod app;
mod assets;
mod model;
mod platform;
mod route;
mod runtime;
mod state;
mod ui;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, point,
    prelude::*, px, size,
};

use crate::app::AppRoot;
use crate::assets::Assets;
use crate::ui::theme;

fn main() {
    // SAFETY: the first thing the process does, so no other thread exists yet.
    unsafe { platform::webview::prepare_rendering() };

    // Held until `main` returns so buffered log lines are flushed.
    let _log_guard = platform::logging::init();

    // With tabs on there is one process: a later launch hands its file to the running one and exits.
    let mut instance = None;
    if state::prefs::Prefs::load().local_tabs {
        match platform::instance::claim(app::cli_path().as_deref()) {
            Ok(server) => instance = server,
            Err(()) => return,
        }
    }

    gpui_ce_platform::application()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            theme::register_fonts(cx);
            app::bind_keys(cx);

            // Closing the last window quits (dropping the root kills the server sidecar).
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            // 1240×950, min 900×600, frameless on win/linux with custom controls (macOS: inset
            // titlebar with native traffic lights).
            let bounds = Bounds::centered(None, size(px(1240.0), px(950.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.0), px(600.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("BetterRack".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(12.0), px(20.0))),
                }),
                window_decorations: Some(WindowDecorations::Client),
                app_id: Some("betterrack".into()),
                ..Default::default()
            };
            let _ = theme::bg_chrome();
            let root = cx
                .open_window(options, |window, cx| cx.new(|cx| AppRoot::new(window, cx)))
                .unwrap();
            if let Some(mut server) = instance.take() {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                runtime::spawn(async move {
                    while let Some(path) = server.next().await {
                        if tx.send(path).is_err() {
                            break;
                        }
                    }
                });
                cx.spawn(async move |cx| {
                    while let Some(path) = rx.recv().await {
                        let _ = root
                            .update(cx, |root, window, cx| root.open_forwarded(path, window, cx));
                    }
                })
                .detach();
            }
            cx.activate(true);
        });
}
