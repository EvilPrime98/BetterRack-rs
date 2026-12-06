use crate::saf::Saf;
use serde::Deserialize;
use std::sync::Arc;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, State, Wry};

struct Picker(PluginHandle<Wry>);

#[derive(Deserialize)]
struct Picked {
    uri: Option<String>,
}

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("folder-picker")
        .setup(|app, api| {
            let handle = api.register_android_plugin("dev.betterrack.android", "FolderPickerPlugin")?;
            app.manage(Picker(handle));
            Ok(())
        })
        .build()
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle, saf: State<'_, Arc<Saf>>) -> Result<Option<String>, String> {
    let picked: Picked = app
        .state::<Picker>()
        .0
        .run_mobile_plugin_async("pickFolder", ())
        .await
        .map_err(|e| e.to_string())?;
    let Some(uri) = picked.uri else { return Ok(None) };
    let saf = saf.inner().clone();
    tauri::async_runtime::spawn_blocking(move || saf.add(&uri))
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
        .map_err(|e| e.to_string())
}
