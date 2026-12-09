//! Oracle page: chat with the librarian agent that runs inside the server.
//!
//! The desktop client talks to the server through an in-process router that hands back whole
//! responses, so it does not stream. It starts a turn with `?stream=false` and polls the
//! conversation and the pending approvals while the turn runs.

use std::collections::HashSet;
use std::future::Future;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Task,
    Window, div, prelude::*, pulsating_between, px, rgb,
};
use serde_json::Value;

use crate::api::{ApiClient, ApiResult};
use crate::runtime;
use crate::state::Stores;
use crate::ui::components::button::{ButtonVariant, button};
use crate::ui::components::markdown::markdown;
use crate::ui::components::text_input::{TextInput, TextInputEvent};
use crate::ui::icons::{Icon, icon};
use crate::ui::pages::common::{header_bar, summary};
use crate::ui::{theme, toast};

const POLL: Duration = Duration::from_millis(1200);
const RESULT_CHARS: usize = 600;

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    User(String),
    Assistant(String),
    Tool {
        call_id: String,
        name: String,
        args: String,
        state: String,
        content: Option<String>,
    },
}

/// The stored messages of a conversation as chat rows; a tool result is joined onto its call.
pub fn items_from_messages(messages: &[Value]) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for m in messages {
        match m["role"].as_str() {
            Some("user") => items.push(Item::User(m["text"].as_str().unwrap_or("").into())),
            Some("assistant") => {
                if let Some(t) = m["text"].as_str().filter(|t| !t.is_empty()) {
                    items.push(Item::Assistant(t.into()));
                }
                for c in m["calls"].as_array().into_iter().flatten() {
                    items.push(Item::Tool {
                        call_id: c["id"].as_str().unwrap_or("").into(),
                        name: c["name"].as_str().unwrap_or("").into(),
                        args: c["args"].to_string(),
                        state: "running".into(),
                        content: None,
                    });
                }
            }
            Some("tool") => {
                for r in m["results"].as_array().into_iter().flatten() {
                    let id = r["callId"].as_str().unwrap_or("");
                    for item in items.iter_mut() {
                        if let Item::Tool {
                            call_id,
                            state,
                            content,
                            ..
                        } = item
                        {
                            if call_id == id {
                                *state = r["state"].as_str().unwrap_or("done").into();
                                *content = Some(r["content"].as_str().unwrap_or("").into());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    items
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}…")
}

#[derive(Debug, Clone, PartialEq)]
struct Approval {
    call_id: String,
    conversation_id: String,
    name: String,
    args: String,
}

#[derive(Default)]
struct Status {
    configured: bool,
    admin: bool,
}

impl Status {
    fn from_json(v: &Value) -> Self {
        Self {
            configured: v["configured"].as_bool().unwrap_or(false),
            admin: v["admin"].as_bool().unwrap_or(false),
        }
    }
}

pub struct OraclePage {
    stores: Stores,
    status: Status,
    list: Vec<(String, String)>,
    current: Option<String>,
    items: Vec<Item>,
    approvals: Vec<Approval>,
    running: bool,
    error: String,
    expanded: HashSet<String>,
    input: Entity<TextInput>,
    scroll: ScrollHandle,
    _poll: Task<()>,
    _subs: Vec<Subscription>,
}

impl OraclePage {
    pub fn new(stores: Stores, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Ask Oracle…", cx));
        let subs = vec![cx.subscribe(&input, |this, _, ev: &TextInputEvent, cx| {
            if matches!(ev, TextInputEvent::Submit) {
                this.send(cx);
            }
        })];
        let mut page = Self {
            stores,
            status: Status::default(),
            list: Vec::new(),
            current: None,
            items: Vec::new(),
            approvals: Vec::new(),
            running: false,
            error: String::new(),
            expanded: HashSet::new(),
            input,
            scroll: ScrollHandle::new(),
            _poll: Task::ready(()),
            _subs: subs,
        };
        page.load(cx);
        page._poll = page.start_polling(cx);
        page
    }

    fn call<T, F, Fut>(
        &self,
        cx: &mut Context<Self>,
        f: F,
        done: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static,
    ) where
        T: Send + 'static,
        F: FnOnce(ApiClient) -> Fut,
        Fut: Future<Output = ApiResult<T>> + Send + 'static,
    {
        let Some(client) = self.stores.settings.read(cx).client.clone() else {
            return;
        };
        let fut = f(client);
        cx.spawn(async move |this, cx| {
            let result = runtime::run(fut).await.map_err(|e| e.to_string());
            this.update(cx, |s, cx| done(s, result, cx)).ok();
        })
        .detach();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.call(
            cx,
            |c| async move {
                let status = c.oracle_status().await?;
                let list = c.oracle_conversations().await?;
                let first = match list.first().and_then(|v| v["id"].as_str()) {
                    Some(id) => Some(c.oracle_conversation(id).await?),
                    None => None,
                };
                Ok((status, list, first))
            },
            |this, result, cx| {
                match result {
                    Ok((status, list, first)) => {
                        this.status = Status::from_json(&status);
                        this.apply_list(&list);
                        if let Some(conv) = first {
                            this.apply_conversation(&conv);
                        }
                    }
                    Err(message) => this.error = message,
                }
                this.scroll.scroll_to_bottom();
                cx.notify();
            },
        );
    }

    fn apply_list(&mut self, list: &[Value]) {
        self.list = list
            .iter()
            .map(|c| {
                (
                    c["id"].as_str().unwrap_or("").to_string(),
                    c["title"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect();
    }

    fn apply_conversation(&mut self, conv: &Value) {
        self.current = conv["id"].as_str().map(str::to_string);
        let messages = conv["messages"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        self.items = items_from_messages(messages);
        self.running = conv["running"].as_bool().unwrap_or(false);
        self.error = conv["error"].as_str().unwrap_or("").to_string();
    }

    fn start_polling(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((client, current)) = this.read_with(cx, |s, cx| {
                    (s.stores.settings.read(cx).client.clone(), s.current.clone())
                }) else {
                    return;
                };
                if let Some(client) = client {
                    let fetched = runtime::run(async move {
                        let approvals = client.oracle_approvals().await.unwrap_or_default();
                        let conv = match current {
                            Some(id) => client.oracle_conversation(&id).await.ok(),
                            None => None,
                        };
                        (approvals, conv)
                    })
                    .await;
                    let alive = this
                        .update(cx, |s, cx| {
                            s.apply_polled(fetched.0, fetched.1, cx);
                        })
                        .is_ok();
                    if !alive {
                        return;
                    }
                }
                cx.background_executor().timer(POLL).await;
            }
        })
    }

    fn apply_polled(&mut self, approvals: Vec<Value>, conv: Option<Value>, cx: &mut Context<Self>) {
        let approvals: Vec<Approval> = approvals
            .iter()
            .map(|a| Approval {
                call_id: a["callId"].as_str().unwrap_or("").into(),
                conversation_id: a["conversationId"].as_str().unwrap_or("").into(),
                name: a["name"].as_str().unwrap_or("").into(),
                args: serde_json::to_string_pretty(&a["args"]).unwrap_or_default(),
            })
            .collect();
        let mut changed = approvals != self.approvals;
        self.approvals = approvals;
        if let Some(conv) = conv {
            let same = conv["id"].as_str() == self.current.as_deref();
            let was_running = self.running;
            let before = self.items.clone();
            if same && (was_running || conv["running"].as_bool() == Some(true)) {
                self.apply_conversation(&conv);
                changed |= self.items != before || was_running != self.running;
                if was_running && !self.running {
                    self.refresh_list(cx);
                }
            }
        }
        if changed {
            self.scroll.scroll_to_bottom();
            cx.notify();
        }
    }

    fn refresh_list(&self, cx: &mut Context<Self>) {
        self.call(
            cx,
            |c| async move { c.oracle_conversations().await },
            |this, result, cx| {
                if let Ok(list) = result {
                    this.apply_list(&list);
                    cx.notify();
                }
            },
        );
    }

    fn open(&mut self, id: String, cx: &mut Context<Self>) {
        self.call(
            cx,
            move |c| async move { c.oracle_conversation(&id).await },
            |this, result, cx| {
                match result {
                    Ok(conv) => this.apply_conversation(&conv),
                    Err(message) => this.error = message,
                }
                this.scroll.scroll_to_bottom();
                cx.notify();
            },
        );
    }

    fn new_chat(&mut self, cx: &mut Context<Self>) {
        self.call(
            cx,
            |c| async move { c.oracle_new_conversation().await },
            |this, result, cx| {
                match result {
                    Ok(conv) => {
                        this.apply_conversation(&conv);
                        this.refresh_list(cx);
                    }
                    Err(message) => this.error = message,
                }
                cx.notify();
            },
        );
    }

    fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        let was_current = self.current.as_deref() == Some(id.as_str());
        self.call(
            cx,
            move |c| async move {
                c.oracle_delete_conversation(&id).await?;
                let list = c.oracle_conversations().await?;
                let next = match list.first().and_then(|v| v["id"].as_str()) {
                    Some(id) if was_current => Some(c.oracle_conversation(id).await?),
                    _ => None,
                };
                Ok((list, next))
            },
            move |this, result, cx| {
                match result {
                    Ok((list, next)) => {
                        this.apply_list(&list);
                        match next {
                            Some(conv) => this.apply_conversation(&conv),
                            None if was_current => {
                                this.current = None;
                                this.items.clear();
                                this.running = false;
                            }
                            None => {}
                        }
                    }
                    Err(message) => this.error = message,
                }
                cx.notify();
            },
        );
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() || self.running {
            return;
        }
        self.input.update(cx, |i, cx| i.set_value("", cx));
        self.items.push(Item::User(text.clone()));
        self.running = true;
        self.error.clear();
        cx.notify();
        let current = self.current.clone();
        self.call(
            cx,
            move |c| async move {
                let id = match current {
                    Some(id) => id,
                    None => c.oracle_new_conversation().await?["id"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                };
                c.oracle_send(&id, &text).await?;
                Ok(id)
            },
            |this, result, cx| {
                match result {
                    Ok(id) => {
                        this.current = Some(id);
                        this.refresh_list(cx);
                    }
                    Err(message) => {
                        this.running = false;
                        this.error = message;
                    }
                }
                cx.notify();
            },
        );
    }

    fn answer(&mut self, call_id: String, approve: bool, cx: &mut Context<Self>) {
        self.approvals.retain(|a| a.call_id != call_id);
        cx.notify();
        self.call(
            cx,
            move |c| async move { c.oracle_answer(&call_id, approve).await },
            |_, result, cx| {
                if let Err(message) = result {
                    toast::error(cx, message);
                }
            },
        );
    }

    fn toggle_expanded(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.expanded.remove(id) {
            self.expanded.insert(id.to_string());
        }
        cx.notify();
    }
}

const AMBER: u32 = 0xffd180;
const GREEN: u32 = 0x6fcf97;
const COLUMN_W: f32 = 760.0;
const EXAMPLES: [&str; 3] = [
    "What did I read most recently?",
    "List the comics I have not finished yet.",
    "Find duplicate issues in my library.",
];

fn code_block(text: String) -> gpui::Div {
    div()
        .p(px(8.0))
        .rounded(px(6.0))
        .bg(theme::bg_canvas())
        .font_family(theme::FONT_MONO)
        .text_size(px(11.0))
        .text_color(theme::text_muted())
        .child(text)
}

/// The argument values of a call on one short line, so repeated calls tell apart.
fn args_preview(args: &str) -> Option<String> {
    let v: Value = serde_json::from_str(args).ok()?;
    let parts: Vec<String> = v
        .as_object()?
        .values()
        .map(|a| {
            a.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| a.to_string())
        })
        .collect();
    (!parts.is_empty()).then(|| clip(&parts.join(" · "), 28))
}

fn dot(color: gpui::Rgba) -> gpui::Div {
    div().size(px(7.0)).flex_none().rounded_full().bg(color)
}

impl OraclePage {
    fn tool_row(&self, item: &Item, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Item::Tool {
            call_id,
            name,
            args,
            state,
            content,
        } = item
        else {
            return div().into_any_element();
        };
        let open = self.expanded.contains(call_id);
        let state_color = match state.as_str() {
            "denied" | "error" => theme::error(),
            "running" => rgb(AMBER),
            _ => rgb(GREEN),
        };
        let id = call_id.clone();
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.0))
            .when(open, |d| d.w_full())
            .child(
                div()
                    .id(SharedString::from(format!("tool-{call_id}")))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(theme::border_subtle())
                    .bg(gpui::rgba(0xffffff08))
                    .text_size(px(12.0))
                    .text_color(theme::text_muted())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_expanded(&id, cx)))
                    .child(dot(state_color))
                    .child(name.clone())
                    .children(args_preview(args).map(|p| div().text_color(rgb(0x7d8086)).child(p)))
                    .child(icon(
                        if open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        px(12.0),
                    )),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .w_full()
                        .child(code_block(clip(args, RESULT_CHARS)))
                        .children(content.as_ref().map(|c| code_block(clip(c, RESULT_CHARS)))),
                )
            })
            .into_any_element()
    }

    fn chat_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let rows: Vec<gpui::AnyElement> = self
            .list
            .iter()
            .enumerate()
            .map(|(i, (id, title))| {
                let active = self.current.as_deref() == Some(id.as_str());
                let (open, del) = (id.clone(), id.clone());
                div()
                    .flex()
                    .items_center()
                    .rounded(px(6.0))
                    .when(active, |d| d.bg(theme::accent_soft()))
                    .when(!active, |d| d.hover(|s| s.bg(theme::hover())))
                    .child(
                        div()
                            .id(("oracle-chat", i))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .px(px(10.0))
                            .py(px(7.0))
                            .text_size(px(13.0))
                            .text_color(theme::text())
                            .cursor_pointer()
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.open(open.clone(), cx)),
                            )
                            .child(if title.is_empty() {
                                "New chat".to_string()
                            } else {
                                clip(title, 40)
                            }),
                    )
                    .child(
                        div()
                            .id(("oracle-chat-del", i))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(26.0))
                            .flex_none()
                            .mr(px(4.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_color(theme::text_muted())
                            .hover(|s| s.bg(theme::hover()).text_color(theme::error()))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.delete(del.clone(), cx)),
                            )
                            .child(icon(Icon::Close, px(12.0))),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(240.0))
            .h_full()
            .gap(px(8.0))
            .p(px(10.0))
            .border_r_1()
            .border_color(theme::border_subtle())
            .bg(theme::bg_panel())
            .child(
                button(
                    "oracle-new",
                    "New chat",
                    ButtonVariant::Classic,
                    cx.listener(|this, _, _, cx| this.new_chat(cx)),
                )
                .w_full(),
            )
            .child(
                div()
                    .id("oracle-chats")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(2.0))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn message_rows(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut rows = Vec::new();
        let mut pills: Vec<gpui::AnyElement> = Vec::new();
        for (i, item) in self.items.iter().enumerate() {
            if matches!(item, Item::Tool { .. }) {
                pills.push(self.tool_row(item, cx));
                continue;
            }
            if !pills.is_empty() {
                rows.push(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_start()
                        .gap(px(6.0))
                        .children(std::mem::take(&mut pills))
                        .into_any_element(),
                );
            }
            rows.push(match item {
                Item::User(text) => div()
                    .id(("oracle-user", i))
                    .flex()
                    .justify_end()
                    .child(
                        div()
                            .max_w(px(560.0))
                            .px(px(14.0))
                            .py(px(9.0))
                            .rounded(px(16.0))
                            .bg(theme::accent_soft())
                            .text_size(px(14.0))
                            .text_color(theme::text())
                            .child(text.clone()),
                    )
                    .into_any_element(),
                Item::Assistant(text) => div()
                    .id(("oracle-assistant", i))
                    .text_size(px(14.0))
                    .line_height(px(22.0))
                    .text_color(theme::text())
                    .child(markdown(text))
                    .into_any_element(),
                Item::Tool { .. } => unreachable!(),
            });
        }
        if !pills.is_empty() {
            rows.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(6.0))
                    .children(pills)
                    .into_any_element(),
            );
        }
        rows
    }

    fn approval_cards(&self, current: &str, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        self.approvals
            .iter()
            .filter(|a| a.conversation_id == current)
            .enumerate()
            .map(|(i, a)| {
                let (yes, no) = (a.call_id.clone(), a.call_id.clone());
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(rgb(AMBER))
                    .bg(gpui::rgba(0xffd18014))
                    .text_size(px(13.0))
                    .text_color(theme::text())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(dot(rgb(AMBER)))
                            .child("Oracle wants to run")
                            .child(
                                div()
                                    .font_family(theme::FONT_MONO)
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(AMBER))
                                    .child(a.name.clone()),
                            ),
                    )
                    .child(code_block(clip(&a.args, RESULT_CHARS)))
                    .child(if self.status.admin {
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(button(
                                ("approve", i),
                                "Approve",
                                ButtonVariant::Classic,
                                cx.listener(move |this, _, _, cx| {
                                    this.answer(yes.clone(), true, cx)
                                }),
                            ))
                            .child(button(
                                ("deny", i),
                                "Deny",
                                ButtonVariant::Secondary,
                                cx.listener(move |this, _, _, cx| {
                                    this.answer(no.clone(), false, cx)
                                }),
                            ))
                    } else {
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::text_muted())
                            .child("Only the admin can approve this.")
                    })
                    .into_any_element()
            })
            .collect()
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .flex_1()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(22.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Ask Oracle"),
            )
            .child(
                div()
                    .mb(px(8.0))
                    .text_size(px(13.0))
                    .text_color(theme::text_muted())
                    .child("Ask about your library, or tell Oracle what to do with it."),
            )
            .children(EXAMPLES.into_iter().enumerate().map(|(i, text)| {
                div()
                    .id(("oracle-example", i))
                    .w(px(420.0))
                    .max_w_full()
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(theme::border_subtle())
                    .bg(gpui::rgba(0xffffff08))
                    .text_size(px(13.0))
                    .text_color(theme::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.input.update(cx, |input, cx| input.set_value(text, cx));
                        this.send(cx);
                    }))
                    .child(text)
            }))
    }
}

