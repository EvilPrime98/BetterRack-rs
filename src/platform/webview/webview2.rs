use std::cell::{OnceCell, RefCell};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::LazyLock;

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, CallDevToolsProtocolMethodCompletedHandler,
    ContentLoadingEventHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DownloadStartingEventHandler, ExecuteScriptCompletedHandler, FocusChangedEventHandler,
    HistoryChangedEventHandler, LaunchingExternalUriSchemeEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, ProcessFailedEventHandler,
    ProfileAddBrowserExtensionCompletedHandler, SourceChangedEventHandler,
    StateChangedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{IsChild, IsIconic};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR};

use super::{Event, Events, Frame};
use crate::model::address;
use crate::model::blocker::{self, Navigation};

const OLDEST_RUNTIME: &str = "86.0.616.0";

fn runtime_version() -> Option<&'static str> {
    static VERSION: LazyLock<Option<String>> = LazyLock::new(|| {
        let mut version = PWSTR::null();
        // SAFETY: a null folder means the installed runtime; `version` receives an owned string.
        let found = unsafe {
            GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version).is_ok()
        };
        Some(take_pwstr(version)).filter(|v| found && !v.is_empty())
    });
    VERSION.as_deref()
}

pub fn available() -> bool {
    runtime_version().is_some()
}

pub fn create(window: &Window, profile: &Path, events: Events) -> Result<(), String> {
    let parent = match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as *mut _),
        _ => return Err("the window has no Win32 handle".into()),
    };
    let on_environment = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |result, environment| {
            let ready = events.clone();
            let on_controller = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |result, controller: Option<ICoreWebView2Controller>| {
                    let view = result
                        .and_then(|()| controller.ok_or_else(|| E_POINTER.into()))
                        // SAFETY: on the UI thread, with the controller just handed to us.
                        .and_then(|c| unsafe { WebView::new(c, parent, ready.clone()) });
                    let _ = ready.send(Event::Ready(view.map_err(|e| e.to_string())));
                    Ok(())
                },
            ));
            let requested = result
                .and_then(|()| environment.ok_or_else(|| E_POINTER.into()))
                // SAFETY: `parent` is the live app window.
                .and_then(|env: ICoreWebView2Environment| unsafe {
                    env.CreateCoreWebView2Controller(parent, &on_controller)
                });
            if let Err(e) = requested {
                let _ = events.send(Event::Ready(Err(e.to_string())));
            }
            Ok(())
        },
    ));
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: nothing else holds the options yet.
    unsafe {
        options.set_are_browser_extensions_enabled(true);
        options.set_target_compatible_browser_version(OLDEST_RUNTIME.into());
    }
    let options = ICoreWebView2EnvironmentOptions::from(options);
    // SAFETY: every argument outlives the call; the handler is reference counted.
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(profile),
            &options,
            &on_environment,
        )
    }
    .map_err(|e| e.to_string())
}

fn text(
    read: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>,
) -> windows::core::Result<String> {
    let mut value = PWSTR::null();
    read(&mut value)?;
    Ok(take_pwstr(value))
}

struct Blocker {
    extension: ICoreWebView2BrowserExtension,
    id: String,
}

pub struct WebView {
    controller: ICoreWebView2Controller,
    core: ICoreWebView2,
    parent: HWND,
    blocker: Rc<OnceCell<Blocker>>,
}

impl WebView {
    unsafe fn new(
        controller: ICoreWebView2Controller,
        parent: HWND,
        events: Events,
    ) -> windows::core::Result<Self> {
        unsafe {
            controller.SetIsVisible(false)?;
            let core = controller.CoreWebView2()?;
            let settings = core.Settings()?;
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetAreDevToolsEnabled(cfg!(debug_assertions))?;
            let view = Self {
                controller,
                core,
                parent,
                blocker: Rc::default(),
            };
            view.listen(events)?;
            Ok(view)
        }
    }

