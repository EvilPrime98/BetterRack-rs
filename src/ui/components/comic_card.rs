//! `ComicCard` (`components/comic-card/*`): `cover` (cover-only grid) and `detail` (cover + text).
//! Built as a plain function so the virtualized grid can call it for visible rows only.
//!

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage as _, deferred, div, ease_in_out, img,
    linear_color_stop, linear_gradient, px, rgb, rgba,
};

use crate::model::{ComicsType, LibraryEntry, MetaSource, json_text};
use crate::route::{Navigate, Route};
use crate::state::Stores;
use crate::state::identify::CardInfo;
use crate::state::thumbnails::Thumb;
use crate::ui::components::button::{IconTone, icon_button, swallow_mouse_down};
use crate::ui::components::drag_move::draggable;
use crate::ui::components::focus::KeyboardFocus as _;
use crate::ui::components::popup::{Popup, Restore};
use crate::ui::confirm::{self, ConfirmOptions};
use crate::ui::icons::{Icon, icon};
use crate::ui::motion;
use crate::ui::theme;

/// Cover aspect ratio is 50:77.
pub const COVER_RATIO: f32 = 77.0 / 50.0;
pub const COVER_MAX_CARD_W: f32 = 220.0;
pub const DETAIL_COVER_W: f32 = 180.0;
pub const PAD_COVER: f32 = 10.0;
const PAD_DETAIL: f32 = 14.0;
const CARD_BORDERS_Y: f32 = 2.0;
const GAP_AND_READ_BAR: f32 = 6.0 + 4.0;
pub const FOLDER_TILE: f32 = 76.0;

/// Pixel height of one grid row's card for the given layout/column width (the grid needs uniform
/// rows, so heights are computed instead of measured).
pub fn card_height(kind: ComicsType, col_w: f32, has_comics: bool) -> f32 {
    match kind {
        // Folder-only pages (the root, mostly) do not need a comic card's height.
        ComicsType::Detail if !has_comics => PAD_DETAIL * 2.0 + FOLDER_TILE + CARD_BORDERS_Y,
        ComicsType::Cover => {
            let w = col_w.min(COVER_MAX_CARD_W) - PAD_COVER * 2.0;
            PAD_COVER * 2.0 + w * COVER_RATIO + GAP_AND_READ_BAR + 6.0 + 2.0 + 34.0 + 4.0
        }
        ComicsType::Detail => {
            PAD_DETAIL * 2.0 + DETAIL_COVER_W * COVER_RATIO + GAP_AND_READ_BAR + CARD_BORDERS_Y
        }
    }
}

fn display(s: &str) -> bool {
    !s.is_empty() && s != "undefined"
}

/// `ComicCardTitle`: in cover mode `"<series> #<issue> (<year>)"` when the comic is identified,
/// otherwise the file name.
fn title_text(item: &LibraryEntry, info: &CardInfo, kind: ComicsType) -> String {
    let file_name = || {
        if kind == ComicsType::Cover {
            item.name.replace('_', " ")
        } else {
            item.name.clone()
        }
    };
    let Some(comic) = info.comic.as_ref().filter(|c| c.title.is_some()) else {
        return file_name();
    };
    if kind != ComicsType::Cover {
        return file_name();
    }
    let title = comic.title.as_deref().unwrap_or_default();
    let series = title.split("Vol").next().unwrap_or_default().trim();
    let issue = json_text(&comic.issue);
    let year = comic.release_date.as_ref().and_then(|d| d.year());
    let mut out = String::new();
    if display(series) {
        out.push_str(series);
    }
    if display(&issue) {
        out.push_str(&format!(" #{issue}"));
    }
    if let Some(y) = year {
        out.push_str(&format!(" ({y})"));
    }
    let out = out.trim().to_string();
    if out.is_empty() { file_name() } else { out }
}

