#![cfg(target_os = "android")]

mod picker;
mod saf;
mod server;

use tauri::{Manager, WebviewWindowBuilder};

#[tauri::mobile_entry_point]
pub fn run() {
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(br_server::server_info::LogTee)
        .init();
    tauri::Builder::default()
        .plugin(picker::init())
        .invoke_handler(tauri::generate_handler![picker::pick_folder])
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let saf = saf::Saf::load(&data_dir);
            let server = server::start(&data_dir, saf.fs())?;
            let script = server.init_script();
            app.manage(saf);
            app.manage(server);

            let config = app.config().app.windows[0].clone();
            WebviewWindowBuilder::from_config(app.handle(), &config)?
                .initialization_script(script)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running BetterRack");
}
