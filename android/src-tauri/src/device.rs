use br_core::downloads::DownloadService;
use br_core::jobs::JobState;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Wry};

#[derive(Clone)]
struct Device(PluginHandle<Wry>);

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("device")
        .setup(|app, api| {
            let handle = api.register_android_plugin("dev.betterrack.android", "DevicePlugin")?;
            app.manage(Device(handle));
            Ok(())
        })
        .build()
}

async fn run<T: DeserializeOwned>(app: AppHandle, command: &str, payload: Value) -> Result<T, String> {
    app.state::<Device>()
        .0
        .run_mobile_plugin_async(command, payload)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    run::<Value>(app, "openUrl", json!({ "url": url })).await.map(drop)
}

#[derive(Deserialize)]
struct Saved {
    saved: bool,
}

#[tauri::command]
pub async fn save_file(app: AppHandle, url: String, name: String) -> Result<bool, String> {
    let result: Saved = run(app, "saveFile", json!({ "url": url, "name": name })).await?;
    Ok(result.saved)
}

#[derive(Deserialize)]
struct Key {
    key: String,
}

#[tauri::command]
pub async fn load_server_key(app: AppHandle) -> Result<String, String> {
    let result: Key = run(app, "loadKey", json!({})).await?;
    Ok(result.key)
}

#[tauri::command]
pub async fn save_server_key(app: AppHandle, key: String) -> Result<(), String> {
    run::<Value>(app, "saveKey", json!({ "key": key })).await.map(drop)
}

pub fn keep_alive(app: &AppHandle, downloads: Arc<DownloadService>) {
    let device = app.state::<Device>().inner().clone();
    std::thread::spawn(move || {
        let mut shown = 0;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let active = downloads
                .list()
                .iter()
                .filter(|j| matches!(j.state, JobState::Queued | JobState::Running))
                .count();
            if active == shown {
                continue;
            }
            let text = match active {
                0 => None,
                1 => Some("Downloading 1 comic".to_string()),
                n => Some(format!("Downloading {n} comics")),
            };
            match device
                .0
                .run_mobile_plugin::<Value>("keepAlive", json!({ "text": text }))
            {
                Ok(_) => shown = active,
                Err(e) => tracing::warn!("keep-alive service: {e}"),
            }
        }
    });
}