    unsafe fn listen(&self, events: Events) -> windows::core::Result<()> {
        let mut unused_token = 0;
        unsafe {
            let tx = events.clone();
            self.core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |core, _| {
                    if let Some(core) = core {
                        let _ = tx.send(Event::Url(text(|v| core.Source(v))?));
                    }
                    Ok(())
                })),
                &mut unused_token,
            )?;

            let tx = events.clone();
            self.core.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |_, _| {
                    let _ = tx.send(Event::Loading);
                    Ok(())
                })),
                &mut unused_token,
            )?;

            let tx = events.clone();
            self.controller.add_GotFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    let _ = tx.send(Event::Focused);
                    Ok(())
                })),
                &mut unused_token,
            )?;

            let tx = events.clone();
            self.core.add_HistoryChanged(
                &HistoryChangedEventHandler::create(Box::new(move |core, _| {
                    if let Some(core) = core {
                        let (mut back, mut forward) = (BOOL::default(), BOOL::default());
                        core.CanGoBack(&mut back)?;
                        core.CanGoForward(&mut forward)?;
                        let _ = tx.send(Event::History {
                            back: back.as_bool(),
                            forward: forward.as_bool(),
                        });
                    }
                    Ok(())
                })),
                &mut unused_token,
            )?;

            let tx = events.clone();
            let blocker = self.blocker.clone();
            self.core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |core, args| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    let url = text(|v| args.Uri(v))?;
                    let installed = blocker.get().map(|b| b.id.as_str());
                    match blocker::navigation(&url, installed) {
                        Navigation::Allow => {}
                        Navigation::Cancel => args.SetCancel(true)?,
                        Navigation::Blocked(url) => {
                            args.SetCancel(true)?;
                            if let Some(core) = core {
                                let mut current = text(|v| core.Source(v))?;
                                if current == "about:blank" {
                                    current.clear();
                                }
                                let _ = tx.send(Event::Url(current));
                                let _ = tx.send(Event::Blocked(url));
                            }
                        }
                    }
                    Ok(())
                })),
                &mut unused_token,
            )?;

            self.core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|core, args| {
                    let (Some(core), Some(args)) = (core, args) else {
                        return Ok(());
                    };
                    args.SetHandled(true)?;
                    let mut clicked = BOOL::default();
                    args.IsUserInitiated(&mut clicked)?;
                    let url = text(|v| args.Uri(v))?;
                    if clicked.as_bool() && address::is_web_url(&url) {
                        core.Navigate(&HSTRING::from(url))?;
                    }
                    Ok(())
                })),
                &mut unused_token,
            )?;

            if let Ok(core) = self.core.cast::<ICoreWebView2_18>() {
                core.add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                        if let Some(args) = args {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut unused_token,
                )?;
            }

            let tx = events.clone();
            let accepted = Accepted::default();
            self.core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else {
                        return Ok(());
                    };
                    args.SetHandled(true)?;
                    let operation = args.DownloadOperation()?;
                    let url = text(|v| operation.Uri(v))?;
                    if take_over(&accepted, &url, &args, &operation)? {
                        return Ok(());
                    }
                    let suggested = text(|v| args.ResultFilePath(v))?;
                    let file_name = Path::new(&suggested)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let deferral = args.GetDeferral()?;
                    let _ = tx.send(Event::Download(PendingDownload {
                        held: Some((args, deferral)),
                        accepted: accepted.clone(),
                        operation,
                        url,
                        file_name,
                    }));
                    Ok(())
                })),
                &mut unused_token,
            )?;

            self.core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                        args.ProcessFailedKind(&mut kind)?;
                        if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                            let _ = events.send(Event::Crashed);
                        }
                    }
                    Ok(())
                })),
                &mut unused_token,
            )?;
        }
        Ok(())
    }

    pub async fn install_blocker(&self, folder: &Path, enabled: bool) -> Result<(), String> {
        let manifest = std::fs::read_to_string(folder.join("manifest.json"))
            .map_err(|e| format!("could not read the extension in {}: {e}", folder.display()))?;
        let runtime = runtime_version().unwrap_or_default();
        if let Some(needed) = blocker::newer_runtime_needed(&manifest, runtime) {
            return Err(format!(
                "it needs WebView2 runtime {needed} or newer, and {runtime} is installed"
            ));
        }
        // SAFETY: a live web view, on the UI thread.
        let profile = unsafe {
            self.core
                .cast::<ICoreWebView2_13>()
                .and_then(|core| core.Profile())
                .and_then(|profile| profile.cast::<ICoreWebView2Profile7>())
        }
        .map_err(|e| format!("the WebView2 runtime does not support extensions: {e}"))?;

        let (tx, rx) = oneshot::channel();
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
            move |result, extension: Option<ICoreWebView2BrowserExtension>| {
                let added = result.and_then(|()| extension.ok_or_else(|| E_POINTER.into()));
                let _ = tx.send(added);
                Ok(())
            },
        ));
        let failed = |e: windows::core::Error| format!("the extension could not be installed: {e}");
        // SAFETY: as above; the handler is reference counted.
        unsafe { profile.AddBrowserExtension(&HSTRING::from(folder), &handler) }.map_err(failed)?;
        let extension = rx
            .await
            .map_err(|_| "the web view stopped".to_string())?
            .map_err(failed)?;
        // SAFETY: the extension just handed to us.
        let id = text(|v| unsafe { extension.Id(v) }).map_err(failed)?;
        let _ = self.blocker.set(Blocker { extension, id });
        self.set_blocking(enabled).await
    }

    pub async fn set_blocking(&self, enabled: bool) -> Result<(), String> {
        let Some(blocker) = self.blocker.get() else {
            return Err("the extension is not installed".into());
        };
        let (tx, rx) = oneshot::channel();
        let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(move |result| {
            let _ = tx.send(result);
            Ok(())
        }));
        let failed = |e: windows::core::Error| format!("the extension could not be switched: {e}");
        // SAFETY: a live extension, on the UI thread; the handler is reference counted.
        unsafe { blocker.extension.Enable(enabled, &handler) }.map_err(failed)?;
        rx.await
            .map_err(|_| "the web view stopped".to_string())?
            .map_err(failed)
    }

    pub fn open_blocker_settings(&self) {
        if let Some(blocker) = self.blocker.get() {
            self.navigate(&blocker::settings_url(&blocker.id));
        }
    }

    pub fn navigate(&self, url: &str) {
        // SAFETY (here and below): calls on a live web view from the UI thread.
        if let Err(e) = unsafe { self.core.Navigate(&HSTRING::from(url)) } {
            tracing::warn!("could not open {url}: {e}");
        }
    }

    pub fn back(&self) {
        let _ = unsafe { self.core.GoBack() };
    }

    pub fn forward(&self) {
        let _ = unsafe { self.core.GoForward() };
    }

    pub fn reload(&self) {
        let _ = unsafe { self.core.Reload() };
    }

    pub fn page(&self) -> Option<(String, String)> {
        let read = || unsafe {
            windows::core::Result::Ok((
                text(|v| self.core.Source(v))?,
                text(|v| self.core.DocumentTitle(v))?,
            ))
        };
        read()
            .inspect_err(|e| tracing::warn!("could not read the page's title: {e}"))
            .ok()
    }

    pub async fn run_script(&self, script: &str) -> Result<String, String> {
        let (tx, rx) = oneshot::channel();
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
            let _ = tx.send(result.map(|()| json));
            Ok(())
        }));
        let failed = |e: windows::core::Error| format!("the page could not be read: {e}");
        // SAFETY: a live web view, on the UI thread; the handler is reference counted.
        unsafe { self.core.ExecuteScript(&HSTRING::from(script), &handler) }.map_err(failed)?;
        rx.await
            .map_err(|_| "the web view stopped".to_string())?
            .map_err(failed)
    }

    async fn devtools(&self, method: &str, params: Value) -> Result<Value, String> {
        let (tx, rx) = oneshot::channel();
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
                let _ = tx.send(result.map(|()| json));
                Ok(())
            }));
        let failed = |e: windows::core::Error| format!("{method} failed: {e}");
        // SAFETY: as above.
        unsafe {
            self.core.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(params.to_string()),
                &handler,
            )
        }
        .map_err(failed)?;
        let json = rx
            .await
            .map_err(|_| "the web view stopped".to_string())?
            .map_err(failed)?;
        serde_json::from_str(&json).map_err(|e| format!("{method} failed: {e}"))
    }

    pub async fn loaded_resource(&self, url: &str) -> Result<String, String> {
        self.devtools("Page.enable", json!({})).await?;
        let tree = self.devtools("Page.getFrameTree", json!({})).await?;
        let frame = &tree["frameTree"]["frame"]["id"];
        let mut resource = self
            .devtools(
                "Page.getResourceContent",
                json!({ "frameId": frame, "url": url }),
            )
            .await?;
        match resource["content"].take() {
            Value::String(content) if resource["base64Encoded"] == true => Ok(content),
            _ => Err(format!("{url} is not held as binary data")),
        }
    }

    pub fn release_resources(&self) {
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        // SAFETY: as above.
        let _ = unsafe {
            self.core.CallDevToolsProtocolMethod(
                &HSTRING::from("Page.disable"),
                &HSTRING::from("{}"),
                &handler,
            )
        };
    }

    pub fn apply(&self, frame: Frame, visible: bool) {
        let bounds = RECT {
            left: frame.x,
            top: frame.y,
            right: frame.x + frame.width,
            bottom: frame.y + frame.height,
        };
        if !visible {
            self.release_focus();
        }
        let applied = unsafe {
            self.controller
                .SetBounds(bounds)
                .and_then(|()| self.controller.SetIsVisible(visible))
        };
        if let Err(e) = applied {
            tracing::warn!("could not place the web view: {e}");
        }
    }

    pub fn focus(&self) {
        let _ = unsafe {
            self.controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
        };
    }

    pub fn release_focus(&self) {
        unsafe {
            if IsChild(self.parent, GetFocus()).as_bool() {
                let _ = SetFocus(Some(self.parent));
            }
        }
    }

    pub fn parent_minimized(&self) -> bool {
        unsafe { IsIconic(self.parent) }.as_bool()
    }

    pub fn parent_moved(&self) {
        let _ = unsafe { self.controller.NotifyParentWindowPositionChanged() };
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        let _ = unsafe { self.controller.Close() };
    }
}

