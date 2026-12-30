//! Reader: page images as a continuous vertical scroll, one horizontal page at a time or an open
//! book ([`spread`]), resume position, zoom, bookmarks, progress saving.
//!
//! **Page numbering.** The server is 1-based with `totalPages = N`. Items use a
//! clean 1..N model: item `i` is server page `i + 1`.
//!
//! The vertical viewer is a GPUI variable-height `list`. Each page's height is `width * aspect`,
//! where the aspect comes from the image header (`PageImages`) and defaults to [`DEFAULT_ASPECT`]
//! until known. The list's scroll position also holds the current page in the paged modes.

mod spread;

use gpui::{
    AnyElement, App, Context, DispatchPhase, EventEmitter, FocusHandle, Focusable, HitboxBehavior,
    ImageSource, InteractiveElement, IntoElement, KeyDownEvent, ListAlignment, ListOffset,
    ListState, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, ParentElement, Pixels,
    Point, Render, ScrollDelta, ScrollHandle, ScrollWheelEvent, StatefulInteractiveElement, Styled,
    StyledImage as _, Task, Window, WindowControlArea, canvas, div, img, list, point, prelude::*,
    px, relative, rgb, rgba,
};

use crate::api::ApiClient;
use crate::model::{Bookmark, LibraryEntry, ReadingMode};
use crate::route::{BackToLibrary, Navigate, Route};
use crate::runtime;
use crate::state::Stores;
use crate::state::local_progress;
use crate::state::reader_images::{LocalArchive, PageImages, PageImg, ReaderSource};
use crate::ui::components::button::{ButtonVariant, button};
use crate::ui::components::tab_bar::TabBar;
use crate::ui::components::text_input::{TextInput, TextInputEvent};
use crate::ui::icons::{Icon, icon};
use crate::ui::pages::common::prefs_dropdown;
use crate::ui::pages::settings::HoverTip;
use crate::ui::shell::window_controls::window_controls;
use crate::ui::theme;

use self::spread::{Book, Spread, Turn, book_view, is_wide, spread_at};

pub const BASE_WIDTH: f32 = 900.0;
pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 3.0;
pub const ZOOM_STEP: f32 = 0.1;
/// Page height / width used until the real image has been seen.
pub const DEFAULT_ASPECT: f32 = 1.5;
/// Pages loaded on each side of the saved page before the reader opens (`PRELOAD_WINDOW`).
pub const PRELOAD_WINDOW: u32 = 2;
const TOOLBAR_HEIGHT: f32 = 56.0;
/// Pixels per wheel line for notched (non-pixel) wheels.
const WHEEL_LINE_PX: f32 = 24.0;
/// Time constant of the scroll easing: ~63 % of the remaining distance is covered per `TAU`.
const SCROLL_TAU: f32 = 0.08;
/// Horizontal mode fits a page to the width when fitting its height makes it wider than the viewer
/// by up to this factor.
const MAX_SNAP_OVERFLOW: f32 = 1.2;
const MIN_STRETCH_OVERFLOW: f32 = 0.95;
/// Wheel events closer together than this are one gesture. A touchpad swipe turns at most one page.
const SWIPE_GAP: std::time::Duration = std::time::Duration::from_millis(200);
/// Pixels the mouse may move while pressed and still count as a click.
const DRAG_THRESHOLD: f64 = 4.0;

/// `floor(min(3, viewerWidth / 900) * 100) / 100`, never below 1 (`useReaderZoom`).
pub fn max_zoom(viewer_w: f32) -> f32 {
    (((viewer_w / BASE_WIDTH).min(ZOOM_MAX) * 100.0).floor() / 100.0).max(1.0)
}

pub fn clamp_zoom(zoom: f32, max: f32) -> f32 {
    ((zoom * 100.0).round() / 100.0).clamp(ZOOM_MIN, max)
}

/// Whether content at scroll `offset` (`-max..=0`) can move by `delta` (negative = towards its end).
fn can_scroll(offset: f32, max: f32, delta: f32) -> bool {
    if delta < 0.0 {
        offset > 0.5 - max
    } else {
        offset < -0.5
    }
}

pub fn page_width(zoom: f32, viewer_w: f32) -> f32 {
    (BASE_WIDTH * zoom).min(viewer_w.max(1.0))
}

/// `(width, height)` of a horizontal-mode page: it fills the viewer's height unless that makes it
/// slightly too wide, in which case it fills the width. With `stretch`, a slightly too narrow page
/// is widened to the viewer.
pub fn horizontal_page_size(
    aspect: f32,
    zoom: f32,
    viewer_w: f32,
    viewer_h: f32,
    stretch: bool,
) -> (f32, f32) {
    let overflow = viewer_h / aspect / viewer_w.max(1.0);
    let (w, h) = if overflow > 1.0 && overflow <= MAX_SNAP_OVERFLOW {
        (viewer_w, viewer_w * aspect)
    } else if stretch && (MIN_STRETCH_OVERFLOW..=1.0).contains(&overflow) {
        (viewer_w, viewer_h)
    } else {
        (viewer_h / aspect, viewer_h)
    };
    (w * zoom, h * zoom)
}

pub fn floor_to_device_px(length: f32, scale: f32) -> f32 {
    // The margin keeps a length that is already whole from losing a pixel to float error.
    (length * scale + 0.01).floor() / scale
}

/// Pages (1-based, inclusive) to warm around `saved`.
pub fn preload_range(total: u32, saved: u32) -> Option<std::ops::RangeInclusive<u32>> {
    if total == 0 {
        return None;
    }
    let saved = saved.clamp(1, total);
    Some(saved.saturating_sub(PRELOAD_WINDOW).max(1)..=(saved + PRELOAD_WINDOW).min(total))
}

pub fn parse_page_input(text: &str, total: u32) -> Option<u32> {
    let n: u64 = text.trim().parse().ok()?;
    Some(n.clamp(1, total.max(1) as u64) as u32)
}

/// `(readPer, read)` for being on `page` of `total`: `readPer = round2(page / total * 100)`.
pub fn progress(page: u32, total: u32) -> (f32, bool) {
    let total = total.max(1);
    let per = (page as f32 / total as f32 * 100.0 * 100.0).round() / 100.0;
    (per, page >= total)
}

/// The item (0-based) with the largest visible area. `top_ix`/`offset` come from the list's scroll
/// position; `height(ix)` is the item height. When the last item's bottom is on screen the last
/// page wins, so the reader can reach 100 % even if the previous page still covers more.
pub fn most_visible(
    top_ix: usize,
    offset: f32,
    viewport_h: f32,
    total: usize,
    height: impl Fn(usize) -> f32,
) -> usize {
    if total == 0 {
        return 0;
    }
    let top_ix = top_ix.min(total - 1);
    let mut y = -offset;
    let mut best = (top_ix, -1.0_f32);
    let mut ix = top_ix;
    while ix < total && y < viewport_h {
        let h = height(ix);
        if ix == total - 1 && y + h <= viewport_h + 1.0 {
            return ix;
        }
        let overlap = ((y + h).min(viewport_h) - y.max(0.0)).max(0.0);
        if overlap > best.1 + 0.5 {
            best = (ix, overlap);
        }
        y += h;
        ix += 1;
    }
    best.0
}

