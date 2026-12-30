//! `BRButton` (`components/br-button`): 34 px tall, 4 px radius, 13 px / 600.

use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, MouseButton, ParentElement, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window, div, px, rgb, rgba,
};

use crate::ui::components::focus::KeyboardFocus as _;
use crate::ui::icons::{Icon, icon};
use crate::ui::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Outlined accent; the confirm button in dialogs (`classic`).
    Classic,
    Secondary,
    Ghost,
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<gpui::Div> {
    let base = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .h(px(theme::CONTROL_H))
        .min_w(px(96.0))
        .px(px(16.0))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(gpui::transparent_black())
        .text_size(px(13.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .keyboard_focusable()
        .on_click(on_click)
        .child(label.into());
    match variant {
        ButtonVariant::Classic => base
            .text_color(theme::accent())
            .border_2()
            .border_color(theme::accent())
            .hover(|s| s.bg(theme::accent()).text_color(rgb(0x0a2226)))
            .active(|s| s.bg(theme::accent()).text_color(rgb(0x0a2226))),
        ButtonVariant::Secondary => base
            .bg(theme::bg_panel())
            .border_color(theme::border_subtle())
            .text_color(rgb(0xf2f2f2))
            .hover(|s| s.bg(rgb(0x2a2a2a)).border_color(gpui::rgba(0xffffff29)))
            .active(|s| s.bg(rgb(0x262626))),
        ButtonVariant::Ghost => base
            .text_color(rgb(0xd0d0d0))
            .hover(|s| s.bg(theme::wash()).text_color(rgb(0xf2f2f2)))
            .active(|s| s.bg(gpui::rgba(0xffffff1a))),
    }
}

/// Keeps a press on a control inside a card from reaching the card (opening it or dragging it).
pub fn swallow_mouse_down(_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IconTone {
    Plain,
    Active,
    Danger,
}

pub fn icon_button(
    id: impl Into<SharedString>,
    glyph: Icon,
    tone: IconTone,
    on_click: impl Fn(&mut App) + 'static,
) -> Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let (color, border) = match tone {
        IconTone::Active => (theme::accent(), theme::accent()),
        _ => (theme::text(), rgba(0xffffff1f)),
    };
    let (hover_color, hover_bg, hover_border) = match tone {
        IconTone::Danger => (rgb(0xe85d5d), rgba(0xe85d5d2e), rgba(0xe85d5d73)),
        _ => (theme::accent(), rgba(0x34c3d12e), border),
    };
    div()
        .id(id.clone())
        .group(id.clone())
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .flex_none()
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(rgba(0x121212bf))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        .keyboard_focusable()
        .on_mouse_down(MouseButton::Left, swallow_mouse_down)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            on_click(cx)
        })
        // An svg does not inherit the parent's colour, so hover reaches it through the group.
        .child(
            icon(glyph, px(13.0))
                .text_color(color)
                .group_hover(id, move |s| s.text_color(hover_color)),
        )
}