struct Live {
    url: String,
    path: HSTRING,
    attempts: Vec<ICoreWebView2DownloadOperation>,
    done: Option<oneshot::Sender<Result<(), String>>>,
}

type Accepted = Rc<RefCell<Vec<Weak<RefCell<Live>>>>>;

fn interrupt_reason(
    operation: &ICoreWebView2DownloadOperation,
) -> windows::core::Result<COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON> {
    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
    // SAFETY: a live operation, on the UI thread.
    unsafe { operation.InterruptReason(&mut reason)? };
    Ok(reason)
}

fn watch(
    live: &Rc<RefCell<Live>>,
    operation: &ICoreWebView2DownloadOperation,
) -> windows::core::Result<()> {
    let live = Rc::downgrade(live);
    let handler = StateChangedEventHandler::create(Box::new(move |operation, _| {
        let Some(operation) = operation else {
            return Ok(());
        };
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
        // SAFETY: the operation that raised the event.
        unsafe { operation.State(&mut state)? };
        if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
            return Ok(());
        }
        let outcome = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            Ok(())
        } else {
            let reason = interrupt_reason(&operation)?.0;
            Err(format!("interrupted (reason {reason})"))
        };
        let done = live.upgrade().and_then(|l| l.borrow_mut().done.take());
        if let Some(done) = done {
            let _ = done.send(outcome);
        }
        Ok(())
    }));
    let mut unused_token = 0;
    // SAFETY: a live operation; the handler is reference counted.
    unsafe { operation.add_StateChanged(&handler, &mut unused_token) }
}