enum Load {
    Loading,
    Error(String),
    Ready(Loaded),
}

struct Loaded {
    list: ListState,
    total: u32,
    bookmarks: Vec<Bookmark>,
    /// Page the reader opened on. Progress is only written once the reader has moved off it, so
    /// only opening a comic (e.g. one marked read) never rewrites its progress.
    initial: u32,
    touched: bool,
}

#[derive(Clone, Copy)]
enum Scroll {
    Idle,
    Easing {
        /// Pixels still to scroll (positive = down); eased out a little every frame.
        pending: f32,
        last_frame: Option<std::time::Instant>,
    },
}

impl Scroll {
    fn pending(self) -> f32 {
        match self {
            Scroll::Idle => 0.0,
            Scroll::Easing { pending, .. } => pending,
        }
    }

    fn last_frame(self) -> Option<std::time::Instant> {
        match self {
            Scroll::Idle => None,
            Scroll::Easing { last_frame, .. } => last_frame,
        }
    }

    fn push(self, dy: f32, cap: f32) -> Scroll {
        let pending = (self.pending() + dy).clamp(-cap, cap);
        if pending == 0.0 {
            Scroll::Idle
        } else {
            Scroll::Easing {
                pending,
                last_frame: self.last_frame(),
            }
        }
    }
}

/// Paged modes: how far the wheel has gone past the edge of a page that scrolls.
#[derive(Clone, Copy)]
struct Grace {
    vertical: bool,
    /// Pixels past the edge; positive past the end, negative before the start.
    past: f32,
    /// The part of `past` on screen, eased towards it.
    shown: f32,
    last_wheel: std::time::Instant,
    last_frame: std::time::Instant,
}

pub struct ReaderPage {
    source: ReaderSource,
    tab_bar: Option<gpui::Entity<TabBar>>,
    stores: Stores,
    images: gpui::Entity<PageImages>,
    load: Load,
    /// 1-based page currently most visible.
    current: u32,
    header_visible: bool,
    bookmarks_open: bool,
    bookmarks_scroll: ScrollHandle,
    refreshing: bool,
    zoom: f32,
    viewer_w: f32,
    viewer_h: f32,
    last_page_w: f32,
    scroll: Scroll,
    mode: ReadingMode,
    turn: Option<Turn>,
    page_scroll: ScrollHandle,
    /// Paged modes: the last wheel event, and whether its gesture already turned a page.
    last_wheel: Option<(std::time::Instant, bool)>,
    grace: Option<Grace>,
    /// Paged modes: where the mouse went down on the page and the scroll offset at that moment.
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    focus: FocusHandle,
    page_input: gpui::Entity<TextInput>,
    _task: Option<Task<()>>,
    /// Pending debounced write of a local file's page; replacing it cancels the previous one.
    _local_save: Option<Task<()>>,
}

impl EventEmitter<Navigate> for ReaderPage {}
impl EventEmitter<BackToLibrary> for ReaderPage {}