pub(crate) fn read_bar(percent: f32) -> impl IntoElement {
    let pct = percent.clamp(0.0, 100.0);
    div().w_full().h(px(4.0)).children((pct > 0.0).then(|| {
        div()
            .size_full()
            .rounded(px(2.0))
            .overflow_hidden()
            .bg(rgb(0x605959))
            .child(
                div()
                    .h_full()
                    .w(gpui::relative(pct / 100.0))
                    .bg(if pct >= 100.0 {
                        rgb(0x13a629)
                    } else {
                        theme::accent()
                    }),
            )
    }))
}

fn star_row(size: f32, color: gpui::Rgba) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(STAR_GAP))
        .children((0..5).map(|_| icon(Icon::Star, px(size)).text_color(color)))
}

fn star_fill(size: f32, halves: u32) -> gpui::Div {
    let pitch = size + STAR_GAP;
    let clip = (halves / 2) as f32 * pitch + if halves % 2 == 1 { size / 2.0 } else { 0.0 };
    div()
        .absolute()
        .top_0()
        .left_0()
        .h_full()
        .w(px(clip))
        .overflow_hidden()
        .child(star_row(size, rgb(0xfefcf3)))
}

const STAR_GAP: f32 = 2.0;

fn rating(uid: &str, current: f32, size: f32, stores: &Stores) -> impl IntoElement {
    rating_with(uid, current, size, set_rating(uid, stores))
}

fn set_rating(uid: &str, stores: &Stores) -> Rc<dyn Fn(f32, &mut App)> {
    let stores = stores.clone();
    let owner = uid.to_string();
    Rc::new(move |value, cx| {
        stores.comics.update(cx, |s, cx| {
            s.set_rating(&owner, value, cx);
            if value > 0.0 {
                s.set_read(&owner, true, cx);
            }
        });
    })
}

pub(crate) fn rating_with(
    uid: &str,
    current: f32,
    size: f32,
    on_set: Rc<dyn Fn(f32, &mut App)>,
) -> impl IntoElement {
    let pitch = size + STAR_GAP;
    let row_group = SharedString::from(format!("rating-{uid}"));
    let current_halves = (current * 2.0).round().clamp(0.0, 10.0) as u32;

    let row = div()
        .id(SharedString::from(format!("stars-{uid}")))
        .group(row_group.clone())
        .relative()
        .flex_none()
        .w(px(pitch * 5.0))
        .h(px(size))
        .child(star_row(size, theme::star_empty()))
        .child(star_fill(size, current_halves).group_hover(row_group.clone(), |s| s.opacity(0.0)));
    row.child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .children((1..=10u32).map(|halves| {
                let value = halves as f32 / 2.0;
                let on_set = on_set.clone();
                let uid = uid.to_string();
                div()
                    .id(SharedString::from(format!("star-{uid}-{halves}")))
                    .group(SharedString::from(format!("rating-{uid}-{halves}")))
                    .relative()
                    .cursor_pointer()
                    .w(px(pitch / 2.0))
                    .h_full()
                    .child(
                        star_fill(size, halves)
                            .left(px(-((halves - 1) as f32) * pitch / 2.0))
                            .opacity(0.0)
                            .group_hover(
                                SharedString::from(format!("rating-{uid}-{halves}")),
                                |s| s.opacity(1.0),
                            ),
                    )
                    .on_mouse_down(MouseButton::Left, swallow_mouse_down)
                    .on_click(move |_, _, cx| {
                        // Clicking the current rating clears it.
                        let value = if current == value { 0.0 } else { value };
                        on_set(value, cx);
                    })
            })),
    )
}

fn info_row(label: &'static str, value: String) -> Option<impl IntoElement> {
    display(&value).then(|| {
        div()
            .flex()
            .items_baseline()
            .gap(px(6.0))
            .text_size(px(12.0))
            .child(
                div()
                    .w(px(66.0))
                    .flex_none()
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(theme::accent())
                    .child(label.to_uppercase()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(0xcfcfcf))
                    .child(value),
            )
    })
}

