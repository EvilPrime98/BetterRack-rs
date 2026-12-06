use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebBookmark {
    pub url: String,
    pub title: String,
}

pub struct WebBookmarks {
    items: Vec<WebBookmark>,
    file: Option<PathBuf>,
}

impl WebBookmarks {
    pub fn load() -> Self {
        let file = dirs::config_dir().map(|d| d.join("BetterRack").join("browser_bookmarks.json"));
        let items = file
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { items, file }
    }

    pub fn items(&self) -> &[WebBookmark] {
        &self.items
    }

    pub fn contains(&self, url: &str) -> bool {
        self.items.iter().any(|b| b.url == url)
    }

    pub fn add(&mut self, url: String, title: String) {
        if self.contains(&url) {
            return;
        }
        self.items.push(WebBookmark { url, title });
        self.save();
    }

    pub fn remove(&mut self, url: &str) {
        self.items.retain(|b| b.url != url);
        self.save();
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.items)
            && let Err(e) = std::fs::write(file, json)
        {
            tracing::warn!("could not save bookmarks to {}: {e}", file.display());
        }
    }
}
