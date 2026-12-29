//! Keyboard behaviour of an open menu panel. Opened from the keyboard it takes focus on its first
//! item; Tab and the arrows stay inside it; Escape closes it and returns to what opened it.

use std::rc::Rc;

use gpui::{
    App, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, RenderOnce, SharedString,
    Stateful, Window,
};

use crate::ui::components::focus::{FocusNext, FocusPrev, cycle, keep_focus};

/// Sends focus back to whatever opened the menu, if the keyboard is in use. Items call it before
/// their action, so an action that opens a dialog still ends up with focus in the dialog.
pub type Restore = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Popup {
    key: SharedString,
    close: Rc<dyn Fn(&mut App)>,
    panel: Box<dyn FnOnce(Restore) -> Stateful<gpui::Div>>,
}

impl Popup {
    pub fn new(
        key: impl Into<SharedString>,
        close: Rc<dyn Fn(&mut App)>,
        panel: impl FnOnce(Restore) -> Stateful<gpui::Div> + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            close,
            panel: Box::new(panel),
        }
    }
}

impl RenderOnce for Popup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Lives as long as the panel is rendered, so it is set up again on the next open.
        let state = window.use_keyed_state(self.key, cx, |window, cx| {
            let opener = window.focused(cx);
            let panel = cx.focus_handle();
            if window.last_input_was_keyboard() {
                window.focus(&panel, cx);
                let panel = panel.clone();
                // The items are tab stops only once they have been painted.
                window.on_next_frame(move |window, cx| {
                    if panel.is_focused(window) {
                        window.focus_next(cx);
                    }
                });
            }
            (opener, panel)
        });
        let (opener, handle) = state.read(cx).clone();
        let restore: Restore = Rc::new(move |window, cx| {
            if let Some(opener) = opener.as_ref().filter(|_| window.last_input_was_keyboard()) {
                window.focus(opener, cx);
            }
        });
        let (next, prev, keys) = (handle.clone(), handle.clone(), handle.clone());
        let (close, on_escape) = (self.close, restore.clone());
        // No wrapper: the panel is positioned against the popup's parent.
        (self.panel)(restore)
            .track_focus(&handle)
            .on_mouse_down(MouseButton::Left, keep_focus)
            .on_action(move |_: &FocusNext, window, cx| cycle(&next, true, window, cx))
            .on_action(move |_: &FocusPrev, window, cx| cycle(&prev, false, window, cx))
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => {
                        close(cx);
                        on_escape(window, cx);
                    }
                    "down" => cycle(&keys, true, window, cx),
                    "up" => cycle(&keys, false, window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            })
    }
}
