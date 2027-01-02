//! Toasts: top-center, 2.5 s (errors 5 s, with a button 8 s), accent left border.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt as _, App, AppContext as _, Context, Entity, FocusHandle, Global,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};

use crate::ui::components::focus::{KeyboardFocus as _, keep_focus};
use crate::ui::icons::{Icon, icon};
use crate::ui::{motion, theme};

const LINGER_AFTER_LEAVE: Duration = Duration::from_millis(1500);
/// Height of the controls inside a toast: the WCAG 2.2 minimum target size.
const TARGET: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Success,
    Error,
}

#[derive(Clone)]
struct Action {
    label: SharedString,
    run: Rc<dyn Fn(&mut App)>,
}

struct Toast {
    id: u64,
    kind: Kind,
    text: SharedString,
    action: Option<Action>,
    focus: FocusHandle,
    hovered: bool,
    focused: bool,
    leaving: bool,
}

#[derive(Default)]
pub struct ToastHost {
    items: Vec<Toast>,
    next_id: u64,
    docked: bool,
}

impl ToastHost {
    pub fn set_docked(&mut self, docked: bool, cx: &mut Context<Self>) {
        if self.docked != docked {
            self.docked = docked;
            cx.notify();
        }
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Toast> {
        self.items.iter_mut().find(|t| t.id == id)
    }

    fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(toast) = self.get_mut(id).filter(|t| !t.leaving) else {
            return;
        };
        toast.leaving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::FAST).await;
            this.update(cx, |host, cx| {
                host.items.retain(|t| t.id != id);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

struct ToastGlobal(Entity<ToastHost>);
impl Global for ToastGlobal {}

pub fn init(cx: &mut App) -> Entity<ToastHost> {
    let host = cx.new(|_| ToastHost::default());
    cx.set_global(ToastGlobal(host.clone()));
    host
}

pub fn success(cx: &mut App, text: impl Into<SharedString>) {
    push(cx, Kind::Success, text.into(), None);
}

pub fn error(cx: &mut App, text: impl Into<SharedString>) {
    push(cx, Kind::Error, text.into(), None);
}

pub fn with_action(
    cx: &mut App,
    text: impl Into<SharedString>,
    label: impl Into<SharedString>,
    run: impl Fn(&mut App) + 'static,
) {
    let action = Action {
        label: label.into(),
        run: Rc::new(run),
    };
    push(cx, Kind::Error, text.into(), Some(action));
}

fn push(cx: &mut App, kind: Kind, text: SharedString, action: Option<Action>) {
    let Some(host) = cx.try_global::<ToastGlobal>().map(|g| g.0.clone()) else {
        return;
    };
    host.update(cx, |host, cx| {
        let id = host.next_id;
        host.next_id += 1;
        let ttl = match kind {
            _ if action.is_some() => 8000,
            Kind::Error => 5000,
            Kind::Success => 2500,
        };
        host.items.push(Toast {
            id,
            kind,
            text,
            action,
            focus: cx.focus_handle(),
            hovered: false,
            focused: false,
            leaving: false,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut wait = Duration::from_millis(ttl);
            loop {
                cx.background_executor().timer(wait).await;
                let held = this.update(cx, |host, cx| {
                    let held = host.get_mut(id).is_some_and(|t| t.hovered || t.focused);
                    if !held {
                        host.dismiss(id, cx);
                    }
                    held
                });
                if !held.unwrap_or(false) {
                    break;
                }
                wait = LINGER_AFTER_LEAVE;
            }
        })
        .detach();
    });
}

impl Render for ToastHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for t in &mut self.items {
            t.focused = t.focus.contains_focused(window, cx);
        }
        let docked = self.docked;
        let occupied = !self.items.is_empty();
        div()
            .map(|s| {
                if docked {
                    s.flex_none()
                        .when(occupied, |s| s.py(px(8.0)).bg(theme::bg_chrome()))
                } else {
                    s.absolute().top(px(16.0)).left_0().right_0()
                }
            })
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .children(self.items.iter().map(|t| {
                let (id, leaving) = (t.id, t.leaving);
                let border = if t.kind == Kind::Error {
                    theme::error()
                } else {
                    theme::accent()
                };
                div()
                    .id(("toast", t.id))
                    .track_focus(&t.focus)
                    .on_mouse_down(MouseButton::Left, keep_focus)
                    .occlude()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, _| {
                        if let Some(t) = this.get_mut(id) {
                            t.hovered = *hovered;
                        }
                    }))
                    .max_w(px(480.0))
                    .pl(px(16.0))
                    .pr(px(8.0))
                    .py(px(8.0))
                    .rounded(px(theme::RADIUS_LG))
                    .bg(theme::bg_modal())
                    .border_l(px(4.0))
                    .border_color(border)
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0.0, 0.0, 0.0, 0.45),
                        inset: false,
                        offset: gpui::point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
                        spread_radius: px(0.0),
                    }])
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme::text())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().min_w_0().child(t.text.clone()))
                    .children(t.action.clone().map(|action| {
                        div()
                            .id(("toast-action", t.id))
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(px(TARGET))
                            .px(px(6.0))
                            .rounded(px(theme::RADIUS_SM))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .cursor_pointer()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(theme::accent())
                            .hover(|s| s.underline())
                            .active(|s| s.bg(theme::hover()))
                            .keyboard_focusable()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.dismiss(id, cx);
                                let run = action.run.clone();
                                cx.defer(move |cx| run(cx));
                            }))
                            .child(action.label.clone())
                    }))
                    .child(
                        div()
                            .id(("toast-close", t.id))
                            .role(Role::Button)
                            .aria_label("Dismiss")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(TARGET))
                            .rounded(px(theme::RADIUS_SM))
                            .border_1()
                            .border_color(gpui::transparent_black())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .active(|s| s.bg(theme::wash()))
                            .keyboard_focusable()
                            .on_click(cx.listener(move |this, _, _, cx| this.dismiss(id, cx)))
                            .child(icon(Icon::Close, px(12.0)).text_color(theme::text_muted())),
                    )
                    .with_animation(
                        (if t.leaving { "toast-out" } else { "toast-in" }, t.id),
                        motion::once(if t.leaving {
                            motion::FAST
                        } else {
                            motion::BASE
                        }),
                        move |el, p| {
                            if leaving {
                                el.opacity(1.0 - p)
                            } else {
                                el.opacity(p).mt(px(-12.0 * (1.0 - p)))
                            }
                        },
                    )
            }))
    }
}
