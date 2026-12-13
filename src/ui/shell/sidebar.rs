//! `SideBar`: nav links, then the library block (group-by switch, search and the virtualized
//! folder/series list), with the refresh button pinned at the bottom.

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    AppContext as _, Context, ElementId, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, Window, div, prelude::*, px, rgb, rgba, uniform_list,
};

use crate::model::LibraryStructure;
use crate::platform::webview;
use crate::route::{Navigate, OpenFile, Route};
use crate::state::Stores;
use crate::ui::components::button::{ButtonVariant, button};
use crate::ui::components::text_input::{TextInput, TextInputEvent};
use crate::ui::icons::{Icon, icon};
use crate::ui::text::capitalize_words;
use crate::ui::theme;

const GUTTER: f32 = 12.0;
/// Space inside a box before its content, so all icons and titles share one left edge.
const INSET: f32 = 10.0;
const ITEM_H: f32 = 32.0;
const ROW_H: f32 = ITEM_H + 2.0;
/// The library block never gets shorter than this; the nav above it scrolls instead.
const LIBRARY_MIN_H: f32 = 232.0;

#[derive(Clone)]
enum Row {
    Group {
        uid: String,
        name: String,
        expanded: bool,
    },
    Dir {
        uid: String,
        name: String,
        indent: bool,
    },
}

struct RowsMemo {
    key: (u64, u64, LibraryStructure),
    rows: Rc<Vec<Row>>,
}

pub struct Sidebar {
    stores: Stores,
    search: Entity<TextInput>,
    expanded: HashSet<String>,
    expanded_rev: u64,
    scroll: UniformListScrollHandle,
    memo: Option<RowsMemo>,
    pub current: Route,
}

impl EventEmitter<Navigate> for Sidebar {}
impl EventEmitter<OpenFile> for Sidebar {}

impl Sidebar {
    pub fn new(stores: Stores, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("Search library…", cx));
        cx.subscribe(
            &search,
            |this, input, event: &TextInputEvent, cx| match event {
                // The current folder filters live as you type; Enter opens the Search page, which looks
                // through the whole library.
                TextInputEvent::Changed => {
                    let q = input.read(cx).value().trim().to_string();
                    this.stores
                        .library
                        .update(cx, |s, cx| s.set_search_query(q, cx));
                }
                TextInputEvent::Submit => {
                    let q = input.read(cx).value().trim().to_string();
                    this.stores
                        .library
                        .update(cx, |s, cx| s.set_search_query(q.clone(), cx));
                    if !q.is_empty() {
                        this.go(
                            Route::Library {
                                uid: None,
                                search: Some(q),
                            },
                            cx,
                        );
                    }
                }
                TextInputEvent::Cancel => {
                    input.update(cx, |i, cx| i.set_value("", cx));
                    this.stores
                        .library
                        .update(cx, |s, cx| s.set_search_query("", cx));
                }
            },
        )
        .detach();
        cx.observe(&stores.library, |_, _, cx| cx.notify()).detach();
        cx.observe(&stores.prefs, |_, _, cx| cx.notify()).detach();
        Self {
            stores,
            search,
            expanded: HashSet::new(),
            expanded_rev: 0,
            scroll: UniformListScrollHandle::new(),
            memo: None,
            current: Route::home(),
        }
    }

    fn rows(&mut self, cx: &gpui::App) -> Rc<Vec<Row>> {
        let lib = self.stores.library.read(cx);
        let key = (lib.revision, self.expanded_rev, lib.structure);
        if let Some(m) = &self.memo {
            if m.key == key {
                return m.rows.clone();
            }
        }
        let mut rows = Vec::new();
        if lib.structure == LibraryStructure::Series {
            rows.extend(lib.groups.iter().map(|g| Row::Dir {
                uid: g.uid.clone(),
                name: g.name.clone(),
                indent: false,
            }));
        } else {
            for g in &lib.groups {
                let expanded = self.expanded.contains(&g.uid);
                rows.push(Row::Group {
                    uid: g.uid.clone(),
                    name: g.name.clone(),
                    expanded,
                });
                if expanded {
                    rows.extend(lib.items(true, Some(&g.uid)).into_iter().map(|e| Row::Dir {
                        uid: e.uid,
                        name: e.name,
                        indent: true,
                    }));
                }
            }
        }
        let rows = Rc::new(rows);
        self.memo = Some(RowsMemo {
            key,
            rows: rows.clone(),
        });
        rows
    }

    fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        cx.emit(Navigate(route));
    }

    fn open_dir(&mut self, uid: String, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.set_value("", cx));
        self.stores
            .library
            .update(cx, |s, cx| s.set_search_query("", cx));
        self.go(
            Route::Library {
                uid: Some(uid),
                search: None,
            },
            cx,
        );
    }

    fn set_structure(&mut self, value: LibraryStructure, cx: &mut Context<Self>) {
        if self.stores.library.read(cx).structure == value {
            return;
        }
        self.stores
            .prefs
            .update(cx, |p, cx| p.update(cx, |p| p.structure = value));
        self.stores
            .library
            .update(cx, |s, cx| s.set_structure(value, cx));
    }

    fn nav_item(
        &self,
        id: &'static str,
        label: &'static str,
        glyph: Icon,
        route: Route,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        item(id, glyph, self.current == route)
            .on_click(cx.listener(move |this, _, _, cx| this.go(route.clone(), cx)))
            .child(capitalize_words(label))
    }

    fn structure_switch(structure: LibraryStructure, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::border_subtle())
            .children(
                [
                    (LibraryStructure::Folders, "Folders"),
                    (LibraryStructure::Series, "Series"),
                ]
                .map(|(value, label)| {
                    let selected = value == structure;
                    div()
                        .id(label)
                        .px(px(10.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(if selected {
                            theme::text()
                        } else {
                            theme::text_muted()
                        })
                        .when(selected, |s| s.bg(rgba(0xffffff1a)))
                        .when(!selected, |s| s.hover(|s| s.bg(rgba(0xffffff0f))))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_structure(value, cx)))
                        .child(label)
                }),
            )
    }

    fn section_title(title: &'static str) -> gpui::Div {
        div()
            .px(px(INSET))
            .text_size(px(11.0))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(0x8a8a8a))
            .child(title.to_uppercase())
    }

    fn section(title: &'static str) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.0))
            .px(px(GUTTER))
            .py(px(8.0))
            .border_t_1()
            .border_color(theme::border_subtle())
            .child(Self::section_title(title).pb(px(4.0)))
    }
}