fn cover(
    item: &LibraryEntry,
    info: &CardInfo,
    thumb: Option<Thumb>,
    w: f32,
    show_badge_always: bool,
    is_read: bool,
    rating: f32,
    group: &SharedString,
    fresh: bool,
    controls_shown: bool,
) -> impl IntoElement {
    let h = w * COVER_RATIO;
    let zoom = |child: AnyElement| {
        let d = div().absolute().top_0().left_0().size_full();
        let d = if show_badge_always {
            d
        } else {
            d.group_hover(group.clone(), |s| {
                s.top(gpui::relative(-0.015))
                    .left(gpui::relative(-0.015))
                    .w(gpui::relative(1.03))
                    .h(gpui::relative(1.03))
            })
        };
        d.child(child)
    };
    let frame = div()
        .relative()
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .bg(rgb(0x232222));
    let frame = match thumb {
        Some(Thumb::Ready(image)) => {
            let image = img(image).size_full().object_fit(ObjectFit::Cover);
            if fresh {
                frame.child(zoom(
                    image
                        .with_animation(
                            SharedString::from(format!("thumb-in-{}", item.uid)),
                            motion::once(motion::BASE),
                            |el, t| el.opacity(t),
                        )
                        .into_any_element(),
                ))
            } else {
                frame.child(zoom(image.into_any_element()))
            }
        }
        Some(Thumb::Missing) => frame
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(0x5c5c5c))
            .child(icon(Icon::BookOpen, px(36.0)).text_color(rgb(0x5c5c5c))),
        _ => {
            let band_w = w * 0.7;
            let edge = rgba(0xffffff00);
            let peak = rgba(0xffffff12);
            frame
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .w(px(band_w))
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(edge, 0.0),
                            linear_color_stop(peak, 0.5),
                        ))
                        .with_animation(
                            SharedString::from(format!("thumb-sweep-{}", item.uid)),
                            Animation::new(Duration::from_millis(1800))
                                .repeat()
                                .with_easing(ease_in_out),
                            move |el, t| el.left(px(-band_w + t * (w + band_w))),
                        ),
                )
                .child(
                    icon(Icon::BookOpen, px((w * 0.2).clamp(18.0, 32.0))).text_color(rgb(0x5c5c5c)),
                )
        }
    };
    let dim = is_read.then(|| {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(rgba(0x00000052))
    });
    let check = is_read.then(|| {
        div()
            .absolute()
            .top(px(6.0))
            .left(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .size(px(20.0))
            .rounded_full()
            .bg(rgb(0x13a629))
            .child(icon(Icon::Check, px(12.0)).text_color(rgb(0xffffff)))
    });
    // Gives way to the controls, which draw their own stars in the same place.
    let rating_badge = (!show_badge_always && !controls_shown && rating > 0.0).then(|| {
        div()
            .absolute()
            .left(px(6.0))
            .bottom(px(6.0))
            .flex()
            .items_center()
            .gap(px(3.0))
            .px(px(6.0))
            .py(px(2.0))
            .rounded_full()
            .bg(rgba(0x121212d9))
            .text_size(px(10.0))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::text())
            .group_hover(group.clone(), |s| s.opacity(0.0))
            .child(icon(Icon::Star, px(10.0)).text_color(rgb(0xfefcf3)))
            .child(format!("{rating}"))
    });

    let issue = info
        .comic
        .as_ref()
        .map(|c| json_text(&c.issue))
        .unwrap_or_default();
    let badge = display(&issue).then(|| {
        let b = div()
            .absolute()
            .top(px(6.0))
            .right(px(6.0))
            .px(px(7.0))
            .py(px(2.0))
            .rounded_full()
            .bg(rgba(0x121212d9))
            .border_1()
            .border_color(rgba(0x34c3d173))
            .text_size(px(10.0))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .font_family(theme::FONT_MONO)
            .text_color(theme::text())
            .child(format!("#{issue}"));
        if show_badge_always {
            b
        } else {
            b.opacity(0.0)
                .group_hover(group.clone(), |s| s.opacity(1.0))
        }
    });
    let event = info
        .comic
        .as_ref()
        .and_then(|c| c.extra.get("event"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let event = event.filter(|_| show_badge_always);
    let event_badge = event.filter(|e| !e.is_empty()).map(|e| {
        let b = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .px(px(8.0))
            .pt(px(16.0))
            .pb(px(6.0))
            .text_size(px(11.0))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(0xffd66b))
            .bg(rgba(0x000000b3))
            .text_center()
            .truncate()
            .child(e.to_uppercase());
        if show_badge_always {
            b
        } else {
            b.opacity(0.0)
                .group_hover(group.clone(), |s| s.opacity(1.0))
        }
    });
    frame
        .children(dim)
        .children(check)
        .children(badge)
        .children(rating_badge)
        .children(event_badge)
}

