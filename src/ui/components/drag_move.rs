use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AppContext as _, Context, CursorStyle, DragMoveEvent, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage as _, Window, div, img, px, rgb, rgba,
};

use crate::model::LibraryEntry;
use crate::state::Stores;
use crate::state::thumbnails::Thumb;
use crate::ui::components::comic_card::COVER_RATIO;
use crate::ui::icons::{Icon, icon};
use crate::ui::theme;

const GHOST_W: f32 = 120.0;
/// Windows draws the closed/open hand cursors as a plain arrow, so these two are used instead.
const CURSOR_NO_TARGET: CursorStyle = CursorStyle::OperationNotAllowed;
const CURSOR_ON_TARGET: CursorStyle = CursorStyle::PointingHand;

#[derive(Clone)]
pub struct DragEntry {
    uid: String,
    name: SharedString,
    did: bool,
    thumb: Option<Thumb>,
    over_folder: Rc<RefCell<Option<String>>>,
}

struct DragGhost {
    entry: DragEntry,
    offset: Point<Pixels>,
}

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let art = match &self.entry.thumb {
            Some(Thumb::Ready(image)) => img(image.clone())
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            _ => {
                let glyph = if self.entry.did {
                    Icon::Folder
                } else {
                    Icon::BookOpen
                };
                icon(glyph, px(40.0))
                    .text_color(theme::accent())
                    .into_any_element()
            }
        };
        // The view is anchored at the dragged card's origin; pad it back to the cursor.
        div()
            .pl(self.offset.x + px(12.0))
            .pt(self.offset.y + px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .w(px(GHOST_W))
                    .opacity(0.65)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w_full()
                            .h(px(GHOST_W * COVER_RATIO))
                            .rounded(px(6.0))
                            .overflow_hidden()
                            .border_1()
                            .border_color(theme::accent())
                            .bg(rgb(0x222121))
                            .shadow_lg()
                            .child(art),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(theme::bg_panel())
                            .truncate()
                            .text_center()
                            .text_size(px(12.0))
                            .text_color(theme::text())
                            .child(self.entry.name.clone()),
                    ),
            )
    }
}

pub fn draggable<E: StatefulInteractiveElement>(
    el: E,
    item: &LibraryEntry,
    thumb: Option<Thumb>,
) -> E {
    let entry = DragEntry {
        uid: item.uid.clone(),
        name: item.name.clone().into(),
        did: item.did,
        thumb,
        over_folder: Rc::default(),
    };
    el.on_drag(entry, |entry, offset, window, cx| {
        entry.over_folder.take();
        // The drag only becomes active once this constructor returns.
        window.defer(cx, |window, cx| {
            cx.set_active_drag_cursor_style(CURSOR_NO_TARGET, window);
        });
        let entry = entry.clone();
        cx.new(|_| DragGhost { entry, offset })
    })
}

pub fn drop_target<E: InteractiveElement>(el: E, folder_uid: &str, stores: &Stores) -> E {
    let own = folder_uid.to_string();
    let target = own.clone();
    let hovered = own.clone();
    let library = stores.library.clone();
    el.on_drag_move(move |ev: &DragMoveEvent<DragEntry>, window, cx| {
        let drag = ev.drag(cx);
        let inside = drag.uid != hovered && ev.bounds.contains(&ev.event.position);
        let was_inside = drag.over_folder.borrow().as_deref() == Some(hovered.as_str());
        if inside == was_inside {
            return;
        }
        drag.over_folder.replace(inside.then(|| hovered.clone()));
        let cursor = if inside {
            CURSOR_ON_TARGET
        } else {
            CURSOR_NO_TARGET
        };
        cx.set_active_drag_cursor_style(cursor, window);
    })
    .can_drop(move |value, _, _| {
        value
            .downcast_ref::<DragEntry>()
            .is_some_and(|d| d.uid != own)
    })
    .drag_over::<DragEntry>(|s, _, _, _| s.bg(rgba(0x34c3d12e)).border_color(theme::accent()))
    .on_drop(move |d: &DragEntry, _, cx| {
        let (uid, target) = (d.uid.clone(), target.clone());
        library.update(cx, |s, cx| s.move_file(uid, Some(target), cx));
    })
}