fn item(id: impl Into<ElementId>, glyph: Icon, active: bool) -> gpui::Stateful<gpui::Div> {
    let tone = if active {
        theme::accent()
    } else {
        rgb(0xd8d8d8)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .flex_none()
        .gap(px(10.0))
        .w_full()
        .h(px(ITEM_H))
        .px(px(INSET))
        .rounded(px(6.0))
        .cursor_pointer()
        .text_size(px(14.0))
        .text_color(tone)
        .when(active, |s| {
            s.bg(rgba(0x34c3d11f))
                .font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .when(!active, |s| s.hover(|s| s.bg(rgba(0xffffff0f))))
        .child(icon(glyph, px(16.0)).text_color(tone))
}

impl Render for Sidebar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows(cx);

        let (structure, busy, progress, loading) = {
            let lib = self.stores.library.read(cx);
            (
                lib.structure,
                lib.refreshing() || lib.identify_progress().is_some(),
                lib.identify_progress(),
                lib.loading(),
            )
        };

        let (compact, pinned) = {
            let p = &self.stores.prefs.read(cx).prefs;
            (p.sidebar_compact, p.sidebar_pinned)
        };

        let refresh_label: SharedString = match progress {
            Some((done, total)) if total > 0 => format!("Identifying {done}/{total}").into(),
            Some(_) => "Identifying…".into(),
            None => "Refresh Libraries".into(),
        };

        let nav = (!compact).then(|| {
            div()
                .id("sidebar-nav")
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    Self::section("User")
                        .child(self.nav_item(
                            "nav-settings",
                            "Settings",
                            Icon::Gear,
                            Route::Settings,
                            cx,
                        ))
                        .child(self.nav_item(
                            "nav-oracle",
                            "Oracle",
                            Icon::Wand,
                            Route::Oracle,
                            cx,
                        )),
                )
                .child(
                    Self::section("Store")
                        .child(self.nav_item("nav-store", "Store", Icon::Shop, Route::Store, cx))
                        .child(self.nav_item(
                            "nav-downloads",
                            "Downloads",
                            Icon::Download,
                            Route::StoreDownloads,
                            cx,
                        ))
                        .child(self.nav_item(
                            "nav-pull-list",
                            "Pull list",
                            Icon::Pin,
                            Route::PullList,
                            cx,
                        )),
                )
                .child(
                    Self::section("Browse")
                        .child(self.nav_item(
                            "nav-recent",
                            "Recently added",
                            Icon::Bookmark,
                            Route::Recent,
                            cx,
                        ))
                        .child(self.nav_item(
                            "nav-reading",
                            "Keep reading",
                            Icon::BookOpen,
                            Route::Reading,
                            cx,
                        ))
                        .children(webview::available().then(|| {
                            self.nav_item("nav-browser", "Browser", Icon::Globe, Route::Browser, cx)
                        }))
                        .child(
                            item("nav-open-file", Icon::Folder, false)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(OpenFile)))
                                .child("Open file…"),
                        ),
                )
        });

        let search = (!compact).then(|| {
            div()
                .flex()
                .items_center()
                .flex_none()
                .gap(px(10.0))
                .h(px(34.0))
                .mx(px(GUTTER))
                .px(px(INSET))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme::border_subtle())
                .bg(rgba(0xffffff0a))
                .child(icon(Icon::Search, px(16.0)).text_color(rgb(0x8a8a8a)))
                .child(self.search.clone())
        });

        let refresh = (!compact).then(|| {
            div()
                .flex_none()
                .px(px(GUTTER))
                .py(px(10.0))
                .border_t_1()
                .border_color(theme::border_subtle())
                .child(
                    div()
                        .id("refresh-library")
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(34.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if busy {
                            rgba(0x34c3d173)
                        } else {
                            rgba(0xffffff24)
                        })
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(if busy { theme::accent() } else { rgb(0xc7c7c7) })
                        .when(!busy, |s| {
                            s.cursor_pointer()
                                .hover(|s| s.bg(rgba(0xffffff0f)).text_color(theme::text()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.stores
                                        .library
                                        .update(cx, |s, cx| s.refresh_with_prompt(cx));
                                }))
                        })
                        .child(refresh_label.to_uppercase()),
                )
        });

        let list = if rows.is_empty() {
            div()
                .p(px(16.0))
                .text_size(px(13.0))
                .text_color(rgb(0x9a9a9a))
                .text_center()
                .child(if loading {
                    "Loading Library…"
                } else {
                    "No Folders Found"
                })
                .into_any_element()
        } else {
            let rows_for_list = rows.clone();
            uniform_list(
                "sidebar-list",
                rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _w, cx| {
                    let active_uid = match &this.current {
                        Route::Library { uid: Some(uid), .. } => Some(uid.clone()),
                        _ => None,
                    };
                    range
                        .map(|ix| {
                            let row = match rows_for_list[ix].clone() {
                                Row::Group {
                                    uid,
                                    name,
                                    expanded,
                                } => {
                                    let id = SharedString::from(format!("group-{uid}"));
                                    item(id, Icon::Folder, false)
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if !this.expanded.remove(&uid) {
                                                this.expanded.insert(uid.clone());
                                            }
                                            this.expanded_rev += 1;
                                            cx.notify();
                                        }))
                                        .child(entry_name(&name))
                                        .child(
                                            icon(
                                                if expanded {
                                                    Icon::ChevronDown
                                                } else {
                                                    Icon::ChevronRight
                                                },
                                                px(14.0),
                                            )
                                            .text_color(rgb(0x8a8a8a)),
                                        )
                                }
                                Row::Dir { uid, name, indent } => {
                                    let id = SharedString::from(format!("dir-{uid}"));
                                    let active = active_uid.as_deref() == Some(uid.as_str());
                                    item(id, Icon::Folder, active)
                                        .when(indent, |s| s.pl(px(INSET + 16.0)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_dir(uid.clone(), cx)
                                        }))
                                        .child(entry_name(&name))
                                }
                            };
                            div().w_full().h(px(ROW_H)).px(px(GUTTER)).child(row)
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .into_any_element()
        };

        let library = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(LIBRARY_MIN_H))
            .gap(px(8.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(theme::border_subtle())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_none()
                    .px(px(GUTTER))
                    .child(Self::section_title("Library"))
                    .child(Self::structure_switch(structure, cx)),
            )
            .children(search)
            .child(div().flex_1().min_h_0().pb(px(4.0)).child(list));

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(theme::sidebar_width())
            .h_full()
            .bg(theme::bg_panel())
            .border_r_1()
            .border_color(theme::border_subtle())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_none()
                    .px(px(GUTTER))
                    .py(px(6.0))
                    .child(
                        button(
                            "sidebar-compact",
                            if compact { "Show More" } else { "Show Less" },
                            ButtonVariant::Ghost,
                            cx.listener(|this, _, _, cx| {
                                this.stores.prefs.update(cx, |p, cx| {
                                    p.update(cx, |p| p.sidebar_compact = !p.sidebar_compact)
                                });
                            }),
                        )
                        .min_w_0()
                        // The button's 1 px border counts towards the shared left edge.
                        .px(px(INSET - 1.0)),
                    )
                    .child(
                        div()
                            .id("sidebar-pin")
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff0f)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.stores.prefs.update(cx, |p, cx| {
                                    p.update(cx, |p| p.sidebar_pinned = !p.sidebar_pinned)
                                });
                            }))
                            .child(icon(Icon::Pin, px(16.0)).text_color(if pinned {
                                theme::accent()
                            } else {
                                rgb(0x8a8a8a)
                            })),
                    ),
            )
            .children(nav)
            .child(library)
            .children(refresh)
    }
}

fn entry_name(name: &str) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .child(capitalize_words(name))
}
