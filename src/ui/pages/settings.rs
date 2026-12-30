//! Settings page. A local draft of `{apiUrl, downloadDir, identifySource,
//! rescanOnStartup}` is saved with `PUT /api/settings`; library folders add/remove through their own
//! endpoints and rescan afterwards. The draft resets whenever the stored settings change.
//!
//! The Assistant section configures Oracle (`/api/oracle/config`); it saves on its own button.
//!
//! The Server section shows what the app is attached to and offers "Change server"
//! and (in remote mode) "Unlink server". Remote mode has no native folder picker (the paths belong
//! to the remote machine), so "Browse…" is hidden there.

use gpui::{
    AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder as _, px, rgb,
};

use serde_json::{Value, json};

use crate::api::{ApiClient, ApiResult};
use crate::model::{IdentifySource, MetronStatus, SettingsUpdate};
use crate::platform::server_config;
use crate::state::Stores;
use crate::state::prefs::Prefs;
use crate::ui::components::button::{ButtonVariant, button};
use crate::ui::components::checkbox::checkbox;
use crate::ui::components::items_grid::PAGE_PAD_X;
use crate::ui::components::smooth_scroll::{SmoothScroll, wheel_capture};
use crate::ui::components::text_input::{TextInput, TextInputEvent};
use crate::ui::confirm::{self, ConfirmOptions};
use crate::ui::icons::{Icon, icon};
use crate::ui::modals;
use crate::ui::{theme, toast};

const STRETCH_PAGES_HINT: &str = "In horizontal reading modes, slightly stretch pages that nearly match the screen, hiding the side strips.";
const FIT_WIDTH_HINT: &str = "In the double page mode, make the pages as wide as the screen and scroll down to read the rest.";
const TURN_GRACE_HINT: &str = "How far to scroll past the edge of the pages before they change. Applies when the pages are taller or wider than the window.";
const TURN_GRACE_HOLD_HINT: &str =
    "How long to wait after you stop scrolling before the pages return to their edge.";
const TURN_GRACES: [(f32, &str); 4] = [
    (0.0, "Off"),
    (50.0, "Short"),
    (100.0, "Medium"),
    (200.0, "Long"),
];
const TURN_GRACE_HOLDS: [(u32, &str); 4] = [
    (250, "0.25 s"),
    (500, "0.5 s"),
    (1000, "1 s"),
    (2000, "2 s"),
];
const SOURCE_HINT: &str = "Only the chosen source is used. Comics already identified keep their metadata until you re-identify them.";
/// Oracle provider ids as the server knows them, with their button labels.
const ORACLE_PROVIDERS: [(&str, &str); 3] = [
    ("openai", "OpenAI-compatible"),
    ("anthropic", "Anthropic"),
    ("claude-cli", "Claude subscription (CLI)"),
];

const SOURCES: [(IdentifySource, &str); 3] = [
    (IdentifySource::Wiki, "Wiki"),
    (IdentifySource::Metron, "Metron"),
    (IdentifySource::Comicinfo, "ComicInfo.xml"),
];

const ROTATING_FETCH_HINT: &str = "Send every download through the rotating fetch (changing identity per attempt). When off, only PixelDrain hosts use it.";

/// Popup shown while hovering an option.
pub(crate) struct HoverTip(pub(crate) SharedString);

impl Render for HoverTip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(280.0))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(gpui::rgba(0xffffff24))
            .bg(rgb(0x1c1c1c))
            .text_size(px(12.0))
            .text_color(rgb(0xe6e6e6))
            .child(self.0.clone())
    }
}

pub struct SettingsPage {
    stores: Stores,
    api_url: Entity<TextInput>,
    download_dir: Entity<TextInput>,
    folder_path: Entity<TextInput>,
    metron_key: Entity<TextInput>,
    metron: MetronStatus,
    saving_key: bool,
    identify_source: IdentifySource,
    rescan_on_startup: bool,
    rotating_fetch: bool,
    oracle_provider: String,
    oracle_read_only: bool,
    oracle_admin: bool,
    oracle_has_key: bool,
    oracle_base_url: Entity<TextInput>,
    oracle_model: Entity<TextInput>,
    oracle_key: Entity<TextInput>,
    oracle_prompt: Entity<TextInput>,
    settings_error: String,
    folder_error: String,
    /// True while a native folder dialog is open; blocks re-triggering Browse.
    picker_open: bool,
    scroll: ScrollHandle,
    smooth: SmoothScroll,
    _subs: Vec<Subscription>,
}