fn cover_overlay(
    item: &LibraryEntry,
    info: &CardInfo,
    is_read: bool,
    current_rating: f32,
    menu_open: bool,
    focused: bool,
    group: &SharedString,
    stores: &Stores,
) -> impl IntoElement {
    let uid = item.uid.clone();
    let overlay = div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .px(px(6.0))
        .pt(px(28.0))
        .pb(px(7.0))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0x00000000), 0.0),
            linear_color_stop(rgba(0x000000d0), 1.0),
        ));
    let overlay = if menu_open || focused {
        overlay
    } else {
        overlay
            .opacity(0.0)
            .group_hover(group.clone(), |s| s.opacity(1.0))
    };
    overlay
        .child(
            div()
                .px(px(8.0))
                .py(px(3.0))
                .rounded_full()
                .bg(rgba(0x000000a6))
                .child(rating(&uid, current_rating, 18.0, stores)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .w_full()
                .child(icon_button(
                    format!("read-{uid}"),
                    Icon::Check,
                    tone(is_read),
                    {
                        let (stores, uid) = (stores.clone(), uid.clone());
                        move |cx| {
                            stores
                                .comics
                                .update(cx, |s, cx| s.set_read(&uid, !is_read, cx))
                        }
                    },
                ))
                .child(icon_button(
                    format!("identify-{uid}"),
                    Icon::Wand,
                    tone(info.identified),
                    {
                        let uid = uid.clone();
                        move |cx| crate::ui::modals::open_identify(cx, uid.clone())
                    },
                ))
                .child(div().flex_1())
                .child(icon_button(
                    format!("more-{uid}"),
                    Icon::Dots,
                    tone(menu_open),
                    {
                        let (stores, uid) = (stores.clone(), uid.clone());
                        move |cx| set_card_menu(&stores, &uid, !menu_open, cx)
                    },
                )),
        )
}

pub(crate) fn tone(active: bool) -> IconTone {
    if active {
        IconTone::Active
    } else {
        IconTone::Plain
    }
}

pub(crate) fn set_card_menu(stores: &Stores, uid: &str, open: bool, cx: &mut App) {
    stores
        .prefs
        .update(cx, |p, cx| p.set_card_menu(uid, open, cx));
}

pub(crate) enum MenuRow {
    Action {
        id: SharedString,
        glyph: Icon,
        label: &'static str,
        danger: bool,
        run: Rc<dyn Fn(&mut App)>,
    },
    /// Steps the rating by half stars: the stars themselves are too small a target for some.
    Rating {
        uid: String,
        value: f32,
        on_set: Rc<dyn Fn(f32, &mut App)>,
    },
}

impl MenuRow {
    pub(crate) fn action(
        id: String,
        glyph: Icon,
        label: &'static str,
        run: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self::Action {
            id: id.into(),
            glyph,
            label,
            danger: false,
            run: Rc::new(run),
        }
    }

    pub(crate) fn danger(
        id: String,
        glyph: Icon,
        label: &'static str,
        run: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self::Action {
            id: id.into(),
            glyph,
            label,
            danger: true,
            run: Rc::new(run),
        }
    }
}

