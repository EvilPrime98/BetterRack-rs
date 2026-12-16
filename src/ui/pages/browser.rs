mod capture;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AppContext as _, AsyncApp, Bounds, ClickEvent, Context, Entity, Focusable as _,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, Rgba, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, canvas, div,
    prelude::*, px, rgb, rgba,
};
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::oneshot;

use br_core::download::in_flight;
use br_server::state::AppState;

use crate::api::{ApiClient, ApiError, Uploaded};
use crate::app::COMIC_FILE_EXTENSIONS;
use crate::model::address::{self, Address};
use crate::platform::server_process;
use crate::platform::webview::{
    self, ActiveDownload, Event, Events, Frame, PendingDownload, WebView,
};
use crate::runtime;
use crate::state::Stores;
use crate::state::web_bookmarks::{WebBookmark, WebBookmarks};
use crate::ui::components::button::{ButtonVariant, button};
use crate::ui::components::text_input::{TextInput, TextInputEvent};
use crate::ui::icons::{Icon, icon};
use crate::ui::{modals, theme, toast};

const OPEN_LABEL: &str = "Open in browser";

const BLOCKER_SETTLE: Duration = Duration::from_secs(2);

enum View {
    Starting,
    Ready(Rc<WebView>),
    Failed(SharedString),
}

struct Download {
    path: PathBuf,
    handle: Option<ActiveDownload>,
}

#[derive(Clone, Copy)]
enum Stage {
    Choosing,
    Copying { done: usize, total: usize },
    Saving,
}

struct Capture {
    stage: Stage,
    _task: Task<()>,
}

pub struct BrowserPage {
    client: ApiClient,
    stores: Stores,
    address: Entity<TextInput>,
    view: View,
    events: Events,
    url: String,
    bookmarks: WebBookmarks,
    can_back: bool,
    can_forward: bool,
    queued: Option<String>,
    blocker: Option<Result<(), SharedString>>,
    blocker_warned: bool,
    frame: Frame,
    shown: bool,
    applied: Option<(Frame, bool)>,
    downloads: Vec<Download>,
    capture: Option<Capture>,
    _subs: Vec<Subscription>,
}

impl BrowserPage {
    pub fn new(
        client: ApiClient,
        stores: Stores,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| TextInput::new("Search or enter an address", cx));
        let focus = address.focus_handle(cx);
        let subs = vec![
            cx.subscribe_in(
                &address,
                window,
                |this, input, event, window, cx| match event {
                    TextInputEvent::Submit => {
                        let text = input.read(cx).value().to_string();
                        this.go(&text, window, cx);
                    }
                    TextInputEvent::Cancel => this.show_url(cx),
                    TextInputEvent::Changed => {}
                },
            ),
            cx.on_focus_in(&focus, window, |this, _, cx| {
                this.address.update(cx, |input, cx| input.select_all(cx))
            }),
            cx.observe_window_bounds(window, |this, _, cx| {
                this.sync(cx);
                this.with_view(cx, |view| view.parent_moved())
            }),
        ];

