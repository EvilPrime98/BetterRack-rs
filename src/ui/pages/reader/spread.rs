//! The "double page" reading mode: the comic as an open printed issue. The cover sits alone on the
//! right of the spine, the following pages face each other in pairs, and turning swings a leaf
//! across the spine. The sheets already read and still to come show as page edges on each side.
//!
//! A scan that is wider than tall is a whole double-page spread, so it takes both sides.

use std::time::{Duration, Instant};

use gpui::{
    App, BoxShadow, ColorExt, Div, Entity, Hsla, IntoElement, ParentElement, Styled, black, div,
    linear_color_stop, linear_gradient, px, rgb, rgba, white,
};

use super::{floor_to_device_px, page_frame};
use crate::state::reader_images::PageImages;

const TURN_DURATION: Duration = Duration::from_millis(420);
/// Room kept around the book for its page edges and shadow.
pub const MARGIN_X: f32 = 20.0;
pub const MARGIN_Y: f32 = 14.0;
const MAX_STACK: f32 = 14.0;
/// Shadows of the fold as `(part of the leaf's width, opacity at the spine)`. Overlaid, they
/// approximate the curve of a page that bends down into the binding.
const OPEN_FOLD: [(f32, f32); 3] = [(0.28, 0.14), (0.11, 0.24), (0.03, 0.38)];
const CLOSED_FOLD: [(f32, f32); 2] = [(0.05, 0.16), (0.012, 0.4)];
const SHEEN: (f32, f32, f32) = (0.1, 0.26, 0.5);
const SHEEN_ALPHA: f32 = 0.04;

/// First and last page (1-based) of what is visible at once; equal when a page is on its own.
pub type Spread = (u32, u32);

/// The spread `page` belongs to. The cover and `wide` pages stand alone, and pairing starts over
/// after a wide page because it fills both sides.
pub fn spread_at(page: u32, total: u32, wide: impl Fn(u32) -> bool) -> Spread {
    if page <= 1 || wide(page) {
        return (page, page);
    }
    let run_start = (2..page).rev().find(|p| wide(*p)).map_or(2, |p| p + 1);
    let first = page - (page - run_start) % 2;
    if first < total && !wide(first + 1) {
        (first, first + 1)
    } else {
        (first, first)
    }
}

pub fn is_wide(aspect: f32) -> bool {
    aspect < 1.0
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Leaf {
    page: u32,
    w: f32,
    /// The leaf shows only its side's half of the page image.
    half: bool,
    stack: f32,
}

/// Thickness of the edges of `pages` pages. It grows slower than the page count, so a short issue
/// still shows some and a long collection stays within [`MAX_STACK`].
fn stack_thickness(pages: u32) -> f32 {
    ((pages as f32).sqrt() * 1.5).round().min(MAX_STACK)
}

/// The leaves on each side of the spine, all `h` tall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Book {
    left: Option<Leaf>,
    right: Option<Leaf>,
    h: f32,
}

impl Book {
    /// Fit `spread` into the viewer, or only to its width with `fit_width`. A page
    /// on its own is sized as if it had a facing page, so the
    /// book keeps its size when it opens and closes.
    pub fn new(
        (first, last): Spread,
        total: u32,
        aspect: impl Fn(u32) -> f32,
        fit_width: bool,
        zoom: f32,
        viewer_w: f32,
        viewer_h: f32,
    ) -> Self {
        let a = aspect(first);
        let wide = first == last && is_wide(a);
        // Widths of the two sides per unit of height.
        let (l, r) = if wide {
            (0.5 / a, 0.5 / a)
        } else {
            (1.0 / a, 1.0 / aspect(last))
        };
        let full_width_h = viewer_w / (l + r);
        let h = zoom
            * if fit_width {
                full_width_h
            } else {
                full_width_h.min(viewer_h)
            };
        let leaf = |page, w: f32, beneath| Leaf {
            page,
            w: (w * h).floor(),
            half: wide,
            stack: stack_thickness(beneath),
        };
        let alone = first == last && !wide;
        Self {
            left: (!alone || first > 1).then(|| leaf(first, l, first - 1)),
            right: (!alone || first == 1).then(|| leaf(last, r, total.saturating_sub(last))),
            h,
        }
    }