fn menu_item(
    id: SharedString,
    glyph: Icon,
    label: &'static str,
    danger: bool,
    on_click: impl Fn(&mut gpui::Window, &mut App) + 'static,
) -> impl IntoElement {
    let color = if danger { rgb(0xf0707a) } else { rgb(0xd8d8d8) };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(gpui::transparent_black())
        .cursor_pointer()
        .text_size(px(13.0))
        .text_color(color)
        .hover(|s| s.bg(theme::wash()))
        .keyboard_focusable()
        .on_mouse_down(MouseButton::Left, swallow_mouse_down)
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx)
        })
        .child(icon(glyph, px(13.0)).text_color(color))
        .child(label)
}

fn rating_item(uid: &str, value: f32, on_set: Rc<dyn Fn(f32, &mut App)>) -> impl IntoElement {
    let step = |id: &str, label: &'static str, to: f32| {
        let on_set = on_set.clone();
        div()
            .id(SharedString::from(format!("rate-{id}-{uid}")))
            .flex()
            .items_center()
            .justify_center()
            .size(px(24.0))
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(rgba(0xffffff1f))
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()))
            .keyboard_focusable()
            .on_mouse_down(MouseButton::Left, swallow_mouse_down)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                if to != value {
                    on_set(to, cx);
                }
            })
            .child(label)
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(4.0))
        .whitespace_nowrap()
        .text_size(px(13.0))
        .text_color(rgb(0xd8d8d8))
        .child(div().flex_1().child("Rating"))
        .child(step("down", "−", (value - 0.5).max(0.0)))
        .child(div().w(px(24.0)).text_center().child(format!("{value}")))
        .child(step("up", "+", (value + 0.5).min(5.0)))
}

fn card_menu(
    item: &LibraryEntry,
    rating: f32,
    stores: &Stores,
    right_bottom: (f32, f32),
) -> impl IntoElement {
    let uid = item.uid.clone();
    let name = item.name.clone();
    let close: Rc<dyn Fn(&mut App)> = {
        let (stores, uid) = (stores.clone(), uid.clone());
        Rc::new(move |cx: &mut App| set_card_menu(&stores, &uid, false, cx))
    };
    menu_shell(
        format!("card-menu-{uid}"),
        close,
        vec![
            MenuRow::Rating {
                uid: uid.clone(),
                value: rating,
                on_set: set_rating(&uid, stores),
            },
            MenuRow::action(format!("refresh-{uid}"), Icon::Refresh, "Refresh", {
                let (stores, uid) = (stores.clone(), uid.clone());
                move |cx| refresh_comic(&stores, &uid, cx)
            }),
            MenuRow::action(format!("download-{uid}"), Icon::Download, "Download", {
                let (stores, uid, name) = (stores.clone(), uid.clone(), name.clone());
                move |cx| download_comic(&stores, &uid, &name, cx)
            }),
            MenuRow::action(format!("move-{uid}"), Icon::Folder, "Move", {
                let uid = uid.clone();
                move |cx| crate::ui::modals::open_move_file(cx, uid.clone())
            }),
            MenuRow::danger(format!("delete-{uid}"), Icon::Trash, "Delete", {
                let (stores, uid) = (stores.clone(), uid.clone());
                move |cx| confirm_delete(&stores, &uid, &name, cx)
            }),
        ],
        right_bottom,
    )
}

pub(crate) fn menu_shell(
    key: String,
    close: Rc<dyn Fn(&mut App)>,
    rows: Vec<MenuRow>,
    right_bottom: (f32, f32),
) -> impl IntoElement {
    let backdrop_close = close.clone();
    let item_close = close.clone();
    let panel = move |restore: Restore| {
        div()
            .id("card-menu")
            .absolute()
            .right(px(right_bottom.0))
            .bottom(px(right_bottom.1))
            .min_w(px(170.0))
            .occlude()
            .flex()
            .flex_col()
            .p(px(4.0))
            .rounded(px(theme::RADIUS_MD))
            .border_1()
            .border_color(rgba(0xffffff24))
            .bg(theme::bg_panel())
            .shadow_lg()
            .children(rows.into_iter().map(|row| match row {
                MenuRow::Action {
                    id,
                    glyph,
                    label,
                    danger,
                    run,
                } => {
                    let (close, restore) = (item_close.clone(), restore.clone());
                    menu_item(id, glyph, label, danger, move |window, cx| {
                        close(cx);
                        restore(window, cx);
                        run(cx);
                    })
                    .into_any_element()
                }
                MenuRow::Rating { uid, value, on_set } => {
                    rating_item(&uid, value, on_set).into_any_element()
                }
            }))
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(
            deferred(
                div()
                    .absolute()
                    .top(px(-3000.0))
                    .left(px(-3000.0))
                    .w(px(8000.0))
                    .h(px(8000.0))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| backdrop_close(cx)),
            )
            .with_priority(1),
        )
        .child(deferred(Popup::new(key, close, panel)).with_priority(2))
}