impl ReaderPage {
    pub fn new(
        source: ReaderSource,
        tab_bar: Option<gpui::Entity<TabBar>>,
        stores: Stores,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let client = stores.comics.read(cx).client.clone();
        let images = cx.new(|cx| PageImages::new(source.clone(), client, cx));
        cx.observe(&images, |this, images, cx| {
            // A page's real size is known: its list item must be measured again.
            let sized = images.update(cx, |s, _| s.take_newly_sized());
            if let Some(list) = this.list() {
                for p in sized {
                    list.remeasure_items(p as usize - 1..p as usize);
                }
            }
            cx.notify();
        })
        .detach();
        cx.observe(&stores.library, |_, _, cx| cx.notify()).detach();
        cx.observe(&stores.prefs, |_, _, cx| cx.notify()).detach();

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let page_input = cx.new(|cx| TextInput::new("", cx).with_value("1"));
        cx.subscribe_in(
            &page_input,
            window,
            |this, input, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Changed => {
                    let text = input.read(cx).value();
                    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                    if digits != text {
                        input.update(cx, |i, cx| i.set_value(digits, cx));
                    }
                }
                TextInputEvent::Submit => {
                    let text = input.read(cx).value().to_string();
                    if let Some(page) = parse_page_input(&text, this.total()) {
                        this.go_to_page(page, cx);
                    }
                    window.focus(&this.focus, cx);
                    this.sync_page_input(true, window, cx);
                }
                TextInputEvent::Cancel => {
                    window.focus(&this.focus, cx);
                    this.sync_page_input(true, window, cx);
                }
            },
        )
        .detach();
        let input_focus = page_input.read(cx).focus_handle(cx);
        cx.on_focus(&input_focus, window, |this, _, cx| {
            this.page_input.update(cx, |i, cx| i.select_all(cx));
        })
        .detach();
        let prefs = &stores.prefs.read(cx).prefs;
        let (zoom, mode) = (prefs.zoom, prefs.reading_mode);
        let size = window.viewport_size();
        let mut this = Self {
            source,
            tab_bar,
            stores,
            images,
            load: Load::Loading,
            current: 1,
            header_visible: true,
            bookmarks_open: false,
            bookmarks_scroll: ScrollHandle::new(),
            refreshing: false,
            zoom,
            viewer_w: f32::from(size.width),
            viewer_h: f32::from(size.height),
            last_page_w: 0.0,
            scroll: Scroll::Idle,
            mode,
            turn: None,
            page_scroll: ScrollHandle::new(),
            last_wheel: None,
            grace: None,
            drag: None,
            focus,
            page_input,
            _task: None,
            _local_save: None,
        };
        this.load(cx);
        this
    }

    /// The library comic being read; `None` for a local file, which has no library entry.
    fn uid(&self) -> Option<&str> {
        match &self.source {
            ReaderSource::Library { uid } => Some(uid),
            ReaderSource::LocalFile { .. } => None,
        }
    }

    fn list(&self) -> Option<&ListState> {
        match &self.load {
            Load::Ready(l) => Some(&l.list),
            _ => None,
        }
    }

    fn total(&self) -> u32 {
        match &self.load {
            Load::Ready(l) => l.total,
            _ => 0,
        }
    }

    fn bookmarks(&self) -> &[Bookmark] {
        match &self.load {
            Load::Ready(l) => &l.bookmarks,
            _ => &[],
        }
    }

    /// `useComicPages.loadPages`: wait for the comic cache, list pages, warm the pages around the
    /// saved position, then show the viewer scrolled there. Bookmarks are optional.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        if let ReaderSource::LocalFile { path } = &self.source {
            return self.load_local(path.clone(), cx);
        }
        let Some(uid) = self.uid().map(str::to_owned) else {
            return;
        };
        let Some(client) = self.stores.comics.read(cx).client.clone() else {
            self.load = Load::Error("Server is not ready".into());
            return;
        };
        let comics = self.stores.comics.clone();
        let images = self.images.clone();
        cx.notify();
        self._task = Some(cx.spawn(async move |this, cx| {
            for _ in 0..100 {
                if cx.update(|cx| comics.read(cx).ready) {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
            }
            let saved = cx.update(|cx| {
                comics
                    .read(cx)
                    .get(&uid)
                    .map(|c| c.current_page)
                    .unwrap_or(0)
            });

            let (c, id) = (client.clone(), uid.clone());
            let pages = runtime::run(async move { c.reader_pages(&id).await }).await;
            let total = match pages {
                Ok(p) if !p.pages.is_empty() => p.pages.len() as u32,
                Ok(_) => return fail(&this, cx, "No pages found in comic".into()),
                Err(e) => return fail(&this, cx, e.to_string()),
            };
            let saved = saved.clamp(1, total);
            if let Some(range) = preload_range(total, saved) {
                let warm =
                    cx.update(|cx| images.update(cx, |s, cx| s.load_window(range, saved, cx)));
                warm.await;
            }
            let bookmarks = fetch_bookmarks(client, uid).await;
            this.update(cx, |t, cx| t.apply_pages(total, saved, bookmarks, cx))
                .ok();
        }));
    }

    /// Local file: list the archive's pages in-process and open on the remembered page (page 1
    /// when none is saved or the file was finished).
    fn load_local(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let images = self.images.clone();
        cx.notify();
        self._task = Some(cx.spawn(async move |this, cx| {
            let opened = runtime::run(async move {
                tokio::task::spawn_blocking(move || {
                    let local = LocalArchive::open(path.clone())?;
                    let bookmarks = local.bookmarks();
                    let saved = local_progress::resume_page(&path, local.len());
                    Ok((local, bookmarks, saved))
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            })
            .await;
            let (local, bookmarks, saved) = match opened {
                Ok((l, b, s)) => (std::sync::Arc::new(l), b, s),
                Err(e) => return fail(&this, cx, e),
            };
            let total = local.len();
            cx.update(|cx| images.update(cx, |s, _| s.set_local(local)));
            if let Some(range) = preload_range(total, saved) {
                let warm =
                    cx.update(|cx| images.update(cx, |s, cx| s.load_window(range, saved, cx)));
                warm.await;
            }
            this.update(cx, |t, cx| t.apply_pages(total, saved, bookmarks, cx))
                .ok();
        }));
    }

    fn sync_page_input(&mut self, force: bool, window: &Window, cx: &mut Context<Self>) {
        let focused = self.page_input.read(cx).focus_handle(cx).is_focused(window);
        if focused && !force {
            return;
        }
        let want = self.current.to_string();
        if self.page_input.read(cx).value() != want {
            self.page_input.update(cx, |i, cx| i.set_value(want, cx));
        }
    }

    /// Install a fresh page list and scroll to `page`.
    fn apply_pages(
        &mut self,
        total: u32,
        page: u32,
        bookmarks: Vec<Bookmark>,
        cx: &mut Context<Self>,
    ) {
        let list = ListState::new(total as usize, ListAlignment::Top, px(1500.0));
        list.scroll_to(ListOffset {
            item_ix: page as usize - 1,
            offset_in_item: px(0.0),
        });
        self.load = Load::Ready(Loaded {
            list,
            total,
            bookmarks,
            initial: page,
            touched: false,
        });
        self.current = page;
        self.refreshing = false;
        self.last_page_w = 0.0;
        cx.notify();
    }

    /// Re-list pages (evicts the server's archive cache), keeping the reading position.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        let Some(uid) = self.uid().map(str::to_owned) else {
            return;
        };
        let Some(client) = self.stores.comics.read(cx).client.clone() else {
            return;
        };
        self.refreshing = true;
        let page = self.current;
        let images = self.images.clone();
        cx.notify();
        self._task = Some(cx.spawn(async move |this, cx| {
            let (c, id) = (client.clone(), uid.clone());
            match runtime::run(async move { c.reader_refresh(&id).await }).await {
                Ok(p) if !p.pages.is_empty() => {
                    let total = p.pages.len() as u32;
                    let bookmarks = fetch_bookmarks(client, uid).await;
                    cx.update(|cx| images.update(cx, |s, cx| s.reset(cx)));
                    this.update(cx, |t, cx| {
                        t.apply_pages(total, page.min(total), bookmarks, cx)
                    })
                    .ok();
                }
                Ok(_) => fail(&this, cx, "No pages found in comic".into()),
                Err(e) => fail(&this, cx, e.to_string()),
            }
        }));
    }

    /// Queue `dy` pixels (positive = down) to be scrolled with easing instead of in one jump.
    fn scroll_smooth(&mut self, dy: f32, cx: &mut Context<Self>) {
        let cap = self.viewer_h * 4.0;
        self.scroll = self.scroll.push(dy, cap);
        cx.notify();
    }

    /// Apply this frame's share of the pending scroll and ask for another frame while any is left.
    fn step_scroll(&mut self, list: &ListState, window: &mut Window) {
        let Scroll::Easing {
            pending,
            last_frame,
        } = self.scroll
        else {
            return;
        };
        let now = std::time::Instant::now();
        let dt = last_frame
            .map_or(1.0 / 60.0, |t| (now - t).as_secs_f32())
            .min(0.05);
        let ideal = pending * (1.0 - (-dt / SCROLL_TAU).exp());
        let mut step = ideal.round();
        if step == 0.0 {
            step = pending.signum();
        }
        if step.abs() > pending.abs() {
            step = pending;
        }
        let pending = pending - step;
        let at_edge = if self.mode == ReadingMode::Vertical {
            list.scroll_by(px(step));
            false
        } else {
            let offset = self.page_scroll.offset();
            let y = offset.y - px(step);
            let clamped = y.clamp(-self.page_scroll.max_offset().y, px(0.0));
            self.page_scroll.set_offset(point(offset.x, clamped));
            clamped != y
        };
        self.scroll = if pending.abs() >= 0.5 && !at_edge {
            window.request_animation_frame();
            Scroll::Easing {
                pending,
                last_frame: Some(now),
            }
        } else {
            Scroll::Idle
        };
    }

    fn go_to_page(&mut self, page: u32, cx: &mut Context<Self>) {
        self.scroll = Scroll::Idle;
        self.turn = None;
        self.drag = None;
        self.land(true);
        if let Some(list) = self.list() {
            let page = page.clamp(1, self.total().max(1));
            list.scroll_to(ListOffset {
                item_ix: page as usize - 1,
                offset_in_item: px(0.0),
            });
            self.bookmarks_open = false;
            cx.notify();
        }
    }

    fn spread(&self, cx: &App) -> Option<Spread> {
        if self.mode != ReadingMode::DoublePage {
            return None;
        }
        let page = self.list()?.logical_scroll_top().item_ix as u32 + 1;
        Some(self.spread_of(page, cx))
    }

    fn spread_of(&self, page: u32, cx: &App) -> Spread {
        let total = self.total();
        let images = self.images.read(cx);
        spread_at(page.min(total), total, |p| {
            images.aspect(p).is_some_and(is_wide)
        })
    }

    fn book(&self, spread: Spread, zoom: f32, scale: f32, cx: &App) -> Book {
        let images = self.images.read(cx);
        Book::new(
            spread,
            self.total(),
            |p| images.aspect(p).unwrap_or(DEFAULT_ASPECT),
            self.stores.prefs.read(cx).prefs.fit_width,
            zoom,
            self.viewer_w - spread::MARGIN_X * 2.0,
            self.viewer_h - spread::MARGIN_Y * 2.0,
        )
        .snapped(scale)
    }

    fn page_size(&self, page: u32, zoom: f32, scale: f32, cx: &App) -> Option<(f32, f32)> {
        let aspect = self.images.read(cx).aspect(page).unwrap_or(DEFAULT_ASPECT);
        let (w, h) = match self.mode {
            ReadingMode::DoublePage => {
                let spread = self.spread_of(page, cx);
                return self.book(spread, zoom, scale, cx).image_size(page);
            }
            ReadingMode::Vertical => {
                let w = floor_to_device_px(page_width(zoom, self.viewer_w), scale);
                (w, w * aspect)
            }
            ReadingMode::Horizontal | ReadingMode::HorizontalRtl => {
                let stretch = self.stores.prefs.read(cx).prefs.stretch_pages;
                horizontal_page_size(aspect, zoom, self.viewer_w, self.viewer_h, stretch)
            }
        };
        Some((floor_to_device_px(w, scale), floor_to_device_px(h, scale)))
    }

    /// Paged modes: the page a turn leads to, unless the comic ends there.
    fn turn_target(&self, forward: bool, cx: &App) -> Option<u32> {
        let page = self.list()?.logical_scroll_top().item_ix as u32 + 1;
        let (first, last) = self.spread(cx).unwrap_or((page, page));
        let page = if forward { last + 1 } else { first - 1 };
        (1..=self.total()).contains(&page).then_some(page)
    }

    fn turn_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(page) = self.turn_target(forward, cx) else {
            return;
        };
        let from = self.spread(cx);
        self.go_to_page(page, cx);
        self.land(forward);
        self.turn = from.map(|from| Turn {
            from,
            forward,
            started: std::time::Instant::now(),
        });
    }

    /// Paged modes: show the start of the page in reading order, or its end when paging back. The
    /// offsets are out of range on purpose: layout clamps them to the new page.
    fn land(&mut self, at_start: bool) {
        const END: f32 = -1.0e6;
        let edge = |start: bool| px(if start { 0.0 } else { END });
        let rtl = self.mode == ReadingMode::HorizontalRtl;
        self.grace = None;
        self.page_scroll
            .set_offset(point(edge(at_start != rtl), edge(at_start)));
    }

    /// Paged modes: whether the page can still scroll by `dy` (positive = down) once the pending
    /// easing is done.
    fn can_scroll_page(&self, dy: f32) -> bool {
        let y = f32::from(self.page_scroll.offset().y) - self.scroll.pending();
        let max = f32::from(self.page_scroll.max_offset().y);
        can_scroll(y, max, -dy)
    }

    /// Paged modes: scroll within the page, or turn it when it is at its edge. A held key stops at
    /// the edge of a page that scrolls.
    fn scroll_or_turn(&mut self, dy: f32, held: bool, cx: &mut Context<Self>) {
        if self.can_scroll_page(dy) {
            self.scroll_smooth(dy, cx);
        } else if !held || self.page_scroll.max_offset().y <= px(0.5) {
            self.turn_page(dy > 0.0, cx);
        }
    }

    /// Paged modes: the wheel scrolls within the page. Past its edge the wheel
    /// first moves through a grace strip, so scrolling to the end does not run into the next page;
    /// a page that fits turns at once. Returns whether the event was used up.
    fn wheel_page(&mut self, ev: &ScrollWheelEvent, cx: &mut Context<Self>) -> bool {
        let delta = ev.delta.pixel_delta(px(WHEEL_LINE_PX));
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        let vertical = dy.abs() > dx.abs();
        let d = if vertical { dy } else { dx };
        if d == 0.0 {
            return false;
        }
        let max = self.page_scroll.max_offset();
        let max = f32::from(if vertical { max.y } else { max.x });
        // Windows touchpads report fractions of a line instead of pixels.
        let (lines, touchpad) = match ev.delta {
            ScrollDelta::Pixels(_) => (false, true),
            ScrollDelta::Lines(l) => (true, l.x.abs().max(l.y.abs()) < 1.0),
        };
        let now = std::time::Instant::now();
        let turned = self
            .last_wheel
            .filter(|(t, _)| now - *t < SWIPE_GAP)
            .map(|(_, turned)| turned);
        self.last_wheel = Some((now, turned == Some(true)));
        if touchpad && turned == Some(true) {
            // What is left of the swipe that turned the page must not scroll the new one.
            return true;
        }
        if let Some(grace) = self.grace
            && grace.vertical == vertical
            && grace.past * d > 0.0
        {
            // Scrolling back leaves the grace strip before it moves the page.
            let past = grace.past - d;
            self.set_grace(vertical, if past * d > 0.0 { past } else { 0.0 }, now, cx);
            return true;
        }
        let room = if vertical {
            self.can_scroll_page(-dy)
        } else {
            can_scroll(f32::from(self.page_scroll.offset().x), max, dx)
        };
        if room {
            if vertical && lines {
                self.scroll_smooth(-dy, cx);
                return true;
            }
            return false;
        }
        if vertical && self.scroll.pending() != 0.0 {
            // Still easing towards the edge: the strip starts once the page is there.
            return true;
        }
        let mirrored = !vertical && self.mode == ReadingMode::HorizontalRtl;
        let forward = (d < 0.0) != mirrored;
        if self.turn_target(forward, cx).is_none() {
            return true;
        }
        if max > 0.5 {
            let past = self
                .grace
                .filter(|g| g.vertical == vertical)
                .map_or(0.0, |g| g.past)
                - d;
            if past.abs() < self.stores.prefs.read(cx).prefs.turn_grace_px {
                self.set_grace(vertical, past, now, cx);
                return true;
            }
        } else if touchpad && turned.is_some() {
            return true;
        }
        self.turn_page(forward, cx);
        self.last_wheel = Some((now, true));
        true
    }

    fn set_grace(
        &mut self,
        vertical: bool,
        past: f32,
        now: std::time::Instant,
        cx: &mut Context<Self>,
    ) {
        let (shown, last_frame) = self
            .grace
            .filter(|g| g.vertical == vertical)
            .map_or((0.0, now), |g| (g.shown, g.last_frame));
        self.grace = Some(Grace {
            vertical,
            past,
            shown,
            last_wheel: now,
            last_frame,
        });
        cx.notify();
    }

    fn step_grace(&mut self, window: &mut Window, cx: &App) {
        let Some(mut grace) = self.grace else {
            return;
        };
        let now = std::time::Instant::now();
        let hold = self.stores.prefs.read(cx).prefs.turn_grace_hold_ms;
        if (now - grace.last_wheel).as_millis() > hold.into() {
            grace.past = 0.0;
        }
        let dt = (now - grace.last_frame).as_secs_f32().min(0.05);
        grace.shown += (grace.past - grace.shown) * (1.0 - (-dt / SCROLL_TAU).exp());
        grace.last_frame = now;
        let resting = grace.past == 0.0 && grace.shown.abs() < 0.5;
        self.grace = (!resting).then_some(grace);
        if !resting {
            window.request_animation_frame();
        }
    }

    fn drag_page(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        }
        let Some((from, offset)) = self.drag else {
            return;
        };
        let moved = ev.position - from;
        if moved.magnitude() > DRAG_THRESHOLD {
            self.scroll = Scroll::Idle;
            self.page_scroll.set_offset(offset + moved);
            cx.notify();
        }
    }

    /// Paged modes zoom relative to a page that already fits, so their limit is not tied to the
    /// viewer's width.
    fn zoom_limit(&self) -> f32 {
        if self.mode == ReadingMode::Vertical {
            max_zoom(self.viewer_w)
        } else {
            ZOOM_MAX
        }
    }

    fn set_fit_width(&mut self, fit: bool, cx: &mut Context<Self>) {
        self.scroll = Scroll::Idle;
        self.stores
            .prefs
            .update(cx, |p, cx| p.update(cx, |p| p.fit_width = fit));
        self.zoom_to(1.0, cx);
        self.land(true);
    }

    fn zoom_to(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = clamp_zoom(zoom, self.zoom_limit());
        if (zoom - self.zoom).abs() < 1e-4 {
            return;
        }
        if self.mode != ReadingMode::Vertical {
            // Keep the middle of the viewer in place.
            let ratio = zoom / self.zoom.clamp(ZOOM_MIN, self.zoom_limit());
            let middle = point(px(self.viewer_w / 2.0), px(self.viewer_h / 2.0));
            let offset = self.page_scroll.offset();
            self.scroll = Scroll::Idle;
            self.page_scroll
                .set_offset(middle - (middle - offset) * ratio);
        }
        self.zoom = zoom;
        self.stores
            .prefs
            .update(cx, |p, cx| p.update(cx, |p| p.zoom = zoom));
        cx.notify();
    }

    fn zoom_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        let current = self.zoom.min(self.zoom_limit());
        self.zoom_to(current + delta, cx);
    }

    /// `useReaderProgress`: every page change is written through the debounced comic cache.
    fn on_page_changed(&mut self, cx: &mut Context<Self>) {
        let spread = self.spread(cx);
        let Load::Ready(loaded) = &mut self.load else {
            return;
        };
        // A spread counts as its last page, which need not be the one the reader opened on.
        let (first, last) = spread.unwrap_or((self.current, self.current));
        if !loaded.touched && (first..=last).contains(&loaded.initial) {
            return;
        }
        loaded.touched = true;
        let (page, total) = (self.current, loaded.total);
        let Some(uid) = self.uid().map(str::to_owned) else {
            if let ReaderSource::LocalFile { path } = &self.source {
                let path = path.clone();
                self._local_save = Some(cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                    cx.background_executor()
                        .spawn(async move { local_progress::save_page(&path, page) })
                        .await;
                }));
            }
            return;
        };
        let (per, read) = progress(page, total);
        self.stores.comics.update(cx, |s, cx| {
            s.update(&uid, cx, |c| {
                c.read_per = per;
                c.current_page = page;
                c.read = read;
            })
        });
    }

    /// `ReaderNext`: the entry after this one in its folder.
    fn next_entry(&self, cx: &App) -> Option<LibraryEntry> {
        let uid = self.uid()?;
        let lib = self.stores.library.read(cx);
        let entry = lib.find_entry(uid)?;
        let parent = (!entry.parent_id.is_empty()).then(|| entry.parent_id.clone());
        let siblings = lib.items(false, parent.as_deref());
        let ix = siblings.iter().position(|e| e.uid == uid)?;
        siblings.into_iter().skip(ix + 1).find(|e| !e.did)
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let m = &ev.keystroke.modifiers;
        if m.secondary() {
            match key {
                "=" | "+" | "add" => self.zoom_by(ZOOM_STEP, cx),
                "-" | "subtract" => self.zoom_by(-ZOOM_STEP, cx),
                "0" => self.zoom_to(1.0, cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        // Space on a focused control presses it rather than scrolling.
        if key == "space" && !self.focus.is_focused(window) {
            return;
        }
        let page_px = self.viewer_h * 0.9;
        let horizontal = self.mode != ReadingMode::Vertical;
        let double_page = self.mode == ReadingMode::DoublePage;
        match key {
            "right" if double_page => self.turn_page(true, cx),
            "left" if double_page => self.turn_page(false, cx),
            "down" if horizontal => self.scroll_or_turn(80.0, ev.is_held, cx),
            "up" if horizontal => self.scroll_or_turn(-80.0, ev.is_held, cx),
            "pagedown" if horizontal => self.scroll_or_turn(page_px, ev.is_held, cx),
            "pageup" if horizontal => self.scroll_or_turn(-page_px, ev.is_held, cx),
            "space" if horizontal => {
                let dy = if m.shift { -page_px } else { page_px };
                self.scroll_or_turn(dy, ev.is_held, cx);
            }
            "end" if horizontal => self.go_to_page(self.total(), cx),
            "escape" if self.bookmarks_open => {
                self.bookmarks_open = false;
                cx.notify();
            }
            "escape" => cx.emit(BackToLibrary),
            "pagedown" => self.scroll_smooth(page_px, cx),
            "space" if m.shift => self.scroll_smooth(-page_px, cx),
            "space" => self.scroll_smooth(page_px, cx),
            "pageup" => self.scroll_smooth(-page_px, cx),
            "down" => self.scroll_smooth(80.0, cx),
            "up" => self.scroll_smooth(-80.0, cx),
            "home" => self.go_to_page(1, cx),
            "end" => {
                self.scroll = Scroll::Idle;
                if let Some(l) = self.list() {
                    l.scroll_to_end();
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

fn fail(this: &gpui::WeakEntity<ReaderPage>, cx: &mut gpui::AsyncApp, message: String) {
    this.update(cx, |t, cx| {
        t.load = Load::Error(message);
        t.refreshing = false;
        cx.notify();
    })
    .ok();
}

async fn fetch_bookmarks(client: ApiClient, uid: String) -> Vec<Bookmark> {
    runtime::run(async move { client.bookmarks(&uid).await })
        .await
        .unwrap_or_default()
}

impl Focusable for ReaderPage {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn tool_button(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(36.0))
        .px(px(12.0))
        .rounded(px(8.0))
        .text_size(px(13.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(theme::text())
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()))
}

impl ReaderPage {
    fn toolbar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spinning = self.refreshing;
        let title: gpui::SharedString = match &self.source {
            ReaderSource::Library { uid } => self
                .stores
                .library
                .read(cx)
                .find_entry(uid)
                .map(|e| e.name.clone())
                .unwrap_or_default(),
            ReaderSource::LocalFile { path } => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
        .into();
        let is_library = self.uid().is_some();
        div()
            .flex()
            .items_center()
            .h(px(TOOLBAR_HEIGHT))
            .w_full()
            .pl(px(8.0))
            .gap(px(4.0))
            .child(
                tool_button("reader-back")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BackToLibrary)))
                    .child(icon(Icon::ArrowLeft, px(16.0)).text_color(theme::text()))
                    .child("Library"),
            )
            .when(!self.bookmarks().is_empty(), |s| {
                s.child(
                    tool_button("reader-bookmarks")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bookmarks_open = !this.bookmarks_open;
                            cx.notify();
                        }))
                        .child(icon(Icon::Bookmark, px(16.0)).text_color(theme::text()))
                        .child("Bookmarks"),
                )
            })
            .child(
                div()
                    .id("reader-title")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .px(px(8.0))
                    .window_control_area(WindowControlArea::Drag)
                    .when(!title.is_empty(), |s| {
                        let tip = title.clone();
                        s.tooltip(move |_, cx| cx.new(|_| HoverTip(tip.clone())).into())
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .child(title.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(8.0))
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text())
                    .child(
                        div()
                            .w(px(44.0))
                            .h(px(28.0))
                            .px(px(6.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(theme::border_subtle())
                            .child(self.page_input.clone()),
                    )
                    .child(format!("/ {}", self.total())),
            )
            .child(prefs_dropdown(
                "reading-mode",
                None,
                [
                    ReadingMode::Vertical,
                    ReadingMode::Horizontal,
                    ReadingMode::HorizontalRtl,
                    ReadingMode::DoublePage,
                ]
                .map(|v| (v, v.label())),
                self.mode,
                true,
                &self.stores.prefs,
                cx,
                |p, v, cx| p.update(cx, |p| p.reading_mode = v),
            ))
            .when(self.mode == ReadingMode::DoublePage, |s| {
                let fit = self.stores.prefs.read(cx).prefs.fit_width;
                let (label, tip) = if fit {
                    ("Fit page", "Show the whole spread")
                } else {
                    ("Fit width", "Fill the width of the screen")
                };
                s.child(
                    tool_button("reader-fit")
                        .tooltip(move |_, cx| cx.new(|_| HoverTip(tip.into())).into())
                        .on_click(cx.listener(move |this, _, _, cx| this.set_fit_width(!fit, cx)))
                        .child(label),
                )
            })
            .child(
                tool_button("reader-zoom-reset")
                    .tooltip(|_, cx| cx.new(|_| HoverTip("Reset zoom (Ctrl+0)".into())).into())
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_to(1.0, cx)))
                    .child("100%"),
            )
            .when(is_library, |s| {
                s.child(
                    tool_button("reader-refresh")
                        .opacity(if spinning { 0.4 } else { 1.0 })
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                        .child(icon(Icon::Refresh, px(16.0)).text_color(theme::text())),
                )
            })
            .children(window_controls(window))
    }

    fn header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.total();
        let frac = if total == 0 {
            0.0
        } else {
            self.current as f32 / total as f32
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            // The viewer underneath toggles the header on click; keep clicks here from reaching it.
            .block_mouse_except_scroll()
            .bg(rgba(0x313238f0))
            .border_b_1()
            .border_color(theme::border_subtle())
            .child(self.toolbar(window, cx))
            .child(
                div()
                    .h(px(3.0))
                    .w_full()
                    .bg(rgba(0xffffff1a))
                    .child(div().h_full().w(relative(frac)).bg(theme::accent())),
            )
            .children(self.tab_bar.clone())
            .when(self.bookmarks_open, |s| s.child(self.bookmark_menu(cx)))
    }

    fn bookmark_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Thumb geometry from the tracked scroll handle (all zero until the first layout).
        let view_h = f32::from(self.bookmarks_scroll.bounds().size.height);
        let max = f32::from(self.bookmarks_scroll.max_offset().y);
        let thumb = (view_h > 0.0 && max > 0.5).then(|| {
            let thumb_h = (view_h * view_h / (view_h + max)).max(24.0);
            let scrolled = (-f32::from(self.bookmarks_scroll.offset().y) / max).clamp(0.0, 1.0);
            div()
                .absolute()
                .right(px(2.0))
                .top(px(scrolled * (view_h - thumb_h)))
                .w(px(4.0))
                .h(px(thumb_h))
                .rounded(px(2.0))
                .bg(rgba(0xffffff40))
        });
        div()
            // Hide the menu from the viewer underneath, so wheel events over it don't scroll the reader.
            .occlude()
            .absolute()
            .top(px(TOOLBAR_HEIGHT + 4.0))
            .left(px(110.0))
            .min_w(px(220.0))
            .rounded(px(8.0))
            .bg(theme::bg_modal())
            .border_1()
            .border_color(gpui::rgba(0xffffff29))
            .child(
                div()
                    .id("reader-bookmark-menu")
                    .track_scroll(&self.bookmarks_scroll)
                    // Repaint so the thumb follows the wheel.
                    .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
                    .max_h(px(360.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .p(px(4.0))
                    .children(self.bookmarks().iter().map(|b| {
                        let page = b.page;
                        div()
                            .id(("bookmark", page as usize))
                            .flex_none()
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(6.0))
                            .text_size(px(13.0))
                            .text_color(theme::text())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .on_click(cx.listener(move |this, _, _, cx| this.go_to_page(page, cx)))
                            .child(format!("{} · p.{}", b.label, page))
                    })),
            )
            .children(thumb)
    }

    fn state_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let body = match &self.load {
            Load::Ready(_) => return None,
            Load::Loading => div()
                .child("Loading pages…")
                .text_color(theme::text_muted())
                .into_any_element(),
            Load::Error(msg) => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_color(theme::text())
                        .child("Something went wrong while loading this comic."),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::text_muted())
                        .child(msg.clone()),
                )
                .child(button(
                    "reader-retry",
                    "Retry",
                    ButtonVariant::Classic,
                    cx.listener(|this, _, _, cx| this.load(cx)),
                ))
                .into_any_element(),
        };
        Some(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(body)
                .into_any_element(),
        )
    }

    fn paged_content(&self, page: gpui::Div, cx: &mut Context<Self>) -> AnyElement {
        let (x, y) = match self.grace {
            Some(g) if g.vertical => (0.0, -g.shown.round()),
            Some(g) => (-g.shown.round(), 0.0),
            None => (0.0, 0.0),
        };
        div()
            .id("reader-page")
            // Moves the whole scroll area, which leaves its scroll range alone.
            .relative()
            .left(px(x))
            .top(px(y))
            .track_scroll(&self.page_scroll)
            // Repaint so the next wheel event sees the new offset.
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
            .size_full()
            .flex()
            .overflow_scroll()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, _| {
                    this.drag = Some((ev.position, this.page_scroll.offset()));
                }),
            )
            .on_mouse_move(cx.listener(|this, ev, _, cx| this.drag_page(ev, cx)))
            .items_start()
            // Grows with the page. Auto margins would push the top of a tall page out of reach.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .min_w_full()
                    .min_h_full()
                    .child(page),
            )
            .into_any_element()
    }

    fn next_button(&self, next: LibraryEntry, cx: &mut Context<Self>) -> impl IntoElement {
        let target = next.uid.clone();
        div()
            .id("reader-next")
            .absolute()
            .bottom(px(24.0))
            .right(px(24.0))
            .flex()
            .items_center()
            .gap(px(14.0))
            .max_w(px(360.0))
            .pl(px(16.0))
            .pr(px(10.0))
            .py(px(10.0))
            .rounded(px(999.0))
            .bg(rgba(0x1c1c1cf2))
            .border_1()
            .border_color(rgba(0x34c3d1b3))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0x262626f2)))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(Navigate(Route::Reader {
                    uid: target.clone(),
                }))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme::accent())
                            .child("Up next"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme::text())
                            .truncate()
                            .child(next.name),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(32.0))
                    .rounded(px(999.0))
                    .bg(theme::accent())
                    .child(icon(Icon::ArrowRight, px(16.0)).text_color(rgb(0x0a0a0a))),
            )
    }
}