    /// The book in whole device pixels, so its pages are drawn without being resampled.
    pub fn snapped(self, scale: f32) -> Self {
        let leaf = |l: Leaf| Leaf {
            w: floor_to_device_px(l.w, scale),
            ..l
        };
        Self {
            left: self.left.map(leaf),
            right: self.right.map(leaf),
            h: floor_to_device_px(self.h, scale),
        }
    }

    pub fn image_size(&self, page: u32) -> Option<(f32, f32)> {
        let leaf = [self.left, self.right]
            .into_iter()
            .flatten()
            .find(|l| l.page == page)?;
        Some((if leaf.half { leaf.w * 2.0 } else { leaf.w }, self.h))
    }

    fn widths(&self) -> (f32, f32) {
        let w = |leaf: Option<Leaf>| leaf.map_or(0.0, |l| l.w);
        (w(self.left), w(self.right))
    }

    /// How far right of the centre the spine lies when the book is centred.
    fn spine_shift(&self) -> f32 {
        let (l, r) = self.widths();
        (l - r) / 2.0
    }

    fn leaf(&self, side: Side) -> Option<Leaf> {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }

    fn is_open(&self) -> bool {
        self.left.is_some() && self.right.is_some()
    }
}

/// A page turn in progress, away from the spread `from`.
#[derive(Debug, Clone, Copy)]
pub struct Turn {
    pub from: Spread,
    pub forward: bool,
    pub started: Instant,
}

impl Turn {
    /// Eased progress in `0..1`; `None` once the turn is over.
    pub fn progress(&self, now: Instant) -> Option<f32> {
        let t = (now - self.started).as_secs_f32() / TURN_DURATION.as_secs_f32();
        (t < 1.0).then_some(t * t * (3.0 - 2.0 * t))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
}

impl Side {
    /// Place `el`, `w` wide, `from_spine` away from the spine inside a box that has the spine on
    /// its inner edge.
    fn place(self, el: Div, from_spine: f32, w: f32) -> Div {
        let el = el.absolute().top_0().h_full().w(px(w));
        match self {
            Side::Left => el.right(px(from_spine)),
            Side::Right => el.left(px(from_spine)),
        }
    }

    fn band(self, from_spine: f32, w: f32, color: Hsla, inner: f32, outer: f32) -> Div {
        let angle = match self {
            Side::Left => 270.0,
            Side::Right => 90.0,
        };
        self.place(div(), from_spine, w).bg(linear_gradient(
            angle,
            linear_color_stop(color.opacity(inner), 0.0),
            linear_color_stop(color.opacity(outer), 1.0),
        ))
    }
}

struct Stage<'a> {
    spine: f32,
    h: f32,
    images: &'a Entity<PageImages>,
    cx: &'a App,
}