pub struct CardEnv {
    pub stores: Stores,
    pub kind: ComicsType,
    pub drag_move: bool,
}

pub struct CardFocus {
    pub handle: FocusHandle,
    pub keyboard_within: bool,
}

/// One comic card of `col_w` px wide cell.
pub fn comic_card<V: EventEmitter<Navigate> + 'static>(
    item: &LibraryEntry,
    info: &CardInfo,
    thumb: Option<Thumb>,
    cache: crate::model::ComicCache,
    env: &CardEnv,
    col_w: f32,
    fresh: bool,
    focus: Option<&CardFocus>,
    cx: &mut Context<V>,
) -> AnyElement {
    let uid = item.uid.clone();
    let group: SharedString = format!("card-{uid}").into();
    let detail = env.kind == ComicsType::Detail;
    let read_per = if cache.read { 100.0 } else { cache.read_per };
    let is_read = cache.read;
    let ghost = thumb.clone();
    let open = {
        let uid = uid.clone();
        cx.listener(move |_, _, _, cx| cx.emit(Navigate(Route::Reader { uid: uid.clone() })))
    };

    let open_cover = {
        let uid = uid.clone();
        cx.listener(move |_, _, _, cx| cx.emit(Navigate(Route::Reader { uid: uid.clone() })))
    };

    // Enter and Space open the comic; a mouse click only does on the cover and title.
    let open_key = {
        let uid = uid.clone();
        cx.listener(move |_, event: &ClickEvent, _, cx| {
            if matches!(event, ClickEvent::Keyboard(_)) {
                cx.emit(Navigate(Route::Reader { uid: uid.clone() }))
            }
        })
    };
    let keyboard_within = focus.is_some_and(|f| f.keyboard_within);
    let menu_open = env.stores.prefs.read(cx).card_menu.as_deref() == Some(uid.as_str());

    let stores = env.stores.clone();
    let actions = detail.then(|| {
        div()
            .flex()
            .gap(px(5.0))
            .child(icon_button(
                format!("identify-{uid}"),
                Icon::Wand,
                tone(info.identified),
                {
                    let uid = uid.clone();
                    move |cx| crate::ui::modals::open_identify(cx, uid.clone())
                },
            ))
            .child(icon_button(
                format!("read-{uid}"),
                Icon::Check,
                tone(is_read),
                {
                    let (stores, uid) = (stores.clone(), uid.clone());
                    move |cx| {
                        stores
                            .comics
                            .update(cx, |s, cx| s.set_read(&uid, !is_read, cx))
                    }
                },
            ))
            .child(
                div()
                    .relative()
                    .child(icon_button(
                        format!("more-{uid}"),
                        Icon::Dots,
                        tone(menu_open),
                        {
                            let (stores, uid) = (stores.clone(), uid.clone());
                            move |cx| set_card_menu(&stores, &uid, !menu_open, cx)
                        },
                    ))
                    .children(
                        menu_open.then(|| card_menu(item, cache.rating, &env.stores, (0.0, 30.0))),
                    ),
            )
    });

    let title = title_text(item, info, env.kind);
    let title_el = div()
        .id(SharedString::from(format!("title-{uid}")))
        .cursor_pointer()
        .w_full()
        .min_w_0()
        .text_size(px(if detail { 16.0 } else { 13.0 }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .line_height(px(if detail { 20.0 } else { 17.0 }))
        .line_clamp(2)
        .overflow_hidden()
        .text_ellipsis()
        .text_color(theme::text())
        .when(!detail, |s| s.text_center())
        .hover(|s| s.text_color(theme::accent()))
        .on_click(open)
        .child(title);

    if detail {
        let comic = info.comic.as_ref();
        let rows = div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .mt(px(8.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(rgba(0xffffff14))
            .flex_1()
            .child(if info.loading {
                div()
                    .text_size(px(11.0))
                    .text_color(theme::text_subtle())
                    .child("Loading…")
                    .into_any_element()
            } else if comic.is_none() {
                div()
                    .text_size(px(11.0))
                    .text_color(theme::text_subtle())
                    .child("No information found.")
                    .into_any_element()
            } else {
                let c = comic.unwrap();
                let source = info.meta_source.map(|m| match m {
                    MetaSource::Wiki => "From wiki",
                    MetaSource::Comicinfo => "From ComicInfo.xml",
                    MetaSource::Metron => "From Metron",
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .children(source.map(|s| {
                        div()
                            .text_size(px(11.0))
                            .text_color(theme::text_subtle())
                            .child(s.to_uppercase())
                    }))
                    .children(info_row("Comic", c.title.clone().unwrap_or_default()))
                    .children(info_row("Volume", json_text(&c.volume)))
                    .children(info_row("Issue", json_text(&c.issue)))
                    .children(info_row(
                        "Year",
                        c.release_date
                            .as_ref()
                            .and_then(|d| d.year())
                            .map(|y| y.to_string())
                            .unwrap_or_default(),
                    ))
                    .children(info_row("Writer", c.writers().join(", ")))
                    .children(info_row("Artist", c.artists().join(", ")))
                    .children(info_row(
                        "Released",
                        c.release_date
                            .as_ref()
                            .map(|d| d.display())
                            .unwrap_or_default(),
                    ))
                    .children(info_row("Credit", c.attribution()))
                    .into_any_element()
            });

        return div()
            .id(SharedString::from(format!("comic-{uid}")))
            .group(group.clone())
            .flex()
            .items_center()
            .gap(px(16.0))
            .w(px(col_w))
            .p(px(PAD_DETAIL))
            .rounded(px(theme::RADIUS_XL))
            .border_1()
            .border_color(rgba(0xffffff12))
            .bg(rgba(0xffffff0b))
            .on_click(open_key)
            .when_some(focus, |card, f| card.track_focus(&f.handle).focus_ringed())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .w(px(DETAIL_COVER_W))
                    .flex_none()
                    .child(
                        div()
                            .id(SharedString::from(format!("cover-{uid}")))
                            .cursor_pointer()
                            .on_click(open_cover)
                            .child(cover(
                                item,
                                info,
                                thumb,
                                DETAIL_COVER_W,
                                true,
                                is_read,
                                cache.rating,
                                &group,
                                fresh,
                                false,
                            )),
                    )
                    .child(read_bar(read_per)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .self_stretch()
                    .child(title_el)
                    .child(rows)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(px(16.0))
                            .gap_y(px(6.0))
                            .items_center()
                            .child(rating(&uid, cache.rating, 16.0, &env.stores))
                            .children(actions),
                    ),
            )
            .when(env.drag_move, |card| draggable(card, item, ghost))
            .into_any_element();
    }

    let card_w = col_w.min(COVER_MAX_CARD_W);
    let inner_w = card_w - PAD_COVER * 2.0;
    div()
        .w(px(col_w))
        .flex()
        .justify_center()
        .child(
            div()
                .id(SharedString::from(format!("comic-{uid}")))
                .group(group.clone())
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .w(px(card_w))
                // The border carries the focus ring, so it comes out of the padding.
                .p(px(PAD_COVER - 1.0))
                .border_1()
                .border_color(gpui::transparent_black())
                .rounded(px(theme::RADIUS_LG))
                .group_hover(group.clone(), |s| s.bg(rgba(0xffffff0b)))
                .on_click(open_key)
                .when_some(focus, |card, f| card.track_focus(&f.handle).focus_ringed())
                .child(
                    div()
                        .relative()
                        .child(
                            div()
                                .id(SharedString::from(format!("cover-{uid}")))
                                .cursor_pointer()
                                .on_click(open_cover)
                                .child(cover(
                                    item,
                                    info,
                                    thumb,
                                    inner_w,
                                    false,
                                    is_read,
                                    cache.rating,
                                    &group,
                                    fresh,
                                    menu_open || keyboard_within,
                                )),
                        )
                        .child(cover_overlay(
                            item,
                            info,
                            is_read,
                            cache.rating,
                            menu_open,
                            keyboard_within,
                            &group,
                            &env.stores,
                        ))
                        .children(
                            menu_open
                                .then(|| card_menu(item, cache.rating, &env.stores, (6.0, 38.0))),
                        ),
                )
                .child(read_bar(read_per))
                .child(div().w_full().min_w_0().mt(px(2.0)).child(title_el))
                .when(env.drag_move, |card| draggable(card, item, ghost)),
        )
        .into_any_element()
}

/// The refresh button: regenerate the cover thumbnail and re-identify the comic, like
/// `RefreshComicButton`. Either half may fail on its own.
pub(crate) fn refresh_comic(stores: &Stores, uid: &str, cx: &mut App) {
    let Some(client) = stores.thumbs.read(cx).client.clone() else {
        return;
    };
    let stores = stores.clone();
    let uid = uid.to_string();
    cx.spawn(async move |cx| {
        let id = uid.clone();
        let (thumb, ident) = crate::runtime::run(async move {
            tokio::join!(client.retry_thumbnail(&id), client.identify_reset(&id))
        })
        .await;
        cx.update(|cx| {
            match thumb {
                Ok(()) => stores.thumbs.update(cx, |t, cx| t.reload(&uid, cx)),
                Err(e) => crate::ui::toast::error(cx, e.to_string()),
            }
            match ident {
                Err(e) => crate::ui::toast::error(cx, e.to_string()),
                Ok(r) if r.queued || r.paused => {
                    stores
                        .identify
                        .update(cx, |s, cx| s.wait(&uid, r.paused, cx));
                }
                Ok(r) => {
                    let found =
                        r.identified == Some(true) && r.comic.is_some() && r.meta_source.is_some();
                    let (comic, meta) = if found {
                        (r.comic, r.meta_source)
                    } else {
                        (None, None)
                    };
                    stores
                        .identify
                        .update(cx, |s, cx| s.set_identified(&uid, comic, meta, cx));
                }
            }
        });
    })
    .detach();
}

fn download_comic(stores: &Stores, uid: &str, name: &str, cx: &mut App) {
    let Some(client) = stores.thumbs.read(cx).client.clone() else {
        return;
    };
    let (uid, name) = (uid.to_string(), name.to_string());
    cx.spawn(async move |cx| {
        let outcome = crate::runtime::run(async move {
            let Some(handle) = rfd::AsyncFileDialog::new()
                .set_file_name(&name)
                .save_file()
                .await
            else {
                return None;
            };
            let dest = handle.path().to_path_buf();
            Some(client.download_comic(&uid, &dest).await.map(|()| dest))
        })
        .await;
        cx.update(|cx| match outcome {
            Some(Ok(dest)) => crate::ui::toast::success(cx, format!("Saved {}", dest.display())),
            Some(Err(e)) => crate::ui::toast::error(cx, e.to_string()),
            None => {}
        });
    })
    .detach();
}

fn confirm_delete(stores: &Stores, uid: &str, name: &str, cx: &mut App) {
    let library = stores.library.clone();
    let uid = uid.to_string();
    confirm::ask(
        cx,
        ConfirmOptions::new(
            "Delete comic?",
            format!("\"{name}\" will be permanently deleted from disk."),
        )
        .labels("Delete", "Cancel"),
        move |answer, _, cx| {
            if answer == Some(true) {
                library.update(cx, |s, cx| s.delete_file(uid, cx));
            }
        },
    );
}