/// One page: a fixed-size frame (so layout never jumps), with the image, a spinner or a retry.
fn page_frame(ix: usize, w: f32, h: f32, images: &gpui::Entity<PageImages>, cx: &App) -> gpui::Div {
    let page = ix as u32 + 1;
    let store = images.read(cx);
    let frame = div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .bg(theme::bg_panel());
    if let Some(picture) = store.picture(page) {
        return frame.child(img(picture).w(px(w)).h(px(h)).object_fit(ObjectFit::Fill));
    }
    match store.get(page) {
        Some(PageImg::Failed) => {
            let images = images.clone();
            frame
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_color(theme::text_muted())
                        .child(format!("Page {page} failed to load")),
                )
                .child(button(
                    ("page-retry", ix),
                    "Retry",
                    ButtonVariant::Secondary,
                    move |_, _, cx| images.update(cx, |s, cx| s.retry(page, cx)),
                ))
        }
        _ => frame
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme::text_muted())
            .child(format!("{page}")),
    }
}

fn page_item(
    ix: usize,
    page_w: f32,
    scale: f32,
    images: &gpui::Entity<PageImages>,
    cx: &App,
) -> AnyElement {
    let aspect = images.read(cx).aspect(ix as u32 + 1);
    let h = floor_to_device_px(page_w * aspect.unwrap_or(DEFAULT_ASPECT), scale);
    div()
        .w_full()
        .flex()
        .justify_center()
        .child(page_frame(ix, page_w, h, images, cx))
        .into_any_element()
}