impl Render for OraclePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.current.clone().unwrap_or_default();
        let title = self
            .list
            .iter()
            .find(|(id, _)| *id == current)
            .map(|(_, t)| t.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "New chat".to_string());
        let elsewhere = self
            .approvals
            .iter()
            .filter(|a| a.conversation_id != current)
            .count();
        let empty = self.items.is_empty() && self.error.is_empty() && !self.running;
        let rows = self.message_rows(cx);
        let approvals = self.approval_cards(&current, cx);
        let empty_state = empty.then(|| self.empty_state(cx));

        let composer = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(16.0))
            .pr(px(8.0))
            .py(px(8.0))
            .rounded(px(24.0))
            .border_1()
            .border_color(gpui::rgba(0xffffff24))
            .bg(theme::bg_panel())
            .shadow_lg()
            .child(div().flex_1().min_w_0().child(self.input.clone()))
            .child(
                div()
                    .id("oracle-send")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.0))
                    .flex_none()
                    .rounded_full()
                    .bg(theme::accent())
                    .text_color(rgb(0x0a2226))
                    .cursor_pointer()
                    .opacity(if self.running { 0.5 } else { 1.0 })
                    .on_click(cx.listener(|this, _, _, cx| this.send(cx)))
                    .child(icon(Icon::ArrowRight, px(16.0))),
            );

        let column = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(COLUMN_W))
            .h_full()
            .px(px(16.0))
            .when(!self.status.configured, |d| {
                d.child(
                    div()
                        .pt(px(16.0))
                        .text_size(px(13.0))
                        .text_color(theme::text_muted())
                        .child(
                            "Oracle is not set up. Choose a provider under Settings → Assistant.",
                        ),
                )
            })
            .child(
                div()
                    .id("oracle-log")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(14.0))
                    .py(px(20.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(empty_state)
                    .children(rows)
                    .children(approvals)
                    .when(elsewhere > 0, |d| {
                        d.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme::text_muted())
                                .child(format!(
                                    "{elsewhere} action(s) in other chats wait for approval."
                                )),
                        )
                    })
                    .when(self.running, |d| {
                        d.child(
                            dot(theme::accent()).size(px(9.0)).with_animation(
                                "oracle-working",
                                Animation::new(Duration::from_millis(1100))
                                    .repeat()
                                    .with_easing(pulsating_between(0.25, 1.0)),
                                |d, o| d.opacity(o),
                            ),
                        )
                    }),
            )
            .when(!self.error.is_empty(), |d| {
                d.child(
                    div()
                        .mb(px(10.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(gpui::rgba(0xff5c5c66))
                        .bg(gpui::rgba(0xff5c5c1f))
                        .text_size(px(13.0))
                        .text_color(theme::error())
                        .child(self.error.clone()),
                )
            })
            .child(div().flex_none().pb(px(16.0)).child(composer));

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header_bar(summary("Oracle", clip(&title, 60)), div()))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.chat_panel(cx))
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(column),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tool_result_joins_its_call() {
        let items = items_from_messages(&[
            json!({ "role": "user", "text": "hi" }),
            json!({ "role": "assistant", "text": "", "calls": [
                { "id": "c1", "name": "library_list", "args": {} }] }),
            json!({ "role": "tool", "results": [
                { "callId": "c1", "name": "library_list", "content": "[]", "state": "done" }] }),
            json!({ "role": "assistant", "text": "empty", "calls": [] }),
        ]);
        assert_eq!(items.len(), 3);
        assert!(matches!(
            &items[1],
            Item::Tool { state, content: Some(c), .. } if state == "done" && c == "[]"
        ));
        assert_eq!(items[2], Item::Assistant("empty".into()));
    }
}