impl SettingsPage {
    pub fn new(stores: Stores, cx: &mut Context<Self>) -> Self {
        let s = stores.settings.read(cx).settings.clone();
        let api_url = cx.new(|cx| {
            TextInput::new("https://example.com/wp-json/wp/v2", cx).with_value(s.api_url.clone())
        });
        let download_dir = cx
            .new(|cx| TextInput::new("/path/to/downloads", cx).with_value(s.download_dir.clone()));
        let folder_path = cx.new(|cx| TextInput::new("Folder path", cx));
        let metron_key = cx.new(|cx| TextInput::new("Metron API key", cx));
        let oracle_base_url = cx.new(|cx| TextInput::new("Base URL (blank for the default)", cx));
        let oracle_model = cx.new(|cx| TextInput::new("Model", cx));
        let oracle_key = cx.new(|cx| TextInput::new("API key (write-only)", cx));
        let oracle_prompt =
            cx.new(|cx| TextInput::new("System prompt (blank for the default)", cx));
        let subs = vec![
            cx.subscribe(&metron_key, |this, _, ev: &TextInputEvent, cx| {
                if matches!(ev, TextInputEvent::Submit) {
                    this.save_metron_key(cx);
                }
            }),
            cx.observe(&stores.settings, |this, _, cx| this.reset_draft(cx)),
            // Enter in the folder field adds it.
            cx.subscribe(&folder_path, |this, _, ev: &TextInputEvent, cx| {
                if matches!(ev, TextInputEvent::Submit) {
                    this.add_folder_from_field(cx);
                }
            }),
            cx.subscribe(&api_url, |_, _, _: &TextInputEvent, cx| cx.notify()),
            cx.subscribe(&download_dir, |_, _, _: &TextInputEvent, cx| cx.notify()),
        ];
        let mut page = Self {
            stores,
            api_url,
            download_dir,
            folder_path,
            metron_key,
            metron: MetronStatus::default(),
            saving_key: false,
            identify_source: s.identify_source,
            rescan_on_startup: s.rescan_on_startup,
            rotating_fetch: s.rotating_fetch,
            oracle_provider: String::new(),
            oracle_read_only: false,
            oracle_admin: true,
            oracle_has_key: false,
            oracle_base_url,
            oracle_model,
            oracle_key,
            oracle_prompt,
            settings_error: String::new(),
            folder_error: String::new(),
            picker_open: false,
            scroll: ScrollHandle::new(),
            smooth: SmoothScroll::default(),
            _subs: subs,
        };
        page.refresh_metron(cx);
        page.refresh_oracle(cx);
        page
    }