impl Stage<'_> {
    fn side_box(&self, book: &Book, side: Side, w: f32) -> Div {
        let left = match side {
            Side::Left => self.spine - w,
            Side::Right => self.spine,
        };
        div()
            .absolute()
            .left(px(left))
            .top(px((self.h - book.h) / 2.0))
            .w(px(w))
            .h(px(book.h))
    }

    fn backing(&self, book: &Book, side: Side) -> Option<Div> {
        let leaf = book.leaf(side)?;
        let shadow = BoxShadow::new(px(0.0), px(6.0), black().opacity(0.7)).blur_radius(px(18.0));
        let edges = (0..leaf.stack as u32)
            .step_by(2)
            .map(|x| side.place(div(), leaf.w + x as f32, 1.0).bg(rgb(0x6f6a60)));
        Some(
            self.side_box(book, side, leaf.w + leaf.stack)
                .bg(rgb(0xd9d3c6))
                .shadow(vec![shadow])
                .children(edges)
                .child(side.band(leaf.w, leaf.stack, black(), 0.0, 0.45)),
        )
    }

    fn cast_shadow(&self, book: &Book, side: Side, reach: f32, lift: f32) -> Option<Div> {
        let leaf = book.leaf(side)?;
        let w = (leaf.w * 0.3 * lift).min(leaf.w - reach);
        (w > 0.0).then(|| {
            self.side_box(book, side, leaf.w)
                .child(side.band(reach, w, black(), 0.4 * lift, 0.0))
        })
    }

    /// The leaf of `book` on `side`, attached to the spine. `scale` squeezes it towards the spine
    /// and `shade` darkens it, which is how a leaf standing up from the book is drawn.
    fn leaf(&self, book: &Book, side: Side, scale: f32, shade: f32) -> Option<Div> {
        let leaf = book.leaf(side)?;
        let w = leaf.w * scale;
        let image_w = if leaf.half { w * 2.0 } else { w };
        let image_x = if leaf.half && side == Side::Right {
            -w
        } else {
            0.0
        };
        let page = page_frame(
            leaf.page as usize - 1,
            image_w,
            book.h,
            self.images,
            self.cx,
        );
        let fold: &[_] = if book.is_open() {
            &OPEN_FOLD
        } else {
            &CLOSED_FOLD
        };
        let mut el = self
            .side_box(book, side, w)
            .overflow_hidden()
            .child(page.absolute().top_0().left(px(image_x)))
            .children(
                fold.iter()
                    .map(|&(part, alpha)| side.band(0.0, w * part, black(), alpha, 0.0)),
            );
        if book.is_open() {
            let (start, peak, end) = SHEEN;
            el = el
                .child(side.band(w * start, w * (peak - start), white(), 0.0, SHEEN_ALPHA))
                .child(side.band(w * peak, w * (end - peak), white(), SHEEN_ALPHA, 0.0));
        }
        if shade > 0.0 {
            let alpha = (shade * 255.0) as u32;
            el = el.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(rgba(alpha)),
            );
        }
        Some(el)
    }
}

