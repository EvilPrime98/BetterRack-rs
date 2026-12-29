//! Pieces shared by the library-style pages: header bar, back button, cycle buttons, empty notes.

use std::rc::Rc;

use gpui::{
    App, ClickEvent, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use crate::model::{ComicsType, ReadFilter};
use crate::state::prefs::PrefsStore;
use crate::ui::components::button::{ButtonVariant, button};
use crate::ui::components::dropdown::{MenuItem, dropdown, menu};
use crate::ui::components::focus::KeyboardFocus as _;
use crate::ui::components::items_grid::PAGE_PAD_X;
use crate::ui::icons::{Icon, icon};
use crate::ui::theme;

/// The bordered bar every page starts with: `left` and `right` clusters, wrapping on narrow windows.
pub fn header_bar(left: impl IntoElement, right: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_y(px(10.0))
        .px(px(PAGE_PAD_X))
        .pt(px(14.0))
        .pb(px(18.0))
        .border_b_1()
        .border_color(theme::border_subtle())
        .bg(theme::bg_app())
        .child(left)
        .child(right)
}

pub fn back_button(
    id: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(theme::CONTROL_H))
        .flex_none()
        .rounded(px(theme::RADIUS_MD))
        .border_1()
        .border_color(theme::border_subtle())
        .bg(theme::bg_panel())
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0x2a2a2a)))
        .keyboard_focusable()
        .on_click(on_click)
        .child(icon(Icon::ArrowLeft, px(16.0)).text_color(theme::text()))
}

/// Small caps line over a title (`eyebrow` + `title` in the Recent/Reading/Filtered headers).
pub fn summary(eyebrow: &'static str, title: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(theme::accent())
                .child(eyebrow.to_uppercase()),
        )
        .child(
            div()
                .truncate()
                .text_size(px(theme::TITLE_SIZE))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title.into()),
        )
}

pub fn counter(count: usize) -> impl IntoElement {
    let noun = if count == 1 { "comic" } else { "comics" };
    div()
        .text_size(px(12.0))
        .text_color(theme::text_subtle())
        .child(format!("{count} {noun}"))
}

pub type NoteAction = (&'static str, Box<dyn Fn(&mut App)>);

pub fn show_all(prefs: &gpui::Entity<PrefsStore>) -> NoteAction {
    let prefs = prefs.clone();
    (
        "Show all",
        Box::new(move |cx| prefs.update(cx, |p, cx| p.set_read_filter(ReadFilter::All, cx))),
    )
}

/// Centered note in place of the grid ("Nothing in progress.", errors, loading).
pub fn note(text: impl Into<SharedString>, action: Option<NoteAction>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.0))
        .py(px(40.0))
        .text_center()
        .text_size(px(13.0))
        .text_color(theme::text_subtle())
        .child(text.into())
        .children(action.map(|(label, run)| {
            button(
                "note-action",
                label,
                ButtonVariant::Secondary,
                move |_, _, cx| run(cx),
            )
        }))
}

fn capitalize(s: &str) -> SharedString {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect::<String>())
        .unwrap_or_default()
        .into()
}

/// Dropdown whose open state lives in the prefs store, so it works from stateless render code.
pub fn prefs_dropdown<V: Copy + PartialEq + 'static>(
    id: &'static str,
    label: Option<&'static str>,
    options: impl IntoIterator<Item = (V, &'static str)>,
    current: V,
    align_right: bool,
    prefs: &gpui::Entity<PrefsStore>,
    cx: &App,
    apply: impl Fn(&mut PrefsStore, V, &mut gpui::Context<PrefsStore>) + 'static,
) -> impl IntoElement {
    let open = prefs.read(cx).open_menu == Some(id);
    let for_open = prefs.clone();
    let for_select = prefs.clone();
    let dropdown = dropdown(
        id,
        options
            .into_iter()
            .map(|(v, l)| (v, capitalize(l)))
            .collect(),
        current,
        open,
        align_right,
        move |open, cx| for_open.update(cx, |p, cx| p.set_menu_open(id, open, cx)),
        move |v, cx| for_select.update(cx, |p, cx| apply(p, v, cx)),
    );
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .children(label.map(|l| {
            div()
                .text_size(px(12.0))
                .text_color(theme::text_subtle())
                .child(l)
        }))
        .child(dropdown)
}

pub fn actions_menu(
    id: &'static str,
    label: &'static str,
    items: Vec<(&'static str, bool, Rc<dyn Fn(&mut App)>)>,
    prefs: &gpui::Entity<PrefsStore>,
    cx: &App,
) -> impl IntoElement {
    let open = prefs.read(cx).open_menu == Some(id);
    let prefs = prefs.clone();
    menu(
        id,
        label.into(),
        items
            .into_iter()
            .map(|(label, enabled, on_click)| MenuItem {
                label: label.into(),
                selected: false,
                enabled,
                on_click,
            })
            .collect(),
        open,
        true,
        move |open, cx| prefs.update(cx, |p, cx| p.set_menu_open(id, open, cx)),
    )
}

/// `StateFilter` + `LayoutSelector`: the two dropdowns that live in every grid page header.
pub fn view_controls(
    read_filter: ReadFilter,
    kind: ComicsType,
    with_read_filter: bool,
    prefs: &gpui::Entity<PrefsStore>,
    cx: &App,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .when(with_read_filter, |s| {
            s.child(prefs_dropdown(
                "read-filter",
                Some("Show"),
                [
                    ReadFilter::All,
                    ReadFilter::Read,
                    ReadFilter::Unread,
                    ReadFilter::Reading,
                ]
                .map(|v| (v, v.label())),
                read_filter,
                true,
                prefs,
                cx,
                |p, v, cx| p.set_read_filter(v, cx),
            ))
        })
        .child(prefs_dropdown(
            "layout",
            Some("Layout"),
            [ComicsType::Cover, ComicsType::Detail].map(|v| (v, v.label())),
            kind,
            true,
            prefs,
            cx,
            |p, v, cx| p.set_comics_type(v, cx),
        ))
}

use gpui::prelude::FluentBuilder as _;