impl Render for ReaderPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        self.viewer_w = f32::from(size.width);
        self.viewer_h = f32::from(size.height);
        let mode = self.stores.prefs.read(cx).prefs.reading_mode;
        if mode != self.mode {
            self.mode = mode;
            self.scroll = Scroll::Idle;
            self.turn = None;
            self.drag = None;
            self.land(true);
            if let Some(list) = self.list() {
                list.scroll_to(ListOffset {
                    item_ix: self.current as usize - 1,
                    offset_in_item: px(0.0),
                });
            }
        }
        let horizontal = mode != ReadingMode::Vertical;
        // Re-clamp on resize without touching the saved preference.
        let zoom = self.zoom.clamp(ZOOM_MIN, self.zoom_limit());
        let scale = window.scale_factor();
        let page_w = floor_to_device_px(page_width(zoom, self.viewer_w), scale);

        let mut viewer = None;
        let ready = match &self.load {
            Load::Ready(l) => Some((l.list.clone(), l.total)),
            _ => None,
        };
        if let Some((list_state, total_pages)) = ready {
            if (page_w - self.last_page_w).abs() > 0.5 {
                self.last_page_w = page_w;
                list_state.remeasure();
            }
            self.step_scroll(&list_state, window);
            self.step_grace(window, cx);

            let top = list_state.logical_scroll_top();
            let total = total_pages as usize;
            let spread = self.spread(cx);
            let current_ix = if let Some((_, last)) = spread {
                // The last page, so that the final spread counts as finishing the comic.
                last as usize - 1
            } else if horizontal {
                top.item_ix.min(total - 1)
            } else {
                let store = self.images.read(cx);
                most_visible(
                    top.item_ix,
                    f32::from(top.offset_in_item),
                    self.viewer_h,
                    total,
                    |ix| page_w * store.aspect(ix as u32 + 1).unwrap_or(DEFAULT_ASPECT),
                )
            };
            let page = current_ix as u32 + 1;
            if page != self.current {
                self.current = page;
                // Side effects (progress write) must not run inside render.
                cx.spawn(async move |this, cx| {
                    this.update(cx, |t, cx| t.on_page_changed(cx)).ok();
                })
                .detach();
            }

            // Prefetch what is about to scroll into view; the list only builds visible items.
            let first = top.item_ix as u32 + 1;
            let visible = if horizontal {
                1
            } else {
                (self.viewer_h / (page_w * DEFAULT_ASPECT)).ceil() as u32 + 1
            };
            let (lo, hi) = match spread {
                // Both neighbouring spreads, which a turn uncovers.
                Some((first, last)) => (first.saturating_sub(2), last + 2),
                None => (first.saturating_sub(1), first + visible + 2),
            };
            let (lo, hi) = (lo.max(1), hi.min(total_pages));
            self.images.update(cx, |s, cx| {
                s.want(lo..=hi, first, cx);
                if spread.is_some() {
                    // Wide pages further back decide which pages face each other here.
                    s.measure_back(first, is_wide, cx);
                }
            });

            // What is on screen first, then what comes before it.
            let sizes: Vec<_> = (first..=hi)
                .chain(lo..first)
                .filter_map(|p| Some((p, self.page_size(p, zoom, scale, cx)?)))
                .collect();
            self.images.update(cx, |s, cx| {
                for (page, (w, h)) in sizes {
                    let device = |length: f32| (length * scale).round() as u32;
                    s.fit(page, (device(w), device(h)), cx);
                }
            });

            let images = self.images.clone();
            let me = cx.entity();
            let content = if let Some(spread) = spread {
                // Decode animated neighbours now, so a turning leaf is never blank. `fit` has done
                // the same for the others.
                for page in lo..=hi {
                    if let Some(ImageSource::Image(image)) = images.read(cx).picture(page) {
                        image.use_render_image(window, cx);
                    }
                }
                let turn = self
                    .turn
                    .and_then(|t| Some((t, t.progress(std::time::Instant::now())?)));
                if turn.is_some() {
                    window.request_animation_frame();
                } else {
                    self.turn = None;
                }
                let book = |spread| self.book(spread, zoom, scale, cx);
                let turn = turn.map(|(t, progress)| (book(t.from), t.forward, progress));
                let view = book_view(&book(spread), turn, &images, cx);
                self.paged_content(view, cx)
            } else if horizontal {
                let (w, h) = self.page_size(page, zoom, scale, cx).unwrap_or_default();
                self.paged_content(page_frame(current_ix, w, h, &images, cx), cx)
            } else {
                list(list_state, move |ix, _, cx| {
                    page_item(ix, page_w, scale, &images, cx)
                })
                .size_full()
                .into_any_element()
            };
            viewer = Some(
                div()
                    .id("reader-viewer")
                    .size_full()
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, window, cx| {
                        if let gpui::ClickEvent::Mouse(m) = ev
                            && this.mode != ReadingMode::Vertical
                            && (m.up.position - m.down.position).magnitude() > DRAG_THRESHOLD
                        {
                            return;
                        }
                        if ev.click_count() >= 2 {
                            window.toggle_fullscreen();
                        }
                        this.header_visible = !this.header_visible;
                        cx.notify();
                    }))
                    // Ctrl/Cmd+wheel zooms instead of scrolling: handled in the capture phase so
                    // the list never sees the event.
                    .child(
                        canvas(
                            |bounds, window, _| {
                                window.insert_hitbox(bounds, HitboxBehavior::Normal)
                            },
                            move |_, hitbox, window, _| {
                                window.on_mouse_event(
                                    move |ev: &ScrollWheelEvent, phase, window, cx| {
                                        if phase != DispatchPhase::Capture {
                                            return;
                                        }
                                        // Let the bookmarks menu scroll itself.
                                        if me.read(cx).bookmarks_open {
                                            return;
                                        }
                                        if ev.modifiers.secondary() {
                                            let dy = f32::from(ev.delta.pixel_delta(px(20.0)).y);
                                            if dy != 0.0 {
                                                let step =
                                                    if dy > 0.0 { ZOOM_STEP } else { -ZOOM_STEP };
                                                me.update(cx, |t, cx| t.zoom_by(step, cx));
                                            }
                                            cx.stop_propagation();
                                        } else if horizontal {
                                            // Wheeling over the header must not turn pages.
                                            if hitbox.is_hovered(window)
                                                && me.update(cx, |t, cx| t.wheel_page(ev, cx))
                                            {
                                                cx.stop_propagation();
                                            }
                                        } else if let ScrollDelta::Lines(lines) = ev.delta {
                                            // Notched wheels jump; ease them. Touchpads (pixel deltas)
                                            // are already smooth and go straight to the list.
                                            me.update(cx, |t, cx| {
                                                t.scroll_smooth(-lines.y * WHEEL_LINE_PX, cx)
                                            });
                                            cx.stop_propagation();
                                        }
                                    },
                                );
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(content),
            );
        }

        self.sync_page_input(false, window, cx);
        let next = (self.total() > 0 && self.current == self.total())
            .then(|| self.next_entry(cx))
            .flatten();

        div()
            .id("reader")
            .key_context("Reader")
            .track_focus(&self.focus)
            .on_key_down(
                cx.listener(|this, ev: &KeyDownEvent, window, cx| this.on_key(ev, window, cx)),
            )
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(theme::bg_canvas())
            .children(viewer)
            .children(self.state_panel(cx))
            .when(
                self.header_visible || !matches!(self.load, Load::Ready(_)),
                |s| s.child(self.header(window, cx)),
            )
            .children(next.map(|n| self.next_button(n, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_limits_follow_viewer_width() {
        assert_eq!(max_zoom(600.0), 1.0);
        assert_eq!(max_zoom(1240.0), 1.37);
        assert_eq!(max_zoom(5000.0), 3.0);
        assert_eq!(clamp_zoom(9.0, 1.37), 1.37);
        assert_eq!(clamp_zoom(0.1, 1.37), 0.5);
        assert_eq!(clamp_zoom(0.7000001, 1.37), 0.7);
    }

    #[test]
    fn page_width_never_exceeds_viewer() {
        assert_eq!(page_width(1.0, 1240.0), 900.0);
        assert_eq!(page_width(1.0, 700.0), 700.0);
        assert_eq!(page_width(0.5, 1240.0), 450.0);
    }

    #[test]
    fn horizontal_page_fits_height_unless_it_nearly_matches_the_width() {
        let size = |aspect, zoom, w, stretch| horizontal_page_size(aspect, zoom, w, 900.0, stretch);
        assert_eq!(size(1.5, 1.0, 1200.0, true), (600.0, 900.0));
        assert_eq!(size(1.0, 1.0, 800.0, false), (800.0, 800.0));
        assert_eq!(size(1.0, 1.0, 940.0, false), (900.0, 900.0));
        assert_eq!(size(1.0, 1.0, 940.0, true), (940.0, 900.0));
        assert_eq!(size(0.5, 2.0, 800.0, false), (3600.0, 1800.0));
    }

    #[test]
    fn preload_window_is_clamped() {
        assert_eq!(preload_range(0, 1), None);
        assert_eq!(preload_range(10, 1), Some(1..=3));
        assert_eq!(preload_range(10, 5), Some(3..=7));
        assert_eq!(preload_range(10, 10), Some(8..=10));
        assert_eq!(preload_range(2, 99), Some(1..=2));
        assert_eq!(preload_range(1, 0), Some(1..=1));
    }

    #[test]
    fn page_input_is_clamped() {
        assert_eq!(parse_page_input("5", 10), Some(5));
        assert_eq!(parse_page_input(" 7 ", 10), Some(7));
        assert_eq!(parse_page_input("0", 10), Some(1));
        assert_eq!(parse_page_input("99", 10), Some(10));
        assert_eq!(parse_page_input("", 10), None);
        assert_eq!(parse_page_input("abc", 10), None);
    }

    #[test]
    fn progress_uses_one_to_n_model() {
        assert_eq!(progress(1, 4), (25.0, false));
        assert_eq!(progress(3, 7), (42.86, false));
        assert_eq!(progress(4, 4), (100.0, true));
        assert_eq!(progress(1, 1), (100.0, true));
    }

    #[test]
    fn most_visible_picks_largest_overlap() {
        let h = |_| 1000.0;
        // Viewport 800: page 0 has 300 visible, page 1 has 500.
        assert_eq!(most_visible(0, 700.0, 800.0, 5, h), 1);
        assert_eq!(most_visible(0, 0.0, 800.0, 5, h), 0);
        // Ties keep the earlier page.
        assert_eq!(most_visible(0, 600.0, 800.0, 5, h), 0);
    }

    #[test]
    fn most_visible_reaches_last_page_at_the_end() {
        let h = |_| 1000.0;
        // Scrolled to the very bottom of 3 pages with an 800px viewport: page 2's bottom 800px is
        // visible while the previous page has 0.
        assert_eq!(most_visible(1, 1000.0 - 0.0, 800.0, 3, h), 2);
        // Last page bottom on screen but previous page still covers more: last wins.
        assert_eq!(
            most_visible(1, 600.0, 800.0, 3, |i| if i == 2 { 300.0 } else { 1000.0 }),
            2
        );
    }
}