/// Draw `book`, or the turn from another book to it: `(from, forward, progress)`.
pub fn book_view(
    book: &Book,
    turn: Option<(Book, bool, f32)>,
    images: &Entity<PageImages>,
    cx: &App,
) -> Div {
    let from = turn.as_ref().map_or(book, |(from, ..)| from);
    let half_w = [book, from]
        .iter()
        .flat_map(|b| <[f32; 2]>::from(b.widths()))
        .fold(0.0, f32::max);
    // A closed book is only as wide as its single leaf and the margins, so it never scrolls into empty space.
    let w = if turn.is_some() {
        half_w * 2.0
    } else {
        let (l, r) = book.widths();
        l + r
    } + MARGIN_X * 2.0;
    let h = book.h.max(from.h) + MARGIN_Y * 2.0;
    let t = turn.as_ref().map_or(1.0, |(_, _, t)| *t);
    let shift = from.spine_shift() + (book.spine_shift() - from.spine_shift()) * t;
    let stage = Stage {
        spine: (w / 2.0 + shift).round(),
        h,
        images,
        cx,
    };

    let leaves = match turn {
        None => vec![
            stage.backing(book, Side::Left),
            stage.backing(book, Side::Right),
            stage.leaf(book, Side::Left, 1.0, 0.0),
            stage.leaf(book, Side::Right, 1.0, 0.0),
        ],
        Some((from, forward, t)) => {
            // Forward lifts the right leaf and lays its back down on the left.
            let (lifted, landing) = if forward {
                (Side::Right, Side::Left)
            } else {
                (Side::Left, Side::Right)
            };
            let angle = std::f32::consts::PI * t;
            let (scale, lift) = (angle.cos().abs(), angle.sin());
            let (turning, side, under) = if t < 0.5 {
                (&from, lifted, book)
            } else {
                (book, landing, &from)
            };
            let reach = turning.leaf(side).map_or(0.0, |l| l.w * scale);
            vec![
                stage.backing(book, lifted),
                stage.backing(&from, landing),
                stage.leaf(book, lifted, 1.0, 0.0),
                stage.leaf(&from, landing, 1.0, 0.0),
                stage.cast_shadow(under, side, reach, lift),
                stage.leaf(turning, side, scale, lift * 0.4),
            ]
        }
    };
    div().relative().flex_none().w(px(w)).h(px(h)).children(
        leaves
            .into_iter()
            .flatten()
            .map(IntoElement::into_any_element),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spreads(total: u32, wide: &[u32]) -> Vec<Spread> {
        let mut out = vec![];
        let mut page = 1;
        while page <= total {
            let s = spread_at(page, total, |p| wide.contains(&p));
            // Every page of a spread leads to that same spread.
            assert_eq!(s, spread_at(s.1, total, |p| wide.contains(&p)));
            assert_eq!(s.0, page);
            out.push(s);
            page = s.1 + 1;
        }
        out
    }

    #[test]
    fn cover_stands_alone_and_the_rest_pairs_up() {
        assert_eq!(spreads(1, &[]), [(1, 1)]);
        assert_eq!(spreads(5, &[]), [(1, 1), (2, 3), (4, 5)]);
        assert_eq!(spreads(4, &[]), [(1, 1), (2, 3), (4, 4)]);
    }

    #[test]
    fn wide_pages_stand_alone_and_restart_the_pairing() {
        assert_eq!(spreads(6, &[4]), [(1, 1), (2, 3), (4, 4), (5, 6)]);
        assert_eq!(
            spreads(7, &[3, 4]),
            [(1, 1), (2, 2), (3, 3), (4, 4), (5, 6), (7, 7)]
        );
        assert_eq!(spreads(3, &[1]), [(1, 1), (2, 3)]);
    }

    #[test]
    fn page_edges_move_from_right_to_left_while_reading() {
        let stacks = |s| {
            let b = Book::new(s, 40, |_| 1.5, false, 1.0, 1600.0, 900.0);
            (b.left.map(|l| l.stack), b.right.map(|l| l.stack))
        };
        assert_eq!(stacks((1, 1)), (None, Some(9.0)));
        assert_eq!(stacks((2, 3)), (Some(2.0), Some(9.0)));
        assert_eq!(stacks((38, 39)), (Some(9.0), Some(2.0)));
        assert_eq!(stacks((40, 40)), (Some(9.0), None));
        assert_eq!(stack_thickness(0), 0.0);
        assert_eq!(stack_thickness(2000), MAX_STACK);
    }

    #[test]
    fn book_fits_the_viewer_and_keeps_its_size_when_closed() {
        let book = |s, aspect: f32, w| Book::new(s, 40, |_| aspect, false, 1.0, w, 900.0);
        let open = book((2, 3), 1.5, 1600.0);
        assert_eq!((open.widths(), open.h), ((600.0, 600.0), 900.0));
        let narrow = book((2, 3), 1.5, 800.0);
        assert_eq!((narrow.widths(), narrow.h), ((400.0, 400.0), 600.0));
        assert_eq!(book((1, 1), 1.5, 800.0).widths(), (0.0, 400.0));
        assert_eq!(book((4, 4), 1.5, 800.0).widths(), (400.0, 0.0));
        assert_eq!(book((4, 4), 0.75, 1600.0).widths(), (600.0, 600.0));
        let fitted = Book::new((2, 3), 40, |_| 1.5, true, 1.0, 1600.0, 900.0);
        assert_eq!((fitted.widths(), fitted.h), ((800.0, 800.0), 1200.0));
        assert_eq!(open.image_size(3), Some((600.0, 900.0)));
        assert_eq!(open.image_size(4), None);
        // Both leaves of a wide page show the same image.
        let wide = book((4, 4), 0.75, 1600.0);
        assert_eq!(wide.image_size(4), Some((1200.0, 900.0)));
    }
}