        let (events, mut received) = unbounded_channel();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = received.recv().await {
                let handled =
                    this.update_in(cx, |this, window, cx| this.on_event(event, window, cx));
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();

        let mut this = Self {
            client,
            stores,
            address,
            view: View::Starting,
            events,
            url: String::new(),
            bookmarks: WebBookmarks::load(),
            can_back: false,
            can_forward: false,
            queued: None,
            blocker: None,
            blocker_warned: false,
            frame: Frame::default(),
            shown: false,
            applied: None,
            downloads: Vec::new(),
            capture: None,
            _subs: subs,
        };
        this.start(window, cx);
        this
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = View::Starting;
        self.applied = None;
        self.can_back = false;
        self.can_forward = false;
        self.blocker = None;
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let settings = runtime::run(async move { client.settings().await }).await;
            let api_url = settings.map(|s| s.api_url).unwrap_or_default();
            this.update_in(cx, |this, window, cx| {
                let url = this
                    .queued
                    .take()
                    .unwrap_or_else(|| address::start_url(&api_url));
                this.url = url;
                this.show_url(cx);
                if let Err(e) = webview::create(window, &profile_dir(), this.events.clone()) {
                    this.fail(e, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        tracing::warn!("the web view could not start: {error}");
        self.view = View::Failed(format!("The web view could not start: {error}").into());
        cx.notify();
    }

    fn on_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Ready(Ok(view)) => self.prepare(view, cx),
            Event::Ready(Err(e)) => self.fail(e, cx),
            Event::Url(url) => {
                self.url = url;
                if !self.address.focus_handle(cx).is_focused(window) {
                    self.show_url(cx);
                }
            }
            Event::Loading => {
                if self.cancel_capture(cx) {
                    toast::error(cx, "Capture cancelled: the browser left the page.");
                }
            }
            Event::Focused => {
                if self.address.focus_handle(cx).is_focused(window) {
                    window.blur();
                    self.show_url(cx);
                }
            }
            Event::History { back, forward } => {
                self.can_back = back;
                self.can_forward = forward;
                cx.notify();
            }
            Event::Blocked(url) => {
                let message = format!("Blocked: {}", domain(&url));
                toast::with_action(cx, message, OPEN_LABEL, move |_| open_external(&url));
            }
            Event::Download(pending) => self.download(pending, cx),
            Event::Crashed => {
                tracing::warn!("the web view's browser process exited");
                if self.cancel_capture(cx) {
                    toast::error(cx, "Capture cancelled: the web view stopped.");
                }
                for download in &mut self.downloads {
                    download.handle = None;
                }
                self.view = View::Failed("The web view stopped.".into());
                cx.notify();
            }
        }
    }

    fn prepare(&mut self, view: WebView, cx: &mut Context<Self>) {
        let view = Rc::new(view);
        let enabled = self.stores.prefs.read(cx).prefs.ad_blocking;
        cx.spawn(async move |this, cx| {
            let copied = cx
                .background_executor()
                .spawn(async { server_process::prepare_ubol() })
                .await;
            let installed = match copied {
                Ok(folder) => view.install_blocker(&folder, enabled).await,
                Err(why) => Err(why),
            };
            if installed.is_ok() && enabled {
                cx.background_executor().timer(BLOCKER_SETTLE).await;
            }
            this.update(cx, |this, cx| this.ready(view, installed, cx))
                .ok();
        })
        .detach();
    }

    fn ready(&mut self, view: Rc<WebView>, blocker: Result<(), String>, cx: &mut Context<Self>) {
        if !matches!(self.view, View::Starting) {
            return;
        }
        self.view = View::Ready(view);
        match blocker {
            Ok(()) => self.blocker = Some(Ok(())),
            Err(why) => self.blocker_failed(why, cx),
        }
        let url = self.queued.take().unwrap_or_else(|| self.url.clone());
        self.with_view(cx, move |view| view.navigate(&url));
        self.sync(cx);
        cx.notify();
    }

    fn blocker_failed(&mut self, why: String, cx: &mut Context<Self>) {
        tracing::warn!("the ad blocker is unavailable: {why}");
        let message = SharedString::from(format!("Ad blocking is unavailable: {why}"));
        if !self.blocker_warned {
            self.blocker_warned = true;
            toast::error(cx, message.clone());
        }
        self.blocker = Some(Err(message));
        cx.notify();
    }

    fn toggle_blocking(&mut self, cx: &mut Context<Self>) {
        let View::Ready(view) = &self.view else {
            return;
        };
        match &self.blocker {
            Some(Ok(())) => {}
            Some(Err(message)) => return toast::error(cx, message.clone()),
            None => return,
        }
        let view = view.clone();
        let enabled = !self.stores.prefs.read(cx).prefs.ad_blocking;
        self.stores.prefs.update(cx, |s, cx| {
            s.update(cx, |p| p.ad_blocking = enabled);
        });
        let leave = !enabled && !address::is_web_url(&self.url);
        cx.spawn(
            async move |this, cx| match view.set_blocking(enabled).await {
                Ok(()) if leave => view.back(),
                Ok(()) => view.reload(),
                Err(why) => {
                    this.update(cx, |this, cx| this.blocker_failed(why, cx))
                        .ok();
                }
            },
        )
        .detach();
        cx.notify();
    }

    fn open_blocker_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur();
        self.with_view(cx, |view| {
            view.open_blocker_settings();
            view.focus();
        });
    }

    fn show_url(&mut self, cx: &mut Context<Self>) {
        let url = self.url.clone();
        self.address
            .update(cx, |input, cx| input.set_value(url, cx));
        cx.notify();
    }

    fn go(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let url = match address::resolve(text) {
            Address::Empty => return,
            Address::Blocked => {
                return toast::error(cx, "Only http and https pages can be opened here.");
            }
            Address::Load(url) => url,
        };
        self.open(url, window, cx);
    }

    fn open(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        window.blur();
        self.url = url.clone();
        self.show_url(cx);
        match self.view {
            View::Ready(_) => self.with_view(cx, move |view| {
                view.navigate(&url);
                view.focus();
            }),
            View::Starting => self.queued = Some(url),
            View::Failed(_) => {
                self.queued = Some(url);
                self.start(window, cx);
            }
        }
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.view {
            View::Ready(_) => self.with_view(cx, |view| view.reload()),
            View::Starting => {}
            View::Failed(_) => {
                self.queued = address::is_web_url(&self.url).then(|| self.url.clone());
                self.start(window, cx);
            }
        }
    }

    fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        if self.bookmarks.contains(&self.url) {
            self.bookmarks.remove(&self.url);
            return cx.notify();
        }
        let View::Ready(view) = &self.view else {
            return;
        };
        let view = view.clone();
        cx.spawn(async move |this, cx| {
            let Some((url, title)) = view.page() else {
                return;
            };
            this.update(cx, |this, cx| {
                if address::is_web_url(&url) {
                    this.bookmarks.add(url, title);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn with_view(&self, cx: &mut Context<Self>, f: impl FnOnce(&WebView) + 'static) {
        let View::Ready(view) = &self.view else {
            return;
        };
        let view = view.clone();
        cx.spawn(async move |_, _| f(&view)).detach();
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.shown = shown;
        self.sync(cx);
    }

    fn set_frame(&mut self, bounds: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        let physical = |v: Pixels| (f32::from(v) * scale).round() as i32;
        self.frame = Frame {
            x: physical(bounds.origin.x),
            y: physical(bounds.origin.y),
            width: physical(bounds.size.width),
            height: physical(bounds.size.height),
        };
        self.sync(cx);
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let View::Ready(view) = &self.view else {
            return;
        };
        let frame = self.frame;
        let visible = self.shown && frame.width > 0 && frame.height > 0 && !view.parent_minimized();
        if self.applied == Some((frame, visible)) {
            return;
        }
        self.applied = Some((frame, visible));
        self.with_view(cx, move |view| view.apply(frame, visible));
    }

    pub fn release_focus(&self, cx: &mut Context<Self>) {
        self.with_view(cx, |view| view.release_focus());
    }

    pub fn active_downloads(&self) -> usize {
        let capturing = self
            .capture
            .as_ref()
            .is_some_and(|c| !matches!(c.stage, Stage::Choosing));
        self.downloads.len() + usize::from(capturing)
    }

    pub fn cancel_downloads(&mut self, cx: &mut Context<Self>) {
        self.cancel_capture(cx);
        for download in self.downloads.drain(..) {
            if let Some(handle) = &download.handle {
                handle.cancel();
            }
            let _ = std::fs::remove_file(in_flight(&download.path));
        }
    }

    fn start_capture(&mut self, cx: &mut Context<Self>) {
        let View::Ready(view) = &self.view else {
            return;
        };
        if self.capture.is_some() {
            return;
        }
        let view = view.clone();
        let client = self.client.clone();
        let task = cx.spawn(async move |this, cx| {
            let saved = match client.backend().cloned() {
                Some(backend) => capture_issue(&this, view.clone(), client, &backend, cx)
                    .await
                    .map(|file| file.map(|file| Saved::Here(file, backend))),
                None => upload_issue(&this, view.clone(), client, cx)
                    .await
                    .map(|uploaded| uploaded.map(Saved::Uploaded)),
            };
            view.release_resources();
            this.update(cx, |this, cx| {
                this.capture = None;
                match saved {
                    Ok(Some(Saved::Here(file, backend))) => this.add_to_library(file, backend, cx),
                    Ok(Some(Saved::Uploaded(file))) => this.show_uploaded(file, cx),
                    Ok(None) => {}
                    Err(why) => {
                        tracing::warn!("capture failed: {why}");
                        toast::error(cx, format!("Not saved: {why}"));
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.capture = Some(Capture {
            stage: Stage::Choosing,
            _task: task,
        });
        cx.notify();
    }

    fn set_stage(&mut self, stage: Stage, cx: &mut Context<Self>) {
        if let Some(capture) = &mut self.capture {
            capture.stage = stage;
            cx.notify();
        }
    }

    fn cancel_capture(&mut self, cx: &mut Context<Self>) -> bool {
        let cancellable = self
            .capture
            .as_ref()
            .is_some_and(|c| !matches!(c.stage, Stage::Saving));
        if cancellable {
            self.capture = None;
            self.with_view(cx, |view| view.release_resources());
            cx.notify();
        }
        cancellable
    }

    fn show_uploaded(&mut self, file: Uploaded, cx: &mut Context<Self>) {
        let name = file.name;
        toast::success(cx, format!("Uploaded {name}"));
        self.stores.library.update(cx, |s, cx| s.reload(cx));
        if !file.in_library {
            toast::error(cx, outside_library(&name));
        }
    }

    fn add_to_library(&mut self, file: PathBuf, backend: AppState, cx: &mut Context<Self>) {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        toast::success(cx, format!("Saved {name}"));
        cx.spawn(async move |this, cx| {
            let scanned = runtime::run(async move {
                tokio::task::spawn_blocking(move || {
                    backend.rescan_library()?;
                    br_core::Result::Ok(backend.library.contains(&file))
                })
                .await
            })
            .await;
            this.update(cx, |this, cx| match scanned {
                Ok(Ok(inside)) => {
                    this.stores.library.update(cx, |s, cx| s.reload(cx));
                    if !inside {
                        toast::error(cx, outside_library(&name));
                    }
                }
                Ok(Err(e)) => toast::error(cx, format!("The library could not be rescanned: {e}")),
                Err(e) => toast::error(cx, format!("The library could not be rescanned: {e}")),
            })
            .ok();
        })
        .detach();
    }

    fn capture_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let stage = self.capture.as_ref()?.stage;
        let label = match stage {
            Stage::Choosing => "Choose where to save the comic…".to_string(),
            Stage::Copying { done, total } => format!("Capturing page {done} of {total}…"),
            Stage::Saving => "Saving…".to_string(),
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .h(px(40.0))
                .px(px(12.0))
                .bg(theme::bg_panel())
                .border_b_1()
                .border_color(theme::border_subtle())
                .text_size(px(12.0))
                .text_color(theme::text_muted())
                .child(label)
                .when(!matches!(stage, Stage::Saving), |s| {
                    s.child(button(
                        "browser-capture-cancel",
                        "Cancel",
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.cancel_capture(cx);
                        }),
                    ))
                }),
        )
    }

    fn capture_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = matches!(self.view, View::Ready(_))
            && self.capture.is_none()
            && address::is_web_url(&self.url);
        Self::tool_button(
            "browser-capture",
            Icon::Download,
            enabled,
            None,
            cx.listener(|this, _, _, cx| this.start_capture(cx)),
        )
    }

    fn download(&mut self, pending: PendingDownload, cx: &mut Context<Self>) {
        let name = br_core::download::sanitize_filename(pending.file_name());
        let fallback_link = if address::is_web_url(pending.url()) {
            pending.url().to_string()
        } else {
            self.url.clone()
        };
        let client = self.client.clone();
        let Some(backend) = client.backend().cloned() else {
            return self.download_on_server(pending, name, fallback_link, cx);
        };
        cx.spawn(async move |this, cx| {
            let found = destination(client, &backend, &name).await;
            this.update(cx, |this, cx| match found {
                Ok(dir) => this.save(pending, &name, dir, backend, cx),
                Err(why) => refuse(pending, format!("Not downloaded: {why}"), fallback_link, cx),
            })
            .ok();
        })
        .detach();
    }

    fn download_on_server(
        &mut self,
        pending: PendingDownload,
        name: String,
        fallback_link: String,
        cx: &mut Context<Self>,
    ) {
        let link = pending.url().to_string();
        let refused = if !is_comic_archive(&name) {
            Some(format!("\"{name}\" is not a comic archive."))
        } else if !address::is_web_url(&link) {
            Some("this page builds the file itself, so the server cannot fetch it.".into())
        } else {
            None
        };
        if let Some(why) = refused {
            return refuse(pending, format!("Not downloaded: {why}"), fallback_link, cx);
        }
        // The server fetches the link itself; nothing is saved on this machine.
        drop(pending);
        let client = self.client.clone();
        cx.spawn(async move |_, cx| {
            let file = name.clone();
            let started =
                runtime::run(async move { client.download_link(&link, &file).await }).await;
            cx.update(|cx| match started {
                Ok(()) => toast::success(
                    cx,
                    format!("The server is downloading {name}. See Downloads for progress."),
                ),
                Err(ApiError::Server {
                    status: 404 | 405, ..
                }) => toast::error(
                    cx,
                    "Not downloaded: the server is too old for this. Update it.",
                ),
                Err(e) => toast::error(cx, format!("Not downloaded: {e}")),
            });
        })
        .detach();
    }

    fn save(
        &mut self,
        pending: PendingDownload,
        name: &str,
        dir: PathBuf,
        backend: br_server::state::AppState,
        cx: &mut Context<Self>,
    ) {
        let path = br_core::pack::dedupe_where(&dir.join(name), |p| {
            p.exists() || in_flight(p).exists() || self.downloads.iter().any(|d| d.path == p)
        });
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let part = in_flight(&path);
        let (handle, finished) = match pending.accept(&part) {
            Ok(started) => started,
            Err(e) => return toast::error(cx, format!("Download failed: {name}: {e}")),
        };
        self.downloads.push(Download {
            path: path.clone(),
            handle: Some(handle),
        });
        toast::success(cx, format!("Downloading {name}…"));

        cx.spawn(async move |this, cx| {
            let saved = finished
                .await
                .unwrap_or_else(|_| Err("the web view stopped".into()))
                .and_then(|()| {
                    let target = br_core::pack::dedupe(&path);
                    std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
                    Ok(target)
                });
            let outcome = match saved {
                Ok(file) => {
                    runtime::run(async move { backend.downloads.import(file, dir).await }).await;
                    Ok(())
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    Err(e)
                }
            };
            this.update(cx, |this, cx| {
                let ended = this
                    .downloads
                    .iter()
                    .position(|d| d.path == path)
                    .map(|i| this.downloads.remove(i));
                match outcome {
                    Ok(()) => {
                        this.stores.library.update(cx, |s, cx| s.reload(cx));
                        toast::success(cx, format!("Downloaded {name}"));
                    }
                    Err(e) => {
                        if let Some(handle) = ended.and_then(|d| d.handle) {
                            handle.cancel();
                        }
                        tracing::warn!("web download of {name} failed: {e}");
                        toast::error(cx, format!("Download failed: {name}"));
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn tool_button(
        id: &'static str,
        glyph: Icon,
        enabled: bool,
        tint: Option<Rgba>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(32.0))
            .rounded(px(6.0))
            .when(enabled, |s| {
                s.cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff0f)))
                    .on_click(on_click)
            })
            .child(icon(glyph, px(16.0)).text_color(if enabled {
                tint.unwrap_or(rgb(0xd8d8d8))
            } else {
                rgb(0x5a5a5a)
            }))
    }

    fn star_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let saved = self.bookmarks.contains(&self.url);
        let enabled =
            saved || (matches!(self.view, View::Ready(_)) && address::is_web_url(&self.url));
        Self::tool_button(
            "browser-bookmark",
            Icon::Star,
            enabled,
            saved.then(theme::accent),
            cx.listener(|this, _, _, cx| this.toggle_bookmark(cx)),
        )
    }

    fn shield_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.stores.prefs.read(cx).prefs.ad_blocking;
        let (glyph, tint) = match &self.blocker {
            Some(Err(_)) => (Icon::ShieldAlert, Some(theme::error())),
            _ if on => (Icon::Shield, Some(theme::accent())),
            _ => (Icon::ShieldOff, None),
        };
        Self::tool_button(
            "browser-shield",
            glyph,
            matches!(self.view, View::Ready(_)),
            tint,
            cx.listener(|this, _, _, cx| this.toggle_blocking(cx)),
        )
    }

    fn blocker_settings_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = matches!(self.view, View::Ready(_))
            && matches!(self.blocker, Some(Ok(())))
            && self.stores.prefs.read(cx).prefs.ad_blocking;
        Self::tool_button(
            "browser-blocker-settings",
            Icon::Sliders,
            enabled,
            None,
            cx.listener(|this, _, window, cx| this.open_blocker_settings(window, cx)),
        )
    }

    fn bookmarks_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.bookmarks.items().is_empty() {
            return None;
        }
        let chips = self
            .bookmarks
            .items()
            .iter()
            .enumerate()
            .map(|(i, bookmark)| {
                let WebBookmark { url, title } = bookmark.clone();
                let label = if title.trim().is_empty() {
                    url.clone()
                } else {
                    title
                };
                let removed = url.clone();
                div()
                    .id(("browser-bookmark-chip", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.0))
                    .max_w(px(220.0))
                    .h(px(26.0))
                    .pl(px(10.0))
                    .pr(px(3.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(theme::text_muted())
                    .hover(|s| s.bg(rgba(0xffffff0f)).text_color(theme::text()))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open(url.clone(), window, cx)),
                    )
                    .child(div().min_w_0().truncate().child(label))
                    .child(
                        div()
                            .id(("browser-bookmark-remove", i))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(20.0))
                            .rounded_full()
                            .hover(|s| s.bg(rgba(0xffffff1f)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.bookmarks.remove(&removed);
                                cx.notify();
                            }))
                            .child(icon(Icon::Close, px(10.0)).text_color(theme::text_muted())),
                    )
            });
        Some(
            div()
                .id("browser-bookmarks")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .w_full()
                .h(px(34.0))
                .px(px(8.0))
                .overflow_x_scroll()
                .bg(theme::bg_panel())
                .border_b_1()
                .border_color(theme::border_subtle())
                .children(chips),
        )
    }
}

enum Saved {
    Here(PathBuf, AppState),
    Uploaded(Uploaded),
}

fn outside_library(name: &str) -> String {
    format!("{name} is outside your library folders, so it will not appear in the library.")
}

const NO_PAGES: &str = "no comic pages were found on this page.";

fn app_closing<E>(_: E) -> String {
    "the app is closing.".into()
}

async fn capture_issue(
    this: &WeakEntity<BrowserPage>,
    view: Rc<WebView>,
    client: ApiClient,
    backend: &AppState,
    cx: &mut AsyncApp,
) -> Result<Option<PathBuf>, String> {
    let issue = capture::locate(&view).await?.ok_or(NO_PAGES)?;

    let folder = download_dir(client, backend).await.ok();
    let name = issue.file_name();
    let chosen = runtime::run(async move {
        let mut dialog = rfd::AsyncFileDialog::new()
            .add_filter("Comic archive", &["cbz"])
            .set_file_name(name);
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        dialog.save_file().await.map(|f| f.path().to_path_buf())
    })
    .await;
    let Some(path) = chosen else {
        return Ok(None);
    };
    let path = with_cbz_extension(path);

    let pages = copy_pages(this, &view, &issue, cx).await?;
    let info = issue.info();
    cx.background_executor()
        .spawn(async move {
            br_core::cbz::write(&path, &pages, &info)
                .map(|()| Some(path.clone()))
                .map_err(|e| format!("{}: {e}", path.display()))
        })
        .await
}

async fn upload_issue(
    this: &WeakEntity<BrowserPage>,
    view: Rc<WebView>,
    client: ApiClient,
    cx: &mut AsyncApp,
) -> Result<Option<Uploaded>, String> {
    let issue = capture::locate(&view).await?.ok_or(NO_PAGES)?;

    let (chosen, folder) = oneshot::channel();
    cx.update(|cx| {
        modals::open_download_dir(cx, move |dir, _| {
            let _ = chosen.send(dir);
        })
    });
    let Ok(Some(folder)) = folder.await else {
        return Ok(None);
    };

    let pages = copy_pages(this, &view, &issue, cx).await?;
    let info = issue.info();
    let data = cx
        .background_executor()
        .spawn(async move { br_core::cbz::bytes(&pages, &info) })
        .await
        .map_err(|e| e.to_string())?;
    let name = issue.file_name();
    runtime::run(async move { client.upload_comic(&folder, &name, data).await })
        .await
        .map(Some)
        .map_err(|e| match e {
            ApiError::Server { status: 404, .. } => {
                "the server does not accept uploads yet. Update it.".into()
            }
            ApiError::Server { status: 413, .. } => {
                "the file is too large for the server or a proxy in front of it.".into()
            }
            e => format!("the upload failed: {e}"),
        })
}

async fn copy_pages(
    this: &WeakEntity<BrowserPage>,
    view: &WebView,
    issue: &capture::Snapshot,
    cx: &mut AsyncApp,
) -> Result<Vec<Vec<u8>>, String> {
    let total = issue.page_count();
    this.update(cx, |this, cx| {
        this.set_stage(Stage::Copying { done: 0, total }, cx)
    })
    .map_err(app_closing)?;
    let executor = cx.background_executor().clone();
    let mut shown = cx.clone();
    let pages = capture::pages(view, issue, executor, |done, total| {
        this.update(&mut shown, |this, cx| {
            this.set_stage(Stage::Copying { done, total }, cx)
        })
        .ok();
    })
    .await?;

    this.update(cx, |this, cx| this.set_stage(Stage::Saving, cx))
        .map_err(app_closing)?;
    Ok(pages)
}

fn with_cbz_extension(path: PathBuf) -> PathBuf {
    if br_core::archive::extension(&path.to_string_lossy()) == "cbz" {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".cbz");
    br_core::pack::dedupe(Path::new(&name))
}

async fn destination(client: ApiClient, backend: &AppState, name: &str) -> Result<PathBuf, String> {
    if !is_comic_archive(name) {
        return Err(format!("\"{name}\" is not a comic archive."));
    }
    download_dir(client, backend).await
}

async fn download_dir(client: ApiClient, backend: &AppState) -> Result<PathBuf, String> {
    let settings = runtime::run(async move { client.settings().await })
        .await
        .map_err(|e| e.to_string())?;
    if settings.download_dir.trim().is_empty() {
        return Err("set a download folder in Settings, or use the system browser.".into());
    }
    let dir = PathBuf::from(backend.downloads.full_path(Some(&settings.download_dir)));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

fn refuse(pending: PendingDownload, message: String, link: String, cx: &mut gpui::App) {
    drop(pending);
    toast::with_action(cx, message, OPEN_LABEL, move |_| open_external(&link));
}

fn open_external(url: &str) {
    if address::is_web_url(url)
        && let Err(e) = open::that_detached(url)
    {
        tracing::warn!("could not open {url} in the system browser: {e}");
    }
}

fn domain(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| url.to_owned())
}

fn is_comic_archive(name: &str) -> bool {
    COMIC_FILE_EXTENSIONS.contains(&br_core::archive::extension(name).as_str())
}

fn profile_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("BetterRack")
        .join("webview2")
}

impl Render for BrowserPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = matches!(self.view, View::Ready(_));
        let toolbar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(48.0))
            .px(px(8.0))
            .bg(theme::bg_panel())
            .border_b_1()
            .border_color(theme::border_subtle())
            .child(Self::tool_button(
                "browser-back",
                Icon::ArrowLeft,
                ready && self.can_back,
                None,
                cx.listener(|this, _, _, cx| this.with_view(cx, |view| view.back())),
            ))
            .child(Self::tool_button(
                "browser-forward",
                Icon::ArrowRight,
                ready && self.can_forward,
                None,
                cx.listener(|this, _, _, cx| this.with_view(cx, |view| view.forward())),
            ))
            .child(Self::tool_button(
                "browser-reload",
                Icon::Refresh,
                !matches!(self.view, View::Starting),
                None,
                cx.listener(|this, _, window, cx| this.reload(window, cx)),
            ))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .h(px(32.0))
                    .mx(px(4.0))
                    .px(px(12.0))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(0xffffff24))
                    .child(self.address.clone()),
            )
            .child(self.capture_button(cx))
            .child(self.star_button(cx))
            .child(self.shield_button(cx))
            .child(self.blocker_settings_button(cx))
            .child(Self::tool_button(
                "browser-external",
                Icon::External,
                address::is_web_url(&self.url),
                None,
                cx.listener(|this, _, _, _| open_external(&this.url)),
            ));

