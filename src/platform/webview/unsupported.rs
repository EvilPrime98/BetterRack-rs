use std::path::Path;

use gpui::Window;

use super::{Events, Frame};

pub fn available() -> bool {
    false
}

pub fn create(_: &Window, _: &Path, _: Events) -> Result<(), String> {
    Err("The Browser page is only available on Windows.".into())
}

pub enum WebView {}

impl WebView {
    pub async fn install_blocker(&self, _: &Path, _: bool) -> Result<(), String> {
        match *self {}
    }
    pub async fn set_blocking(&self, _: bool) -> Result<(), String> {
        match *self {}
    }
    pub fn open_blocker_settings(&self) {
        match *self {}
    }
    pub fn navigate(&self, _: &str) {
        match *self {}
    }
    pub fn back(&self) {
        match *self {}
    }
    pub fn forward(&self) {
        match *self {}
    }
    pub fn reload(&self) {
        match *self {}
    }
    pub fn page(&self) -> Option<(String, String)> {
        match *self {}
    }
    pub async fn run_script(&self, _: &str) -> Result<String, String> {
        match *self {}
    }
    pub async fn loaded_resource(&self, _: &str) -> Result<String, String> {
        match *self {}
    }
    pub fn release_resources(&self) {
        match *self {}
    }
    pub fn apply(&self, _: Frame, _: bool) {
        match *self {}
    }
    pub fn focus(&self) {
        match *self {}
    }
    pub fn release_focus(&self) {
        match *self {}
    }
    pub fn parent_minimized(&self) -> bool {
        match *self {}
    }
    pub fn parent_moved(&self) {
        match *self {}
    }
}

pub enum PendingDownload {}

impl PendingDownload {
    pub fn url(&self) -> &str {
        match *self {}
    }
    pub fn file_name(&self) -> &str {
        match *self {}
    }
    pub fn accept(
        self,
        _: &Path,
    ) -> Result<
        (
            ActiveDownload,
            tokio::sync::oneshot::Receiver<Result<(), String>>,
        ),
        String,
    > {
        match self {}
    }
}

pub enum ActiveDownload {}

impl ActiveDownload {
    pub fn cancel(&self) {
        match *self {}
    }
}