fn take_over(
    accepted: &Accepted,
    url: &str,
    args: &ICoreWebView2DownloadStartingEventArgs,
    operation: &ICoreWebView2DownloadOperation,
) -> windows::core::Result<bool> {
    let interrupted = |o: &ICoreWebView2DownloadOperation| {
        interrupt_reason(o).map(|r| r != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE)
    };
    if !interrupted(operation)? {
        return Ok(false);
    }
    accepted.borrow_mut().retain(|d| d.strong_count() > 0);
    let retried = accepted
        .borrow()
        .iter()
        .filter_map(Weak::upgrade)
        .find(|d| {
            let d = d.borrow();
            d.done.is_some()
                && d.url == url
                && d.attempts
                    .last()
                    .is_some_and(|o| interrupted(o).unwrap_or(false))
        });
    let Some(live) = retried else {
        return Ok(false);
    };
    watch(&live, operation)?;
    // SAFETY: the arguments of the event being handled.
    unsafe { args.SetResultFilePath(&live.borrow().path)? };
    live.borrow_mut().attempts.push(operation.clone());
    Ok(true)
}

pub struct PendingDownload {
    held: Option<(
        ICoreWebView2DownloadStartingEventArgs,
        ICoreWebView2Deferral,
    )>,
    accepted: Accepted,
    operation: ICoreWebView2DownloadOperation,
    url: String,
    file_name: String,
}

impl PendingDownload {
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    pub fn accept(
        mut self,
        path: &Path,
    ) -> Result<(ActiveDownload, oneshot::Receiver<Result<(), String>>), String> {
        let (tx, rx) = oneshot::channel();
        let live = Rc::new(RefCell::new(Live {
            url: self.url.clone(),
            path: HSTRING::from(path),
            attempts: vec![self.operation.clone()],
            done: Some(tx),
        }));
        let Some((args, _)) = &self.held else {
            return Err("the download is gone".into());
        };
        watch(&live, &self.operation)
            // SAFETY: the arguments are valid until the deferral completes.
            .and_then(|()| unsafe { args.SetResultFilePath(&live.borrow().path) })
            .map_err(|e| e.to_string())?;
        if let Some((_, deferral)) = self.held.take() {
            unsafe { deferral.Complete() }.map_err(|e| e.to_string())?;
        }
        self.accepted.borrow_mut().push(Rc::downgrade(&live));
        Ok((ActiveDownload { live }, rx))
    }
}

impl Drop for PendingDownload {
    fn drop(&mut self) {
        if let Some((args, deferral)) = self.held.take() {
            let _ = unsafe { args.SetCancel(true).and_then(|()| deferral.Complete()) };
        }
    }
}

pub struct ActiveDownload {
    live: Rc<RefCell<Live>>,
}

impl ActiveDownload {
    pub fn cancel(&self) {
        let latest = self.live.borrow().attempts.last().cloned();
        if let Some(operation) = latest {
            let _ = unsafe { operation.Cancel() };
        }
    }
}