        let status = match &self.view {
            View::Ready(_) => None,
            View::Starting => Some(
                div()
                    .text_size(px(13.0))
                    .text_color(theme::text_muted())
                    .child("Starting the web view…")
                    .into_any_element(),
            ),
            View::Failed(message) => Some(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .max_w(px(640.0))
                            .text_size(px(13.0))
                            .text_color(theme::error())
                            .child(message.clone()),
                    )
                    .child(button(
                        "browser-retry",
                        "Try again",
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, window, cx| this.reload(window, cx)),
                    ))
                    .into_any_element(),
            ),
        };

        let page = cx.entity();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(toolbar)
            .children(self.capture_bar(cx))
            .children(self.bookmarks_bar(cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .children(status)
                    .child(
                        canvas(
                            move |bounds, window, cx| {
                                let scale = window.scale_factor();
                                page.update(cx, |page, cx| page.set_frame(bounds, scale, cx));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_comic_archives_are_accepted() {
        for name in ["a.cbz", "a.CBR", "a.cb7", "a.cbt", "a.zip", "a.Rar", "a.7z"] {
            assert!(is_comic_archive(name), "{name}");
        }
        for name in ["setup.exe", "a.cbz.exe", "a.pdf", "cbz", "", "a.msi"] {
            assert!(!is_comic_archive(name), "{name}");
        }
    }
}