    fn oracle_call<F, Fut>(&mut self, cx: &mut Context<Self>, call: F, saved: bool)
    where
        F: FnOnce(ApiClient) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ApiResult<Value>> + Send + 'static,
    {
        let Some(client) = self.stores.settings.read(cx).client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = crate::runtime::run(call(client)).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(status) => {
                        this.apply_oracle(&status, cx);
                        if saved {
                            toast::success(cx, "Assistant settings saved");
                        }
                    }
                    Err(e) => toast::error(cx, e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh_oracle(&mut self, cx: &mut Context<Self>) {
        self.oracle_call(cx, |c| async move { c.oracle_status().await }, false);
    }

    fn apply_oracle(&mut self, v: &Value, cx: &mut Context<Self>) {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        self.oracle_provider = text("provider");
        self.oracle_read_only = v["readOnly"].as_bool().unwrap_or(false);
        self.oracle_admin = v["admin"].as_bool().unwrap_or(false);
        self.oracle_has_key = v["hasKey"].as_bool().unwrap_or(false);
        self.oracle_base_url
            .update(cx, |i, cx| i.set_value(text("baseUrl"), cx));
        self.oracle_model
            .update(cx, |i, cx| i.set_value(text("model"), cx));
        self.oracle_prompt
            .update(cx, |i, cx| i.set_value(text("systemPrompt"), cx));
        self.oracle_key.update(cx, |i, cx| i.set_value("", cx));
    }

    fn save_oracle(&mut self, cx: &mut Context<Self>) {
        let text = |e: &Entity<TextInput>| e.read(cx).value().to_string();
        let mut body = json!({
            "provider": self.oracle_provider,
            "baseUrl": text(&self.oracle_base_url),
            "model": text(&self.oracle_model),
            "systemPrompt": text(&self.oracle_prompt),
            "readOnly": self.oracle_read_only,
        });
        let key = text(&self.oracle_key);
        if !key.trim().is_empty() {
            body["apiKey"] = json!(key.trim());
        }
        self.oracle_call(
            cx,
            move |c| async move { c.oracle_save_config(body).await },
            true,
        );
    }

    fn clear_oracle_key(&mut self, cx: &mut Context<Self>) {
        self.oracle_call(
            cx,
            |c| async move { c.oracle_save_config(json!({ "clearApiKey": true })).await },
            false,
        );
    }

    fn refresh_metron(&mut self, cx: &mut Context<Self>) {
        self.metron_call(cx, |c| async move { c.metron_status().await }, |_, _| {});
    }

    fn metron_call<F, Fut>(
        &mut self,
        cx: &mut Context<Self>,
        call: F,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) where
        F: FnOnce(ApiClient) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ApiResult<MetronStatus>> + Send + 'static,
    {
        let Some(client) = self.stores.settings.read(cx).client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = crate::runtime::run(call(client)).await;
            this.update(cx, |this, cx| {
                this.saving_key = false;
                match result {
                    Ok(status) => {
                        this.metron = status;
                        then(this, cx);
                    }
                    Err(e) => toast::error(cx, e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_metron_key(&mut self, cx: &mut Context<Self>) {
        let key = self.metron_key.read(cx).value().trim().to_string();
        if key.is_empty() || self.saving_key {
            return;
        }
        self.saving_key = true;
        cx.notify();
        self.metron_call(
            cx,
            move |c| async move { c.set_metron_key(&key).await },
            |this, cx| {
                this.metron_key.update(cx, |i, cx| i.set_value("", cx));
                this.stores
                    .library
                    .update(cx, |l, cx| l.identification_changed(cx));
                toast::success(cx, "Metron API key saved");
            },
        );
    }

    fn remove_metron_key(&mut self, cx: &mut Context<Self>) {
        self.metron_call(
            cx,
            |c| async move { c.remove_metron_key().await },
            |_, cx| toast::success(cx, "Metron API key removed"),
        );
    }

    fn reset_draft(&mut self, cx: &mut Context<Self>) {
        let s = self.stores.settings.read(cx).settings.clone();
        self.api_url
            .update(cx, |i, cx| i.set_value(s.api_url.clone(), cx));
        self.download_dir
            .update(cx, |i, cx| i.set_value(s.download_dir.clone(), cx));
        self.identify_source = s.identify_source;
        self.rescan_on_startup = s.rescan_on_startup;
        self.rotating_fetch = s.rotating_fetch;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.settings_error.clear();
        let update = SettingsUpdate {
            api_url: Some(self.api_url.read(cx).value().to_string()),
            download_dir: Some(self.download_dir.read(cx).value().to_string()),
            identify_source: Some(self.identify_source),
            rescan_on_startup: Some(self.rescan_on_startup),
            rotating_fetch: Some(self.rotating_fetch),
        };
        let source_changed =
            self.identify_source != self.stores.settings.read(cx).settings.identify_source;
        let task = self
            .stores
            .settings
            .update(cx, |s, cx| s.update(update, cx));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match &result {
                    Ok(()) => {
                        if source_changed {
                            this.stores
                                .library
                                .update(cx, |l, cx| l.identification_changed(cx));
                            this.refresh_metron(cx);
                        }
                        toast::success(cx, "Settings saved");
                    }
                    Err(e) => {
                        let msg = if e.is_empty() {
                            "Something went wrong.".to_string()
                        } else {
                            e.clone()
                        };
                        this.settings_error = msg.clone();
                        toast::error(cx, msg);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_folder_from_field(&mut self, cx: &mut Context<Self>) {
        let path = self.folder_path.read(cx).value().trim().to_string();
        self.add_folder(path, cx);
    }

    fn add_folder(&mut self, path: String, cx: &mut Context<Self>) {
        if path.is_empty() {
            return;
        }
        self.folder_error.clear();
        let task = self
            .stores
            .settings
            .update(cx, |s, cx| s.add_library_folder(path, cx));
        let library = self.stores.library.clone();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match &result {
                    Ok(()) => {
                        this.folder_path.update(cx, |i, cx| i.set_value("", cx));
                        toast::success(cx, "Folder added");
                        library.update(cx, |l, cx| l.refresh(true, cx));
                    }
                    Err(e) => {
                        let msg = if e.is_empty() {
                            "There was an error adding the folder.".to_string()
                        } else {
                            e.clone()
                        };
                        this.folder_error = msg.clone();
                        toast::error(cx, msg);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_folder(&mut self, dir: String, cx: &mut Context<Self>) {
        self.folder_error.clear();
        let task = self
            .stores
            .settings
            .update(cx, |s, cx| s.remove_library_folder(dir, cx));
        let library = self.stores.library.clone();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match &result {
                    Ok(()) => {
                        toast::success(cx, "Folder removed");
                        library.update(cx, |l, cx| l.refresh(true, cx));
                    }
                    Err(e) => {
                        let msg = if e.is_empty() {
                            "There was an error deleting the library.".to_string()
                        } else {
                            e.clone()
                        };
                        this.folder_error = msg.clone();
                        toast::error(cx, msg);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Native folder picker. `then` gets the chosen path.
    fn browse(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, String, &mut Context<Self>) + 'static,
    ) {
        if self.picker_open {
            return;
        }
        self.picker_open = true;
        self.folder_error.clear();
        cx.spawn(async move |this, cx| {
            let picked = crate::runtime::run(async {
                rfd::AsyncFileDialog::new()
                    .pick_folder()
                    .await
                    .map(|h| h.path().to_string_lossy().into_owned())
            })
            .await;
            this.update(cx, |this, cx| {
                this.picker_open = false;
                if let Some(path) = picked {
                    then(this, path, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn section(title: &'static str, description: &'static str) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(18.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(gpui::rgba(0xffffff12))
            .bg(gpui::rgba(0xffffff0b))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .child(title),
                    )
                    .child(Self::hint(description)),
            )
    }

    fn hint(text: &'static str) -> gpui::Div {
        div()
            .text_size(px(12.0))
            .text_color(theme::text_subtle())
            .child(text)
    }

    fn option(check: impl IntoElement, hint: &'static str) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(div().flex().child(check))
            .child(Self::hint(hint).pl(px(24.0)))
    }

    fn pref_choice<V: Copy + PartialEq + 'static>(
        id: &'static str,
        label: &'static str,
        hint: &'static str,
        options: impl IntoIterator<Item = (V, &'static str)>,
        current: V,
        set: fn(&mut Prefs, V),
        cx: &Context<Self>,
    ) -> gpui::Div {
        let buttons = options.into_iter().map(|(value, text)| {
            let variant = if value == current {
                ButtonVariant::Classic
            } else {
                ButtonVariant::Secondary
            };
            button(
                text,
                text,
                variant,
                cx.listener(move |this, _, _, cx| {
                    this.stores
                        .prefs
                        .update(cx, |p, cx| p.update(cx, |p| set(p, value)));
                    cx.notify();
                }),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(Self::label(label))
            .child(
                div()
                    .id(id)
                    .self_start()
                    .flex()
                    .gap(px(8.0))
                    .children(buttons),
            )
            .child(Self::hint(hint))
    }

    fn is_dirty(&self, cx: &Context<Self>) -> bool {
        let s = &self.stores.settings.read(cx).settings;
        self.api_url.read(cx).value().to_string() != s.api_url
            || self.download_dir.read(cx).value().to_string() != s.download_dir
            || self.identify_source != s.identify_source
            || self.rescan_on_startup != s.rescan_on_startup
            || self.rotating_fetch != s.rotating_fetch
    }

    fn label(text: &'static str) -> impl IntoElement {
        div()
            .text_size(px(12.0))
            .text_color(rgb(0xb8b8b8))
            .child(text)
    }

    fn field(input: &Entity<TextInput>) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .h(px(36.0))
            .px(px(12.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(gpui::rgba(0xffffff24))
            .bg(gpui::rgba(0xffffff0a))
            .child(input.clone())
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scroll = self.scroll.clone();
        self.smooth.step(window, |dy| {
            let mut offset = scroll.offset();
            offset.y -= px(dy);
            scroll.set_offset(offset);
        });

        let (output_dirs, server_url) = {
            let s = self.stores.settings.read(cx);
            (
                s.settings.output_dirs.clone(),
                s.client.as_ref().map(|c| c.base_url().to_string()),
            )
        };

        let remote = server_config::current().remote;
        let native_picker = server_config::has_native_folder_picker();
        let server = Self::section("Server", "The server this app talks to.")
            .child(div().text_size(px(13.0)).text_color(rgb(0xb8b8b8)).child(
                server_url.map(SharedString::from).unwrap_or_else(|| "No server configured".into()),
            ))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::text_subtle())
                    .child(if remote { "Remote server" } else { "Local server started by BetterRack" }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(button(
                        "change-server",
                        "Change server",
                        ButtonVariant::Secondary,
                        cx.listener(|_, _, _, cx| modals::open_server(cx, false)),
                    ))
                    .when(remote, |s| {
                        s.child(button(
                            "unlink-server",
                            "Unlink server",
                            ButtonVariant::Secondary,
                            cx.listener(|_, _, _, cx| {
                                confirm::ask(
                                    cx,
                                    ConfirmOptions::new(
                                        "Unlink server?",
                                        "BetterRack will go back to its own local server and restart.",
                                    )
                                    .labels("Unlink", "Cancel"),
                                    |answer, _, cx| {
                                        if answer == Some(true) {
                                            crate::app::unlink_server(cx);
                                        }
                                    },
                                );
                            }),
                        ))
                    }),
            );

        let downloads = Self::section("Downloads", "Where and how comics are downloaded.")
            .child(Self::label("Download folder"))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(Self::field(&self.download_dir))
                    .when(native_picker, |s| {
                        s.child(button(
                            "browse-download",
                            "Browse…",
                            ButtonVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.browse(cx, |this, path, cx| {
                                    this.download_dir.update(cx, |i, cx| i.set_value(path, cx))
                                })
                            }),
                        ))
                    }),
            )
            .child(Self::option(
                checkbox(
                    "rotating-fetch",
                    "Rotate identity",
                    self.rotating_fetch,
                    cx.listener_toggle(|this, on, _| this.rotating_fetch = on),
                ),
                ROTATING_FETCH_HINT,
            ));

        let store = Self::section("Store configuration", "The API the store reads from.")
            .child(Self::label("API URL"))
            .child(div().flex().child(Self::field(&self.api_url)));

        let (local_tabs, stretch_pages, fit_width, turn_grace, turn_grace_hold) = {
            let p = &self.stores.prefs.read(cx).prefs;
            (
                p.local_tabs,
                p.stretch_pages,
                p.fit_width,
                p.turn_grace_px,
                p.turn_grace_hold_ms,
            )
        };
        let reading = Self::section("Reading", "Changes apply immediately.")
            .child(checkbox(
                "local-tabs",
                "Open local files in tabs",
                local_tabs,
                cx.listener_toggle(|this, on, cx| {
                    this.stores
                        .prefs
                        .update(cx, |p, cx| p.update(cx, |p| p.local_tabs = on));
                }),
            ))
            .child(Self::option(
                checkbox(
                    "stretch-pages",
                    "Stretch pages to fill the screen",
                    stretch_pages,
                    cx.listener_toggle(|this, on, cx| {
                        this.stores
                            .prefs
                            .update(cx, |p, cx| p.update(cx, |p| p.stretch_pages = on));
                    }),
                ),
                STRETCH_PAGES_HINT,
            ))
            .child(Self::option(
                checkbox(
                    "fit-width",
                    "Fit double pages to the width of the screen",
                    fit_width,
                    cx.listener_toggle(|this, on, cx| {
                        this.stores
                            .prefs
                            .update(cx, |p, cx| p.update(cx, |p| p.fit_width = on));
                    }),
                ),
                FIT_WIDTH_HINT,
            ))
            .child(Self::pref_choice(
                "turn-grace",
                "Extra scroll before changing pages",
                TURN_GRACE_HINT,
                TURN_GRACES,
                turn_grace,
                |p, v| p.turn_grace_px = v,
                cx,
            ))
            .when(turn_grace > 0.0, |s| {
                s.child(Self::pref_choice(
                    "turn-grace-hold",
                    "Return to the edge after",
                    TURN_GRACE_HOLD_HINT,
                    TURN_GRACE_HOLDS,
                    turn_grace_hold,
                    |p, v| p.turn_grace_hold_ms = v,
                    cx,
                ))
            });

        let folder_rows: Vec<gpui::AnyElement> = if output_dirs.is_empty() {
            vec![
                div()
                    .text_size(px(13.0))
                    .text_color(theme::text_subtle())
                    .child("No library folders configured yet.")
                    .into_any_element(),
            ]
        } else {
            output_dirs
                .iter()
                .map(|dir| {
                    let remove = dir.clone();
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .px(px(12.0))
                        .h(px(36.0))
                        .rounded(px(6.0))
                        .bg(gpui::rgba(0xffffff0a))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.0))
                                .child(dir.clone()),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("remove-{dir}")))
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(24.0))
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|s| s.bg(gpui::rgba(0xe85d5d2e)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_folder(remove.clone(), cx)
                                }))
                                .child(icon(Icon::Close, px(14.0)).text_color(theme::text())),
                        )
                        .into_any_element()
                })
                .collect()
        };

        let folders = Self::section(
            "Library folders",
            "Folders are added and removed right away.",
        )
        .children(folder_rows)
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(Self::field(&self.folder_path))
                .when(native_picker, |s| {
                    s.child(button(
                        "browse-library",
                        "Browse…",
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.browse(cx, |this, path, cx| this.add_folder(path, cx))
                        }),
                    ))
                })
                .child(button(
                    "add-library",
                    "Add Folder",
                    ButtonVariant::Secondary,
                    cx.listener(|this, _, _, cx| this.add_folder_from_field(cx)),
                )),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme::error())
                .child(self.folder_error.clone()),
        )
        .child(checkbox(
            "rescan",
            "Re-scan on start up",
            self.rescan_on_startup,
            cx.listener_toggle(|this, on, _| this.rescan_on_startup = on),
        ));

        let saved_source = self.stores.settings.read(cx).settings.identify_source;
        let sources = div()
            .id("identify-source")
            .self_start()
            .flex()
            .gap(px(8.0))
            .children(SOURCES.map(|(source, label)| {
                let active = source == self.identify_source;
                let locked = source == IdentifySource::Metron
                    && !self.metron.key_set
                    && saved_source != IdentifySource::Metron;
                button(
                    label,
                    label,
                    if active {
                        ButtonVariant::Classic
                    } else {
                        ButtonVariant::Secondary
                    },
                    cx.listener(move |this, _, _, cx| {
                        if !locked {
                            this.identify_source = source;
                            cx.notify();
                        }
                    }),
                )
                .when(locked, |s| s.opacity(0.4).cursor_default())
            }));

        let key_note: SharedString = match &self.metron.paused {
            _ if self.saving_key => "Checking the key…".into(),
            Some(reason) => format!("Identification is paused. {reason}").into(),
            None if self.metron.key_set => "A key is saved. Enter a new one to replace it.".into(),
            None => "Add a key to be able to choose Metron.".into(),
        };
        let metron = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(Self::label("Metron API key"))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(Self::field(&self.metron_key))
                    .child(button(
                        "save-metron-key",
                        "Save key",
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.save_metron_key(cx)),
                    ))
                    .when(self.metron.key_set, |s| {
                        s.child(button(
                            "remove-metron-key",
                            "Remove",
                            ButtonVariant::Secondary,
                            cx.listener(|this, _, _, cx| this.remove_metron_key(cx)),
                        ))
                    }),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(if self.metron.paused.is_some() {
                        theme::error()
                    } else {
                        theme::text_subtle().into()
                    })
                    .child(key_note),
            );

        let identification = Self::section("Identification", "Where comic metadata comes from.")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(Self::label("Identify comics with"))
                    .child(sources)
                    .child(Self::hint(SOURCE_HINT))
                    .child(metron)
                    .child(div().flex().child(button(
                        "reidentify-all",
                        "Re-identify all",
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            let library = this.stores.library.clone();
                            confirm::ask(
                                cx,
                                ConfirmOptions::new(
                                    "Re-identify all comics?",
                                    "This will re-run identification for every comic in your library, overwriting any existing matches.",
                                )
                                .labels("Re-identify", "Cancel"),
                                move |answer, _, cx| {
                                    if answer == Some(true) {
                                        library.update(cx, |s, cx| s.reidentify_all(cx));
                                    }
                                },
                            );
                        }),
                    ))),
            );

        let uses_key = matches!(self.oracle_provider.as_str(), "openai" | "anthropic");
        let assistant = Self::section("Assistant", "Oracle, the librarian chat.")
            .when(!self.oracle_admin, |s| {
                s.child(Self::hint("Only the admin can change these settings."))
            })
            .child(Self::label("Provider"))
            .child(
                div()
                    .id("oracle-provider")
                    .self_start()
                    .flex()
                    .gap(px(8.0))
                    .children(ORACLE_PROVIDERS.map(|(value, label)| {
                        button(
                            label,
                            label,
                            if self.oracle_provider == value {
                                ButtonVariant::Classic
                            } else {
                                ButtonVariant::Secondary
                            },
                            cx.listener(move |this, _, _, cx| {
                                this.oracle_provider = value.to_string();
                                cx.notify();
                            }),
                        )
                    })),
            )
            .when(uses_key, |s| {
                s.child(Self::label("Base URL"))
                    .child(div().flex().child(Self::field(&self.oracle_base_url)))
            })
            .child(Self::label("Model"))
            .child(div().flex().child(Self::field(&self.oracle_model)))
            .when(uses_key, |s| {
                s.child(Self::label(if self.oracle_has_key {
                    "API key (set; blank keeps it)"
                } else {
                    "API key (not set)"
                }))
                .child(div().flex().child(Self::field(&self.oracle_key)))
            })
            .child(checkbox(
                "oracle-read-only",
                "Read-only: Oracle can look but not change anything",
                self.oracle_read_only,
                cx.listener_toggle(|this, on, _| this.oracle_read_only = on),
            ))
            .child(Self::label("System prompt"))
            .child(div().flex().child(Self::field(&self.oracle_prompt)))
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(button(
                        "oracle-save",
                        "Save assistant",
                        ButtonVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.save_oracle(cx)),
                    ))
                    .when(self.oracle_has_key, |d| {
                        d.child(button(
                            "oracle-clear-key",
                            "Clear key",
                            ButtonVariant::Secondary,
                            cx.listener(|this, _, _, cx| this.clear_oracle_key(cx)),
                        ))
                    }),
            );

        let unsaved = self.settings_error.is_empty() && self.is_dirty(cx);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .px(px(PAGE_PAD_X))
            .pt(px(14.0))
            .pb(px(18.0))
            .border_b_1()
            .border_color(theme::border_subtle())
            .child(
                div()
                    .text_size(px(theme::TITLE_SIZE))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::error())
                            .child(self.settings_error.clone()),
                    )
                    .when(unsaved, |s| {
                        s.child(
                            div()
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded_full()
                                .border_1()
                                .border_color(gpui::rgba(0x34c3d159))
                                .bg(gpui::rgba(0x34c3d11f))
                                .text_size(px(12.0))
                                .text_color(theme::accent())
                                .child("Unsaved changes"),
                        )
                    })
                    .child(button(
                        "save",
                        "Save",
                        ButtonVariant::Classic,
                        cx.listener(|this, _, _, cx| this.save(cx)),
                    )),
            );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("settings-scroll")
                            .size_full()
                            .track_scroll(&self.scroll)
                            .overflow_y_scroll()
                            .px(px(PAGE_PAD_X))
                            .py(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.0))
                                    .w_full()
                                    .max_w(px(920.0))
                                    .mx_auto()
                                    .child(folders)
                                    .child(identification)
                                    .child(reading)
                                    .child(downloads)
                                    .child(store)
                                    .child(assistant)
                                    .child(server),
                            ),
                    )
                    .child(wheel_capture(cx, |this: &mut Self, dy, cx| {
                        this.smooth.push(dy);
                        let above = -f32::from(this.scroll.offset().y);
                        let max = f32::from(this.scroll.max_offset().y);
                        this.smooth.limit(above, max - above);
                        cx.notify();
                    })),
            )
    }
}

/// Adapter from the checkbox's `(bool, &mut Window, &mut App)` callback to a page mutation.
trait ListenerToggle {
    fn listener_toggle(
        &self,
        f: impl Fn(&mut SettingsPage, bool, &mut Context<SettingsPage>) + 'static,
    ) -> impl Fn(bool, &mut Window, &mut gpui::App) + 'static;
}

impl ListenerToggle for Context<'_, SettingsPage> {
    fn listener_toggle(
        &self,
        f: impl Fn(&mut SettingsPage, bool, &mut Context<SettingsPage>) + 'static,
    ) -> impl Fn(bool, &mut Window, &mut gpui::App) + 'static {
        let this = self.entity();
        move |on, _, cx| {
            this.update(cx, |page, cx| {
                f(page, on, cx);
                cx.notify();
            })
        }
    }
}
