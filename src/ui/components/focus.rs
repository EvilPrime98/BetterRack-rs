use gpui::{
    App, FocusHandle, InteractiveElement, MouseButton, MouseDownEvent, Styled, Window, actions,
};

use crate::ui::theme;

actions!(betterrack, [FocusNext, FocusPrev]);

pub trait KeyboardFocus: InteractiveElement + Styled + Sized {
    /// Reachable with Tab and clicked with Enter or Space. The ring recolours the element's border,
    /// so it needs one (transparent is fine). A mouse press leaves focus where it was.
    fn keyboard_focusable(self) -> Self {
        self.tab_index(0).focus_ringed()
    }

    fn focus_ringed(self) -> Self {
        self.focus_visible(|s| s.border_color(theme::focus_ring()))
            .on_mouse_down(MouseButton::Left, keep_focus)
    }
}

impl<E: InteractiveElement + Styled> KeyboardFocus for E {}

pub fn keep_focus(_: &MouseDownEvent, window: &mut Window, _: &mut App) {
    window.prevent_default();
}

pub fn cycle(within: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    if forward {
        window.focus_next(cx);
        if !within.contains_focused(window, cx) {
            window.focus(within, cx);
            window.focus_next(cx);
        }
        return;
    }
    window.focus_prev(cx);
    if !within.is_focused(window) && within.contains_focused(window, cx) {
        return;
    }
    // Walk forward to the last stop inside; the bound covers a `within` that holds every stop.
    window.focus(within, cx);
    window.focus_next(cx);
    for _ in 0..200 {
        let Some(last) = window.focused(cx) else {
            break;
        };
        window.focus_next(cx);
        if !within.contains_focused(window, cx) {
            window.focus(&last, cx);
            break;
        }
    }
}
