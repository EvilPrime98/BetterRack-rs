use br_core::archive::Archives;
use br_core::config::Config;
use br_core::downloads::DownloadService;
use br_core::fs::LibraryFs;
use br_server::state::{AppState, NetOptions};
use br_server::wiki::LiveWiki;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::sync::Arc;
use tokio::runtime::Runtime;

pub struct LocalServer {
    port: u16,
    api_key: String,
    downloads: Arc<DownloadService>,
    _runtime: Runtime,
}

impl LocalServer {
    pub fn downloads(&self) -> Arc<DownloadService> {
        self.downloads.clone()
    }

    pub fn init_script(&self) -> String {
        let value = serde_json::json!({
            "url": format!("http://127.0.0.1:{}", self.port),
            "apiKey": self.api_key,
        });
        format!("window.__BR_LOCAL_SERVER__ = {value};")
    }
}

pub fn start(data_dir: &Path, fs: Arc<dyn LibraryFs>) -> Result<LocalServer, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(data_dir)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let api_key = uuid::Uuid::new_v4().simple().to_string();

    let config = Config {
        port,
        bind_addr: Ipv4Addr::LOCALHOST.to_string(),
        api_key: Some(api_key.clone()),
        log_level: "info".into(),
        seven_zip_path: None,
        data_dir: data_dir.to_path_buf(),
    };
    let archives = Archives::with_fs(None, fs).with_cache_dir(data_dir.join("cache"));
    let net = NetOptions {
        archives: Some(Arc::new(archives)),
        ..NetOptions::default()
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let wiki = LiveWiki::with_handle(br_wiki::WikiService::default(), runtime.handle().clone());
    let state = AppState::open_with(config, Arc::new(wiki), net)?;

    if let Err(e) = add_private_folder(data_dir, &state) {
        tracing::error!("could not add the default download folder: {e}");
    }
    let downloads = state.downloads.clone();

    let _guard = runtime.enter();
    state.spawn_rescan();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let router = br_server::app(state);
    runtime.spawn(async move {
        if let Err(e) = axum::serve(listener, router).await {
            tracing::error!("local server stopped: {e}");
        }
    });
    drop(_guard);
    Ok(LocalServer {
        port,
        api_key,
        downloads,
        _runtime: runtime,
    })
}

fn add_private_folder(data_dir: &Path, state: &AppState) -> Result<(), Box<dyn std::error::Error>> {
    let marker = data_dir.join("private_folder_added");
    if marker.exists() {
        return Ok(());
    }
    let settings = state.prefs.get_app_settings()?;
    if settings.download_dir.is_empty() {
        let folder = data_dir.join("downloads");
        std::fs::create_dir_all(&folder)?;
        let folder = folder.to_string_lossy().into_owned();
        let mut roots = settings.output_dirs;
        roots.push(folder.clone());
        let update = serde_json::json!({ "downloadDir": folder, "outputDirs": roots });
        if let Some(update) = update.as_object() {
            state.prefs.update_app_settings(update)?;
        }
    }
    std::fs::write(marker, "")?;
    Ok(())
}
