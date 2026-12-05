#[cfg(windows)]
mod webview2;
#[cfg(windows)]
pub use webview2::{ActiveDownload, PendingDownload, WebView, available, create};

#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
pub use unsupported::{ActiveDownload, PendingDownload, WebView, available, create};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub enum Event {
    Ready(Result<WebView, String>),
    Url(String),
    Loading,
    Focused,
    History { back: bool, forward: bool },
    Blocked(String),
    Download(PendingDownload),
    Crashed,
}

pub type Events = tokio::sync::mpsc::UnboundedSender<Event>;

/// # Safety
///
/// Changes the environment: call it before any other thread starts.
pub unsafe fn prepare_rendering() {
    if available() {
        // SAFETY: the caller guarantees there are no other threads yet.
        unsafe { std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1") };
    }
}
