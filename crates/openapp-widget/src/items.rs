//! **One row model: a collection's rows as KEYED ITEMS.**
//!
//! A collection that paints its rows itself (they are no arena nodes)
//! declares an [`ItemHost`] at mount: its rows as keys in display order
//! ([`RowKeys`]) and where row `i` lies ([`ItemGeometry`]). The RUNTIME is
//! then the one producer of the rows' pointer state: from the pointer facts
//! it already resolves (the node under the pointer, a held press, a scroll
//! under a still pointer) it finds the item under the pointer and writes the
//! host's ONE [`ItemPointer`], keyed — so an insert above the hovered item
//! keeps that item hovered — and damages exactly the rows whose state
//! changed. The host paints each row's surface from the item's
//! [`ItemState`] through [`paint_item`].
//!
//! What lies outside the rows lights none: a point outside the host's item
//! region (its declared scroll body — below a sticky header — or its bounds)
//! and a point over a shown interactive scrollbar strip.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openapp_geo::space::Committed;
type Point = openapp_geo::space::Point<Committed>;
type Rect = openapp_geo::space::Rect<Committed>;
use openapp_signals::{ReadSignal, Signal, SignalSetFallback};
use openapp_style::PseudoStates;

use crate::{PaintCtx, Widget};

/// A view's live rows as keys, in display order — the ONE key vocabulary of
/// a collection: its selection, its keyboard cursor and its item pointer
/// state name rows by these keys.
///
/// User-implementable: required `len`, `key_at`, `position`; every other item has a default.
pub trait RowKeys<K> {
    /// The number of rows.
    fn len(&self) -> usize;
    /// Whether the view has no rows.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The key at `position`, if the view has that many rows (and the row's
    /// item is materialized).
    fn key_at(&self, position: usize) -> Option<K>;
    /// The position of `key` in the view, if the view shows it.
    fn position(&self, key: &K) -> Option<usize>;
    /// These rows as a shared order snapshot, when the view keeps its index
    /// behind one — a selection range is then stored over it with no copy.
    /// `None`: the caller copies the rows it needs.
    fn shared_order(&self) -> Option<openapp_model::OrderSnapshot<K>>
    where
        K: 'static,
    {
        None
    }
}

/// The item under the pointer, as the runtime last resolved it. Hover and active
/// keys are distinct: dragging outside an item clears its active presentation,
/// while dragging back during the same press restores that presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ItemPointer<K> {
    /// The item under the pointer.
    pub hovered: Option<K>,
    /// The item a held press started on, while the pointer is over it (a press
    /// dragged off its item is not active; dragged back while still held, it
    /// is active again).
    pub active: Option<K>,
}

impl<K> ItemPointer<K> {
    /// The hovered item and the active item.
    pub fn new(hovered: Option<K>, active: Option<K>) -> Self {
        Self { hovered, active }
    }
}

impl<K> Default for ItemPointer<K> {
    fn default() -> Self {
        Self {
            hovered: None,
            active: None,
        }
    }
}

impl<K: PartialEq> ItemPointer<K> {
    /// The host's live states with the pointer bits taken from the ITEMS: a
    /// host resolves its [`crate::ItemSurfaces`] from these, so its pointer
    /// surface is the hovered item's, and active only while the press is over
    /// its item.
    pub fn states(&self, host: PseudoStates) -> PseudoStates {
        host.with_hover(self.hovered.is_some())
            .with_active(self.active.is_some())
            .with_pressed(false)
    }

    /// Whether `key` is the hovered item / the active item.
    pub fn of(&self, key: &K) -> (bool, bool) {
        (
            self.hovered.as_ref() == Some(key),
            self.active.as_ref() == Some(key),
        )
    }
}

/// One item's state — derived once from the host's pointer state, its
/// selection and its enablement; [`paint_item`] paints from it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ItemState {
    /// The pointer is over the item.
    pub hovered: bool,
    /// A held press started on the item and is over it.
    pub active: bool,
    /// The item is selected.
    pub selected: bool,
    /// The item takes no input (painted at the disabled token by its host).
    pub disabled: bool,
}

impl ItemState {
    /// Set whether the pointer is over the item.
    #[must_use]
    pub const fn with_hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }
    /// Set whether a held press started on the item and is over it.
    #[must_use]
    pub const fn with_active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// Set whether the item is selected.
    #[must_use]
    pub const fn with_selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Set whether the item takes no input.
    #[must_use]
    pub const fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Where a host's rows lie in its node's committed frame.
/// The item host supplies this recipe for the runtime’s shared row hit testing
/// and pointer presentation, keeping those queries in the same committed space.
/// It is also the ONE inverse a host reads itself ([`Self::position_clamped`]):
/// a collection never re-derives "which row is at y".
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ItemGeometry {
    /// Rows of one pitch: row `i` spans `top + i·pitch .. + pitch` vertically
    /// and the item region's width. Its inverse is arithmetic — O(1).
    #[non_exhaustive]
    Uniform {
        /// The y of row 0's top edge (the node's scroll offset folded in when
        /// the node places its rows itself).
        top: f32,
        /// The row pitch; a non-positive pitch has no rows.
        pitch: f32,
    },
    /// Rows of their own heights (a menu's separator is
    /// shorter than its label rows): row `i` spans `top + ends[i-1] .. top +
    /// ends[i]` (`ends[-1]` = 0) — `ends` are the cumulative row bottoms, so
    /// the inverse is a binary search, O(log n).
    #[non_exhaustive]
    Extents {
        /// The y of row 0's top edge.
        top: f32,
        /// Row `i`'s bottom, measured from `top`; non-decreasing.
        ends: Rc<[f32]>,
    },
    /// Cells on two axes (a sheet's cells): positions are
    /// linear, row-major over [`GridKeys`] — cell `(row, col)` is position
    /// `row · cols + col` — and the inverse is the grid's ONE cell inverse.
    Grid(GridGeometry),
    /// Arbitrary item bands, in display order and committed space. Exact hits
    /// are half-open; gaps and empty bands have no item. Overlap picks the
    /// first band in display order. Horizontal, vertical and wrapped strips
    /// share this recipe without reconstructing their own hit inverse.
    #[non_exhaustive]
    Rects {
        /// Each display-order item's actual committed rectangle.
        rects: Rc<[Rect]>,
    },
}

impl ItemGeometry {
    /// [`ItemGeometry::Uniform`] rows of one `pitch`, row 0's top at `top`.
    pub const fn uniform(top: f32, pitch: f32) -> Self {
        Self::Uniform { top, pitch }
    }

    /// [`ItemGeometry::Extents`] rows of their own heights: row 0's top at
    /// `top`, row `i`'s bottom at `top + ends[i]`.
    pub fn extents(top: f32, ends: Rc<[f32]>) -> Self {
        Self::Extents { top, ends }
    }

    /// [`ItemGeometry::Rects`]: each display-order item's committed rectangle.
    pub fn rects(rects: Rc<[Rect]>) -> Self {
        Self::Rects { rects }
    }

    /// The position of the item under `point`, if any (before the key
    /// lookup: the caller bounds it by the key count). The one-axis rows
    /// read only `point.y`.
    pub fn position_at(&self, point: Point) -> Option<usize> {
        let y = point.y;
        match self {
            Self::Rects { rects } => rects
                .iter()
                .position(|rect| live_item_rect(rect) && rect.contains(point)),
            Self::Grid(grid) => grid
                .cell_at(point)
                .and_then(|(row, col)| grid.position_of(row, col)),
            Self::Uniform { top, pitch } => {
                openapp_layout::rows::FixedRows::new(*pitch).index_at(y - top)
            }
            Self::Extents { top, ends } => {
                if !y.is_finite() || y < *top {
                    return None;
                }
                let local = y - top;
                Some(ends.partition_point(|end| *end <= local))
            }
        }
    }

    /// The row under `y` among `count` rows, CLAMPED to the rows: a `y` above
    /// the first row (or NaN) picks the first, a `y` below the last picks the
    /// last. No row for an empty model or a non-positive pitch. The picking
    /// policy of a drag that drops between rows (ReorderableColumn). Rects
    /// choose the nearest live rectangle in two dimensions, ties in display
    /// order; a NaN component picks the first live item and infinities clamp
    /// to the bands' envelope. Beside the pointer's exact [`Self::position_at`].
    pub fn position_clamped(&self, point: Point, count: usize) -> Option<usize> {
        if count == 0 {
            return None;
        }
        let (y, last) = (point.y, count - 1);
        match self {
            Self::Rects { rects } => {
                let live: Vec<_> = rects
                    .iter()
                    .take(count)
                    .enumerate()
                    .filter(|(_, rect)| live_item_rect(rect))
                    .collect();
                let &(first, _) = live.first()?;
                if point.x.is_nan() || point.y.is_nan() {
                    return Some(first);
                }
                // Infinite components clamp to the live bands' envelope;
                // finite points choose the nearest rectangle in two dimensions.
                let coordinate = |value: f32, horizontal: bool| {
                    if value.is_finite() {
                        return f64::from(value);
                    }
                    live.iter()
                        .map(|(_, rect)| {
                            if horizontal {
                                if value.is_sign_positive() {
                                    rect.origin.x + rect.size.width
                                } else {
                                    rect.origin.x
                                }
                            } else if value.is_sign_positive() {
                                rect.origin.y + rect.size.height
                            } else {
                                rect.origin.y
                            }
                        })
                        .map(f64::from)
                        .reduce(|a, b| {
                            if value.is_sign_positive() {
                                a.max(b)
                            } else {
                                a.min(b)
                            }
                        })
                        .unwrap()
                };
                let (x, y) = (coordinate(point.x, true), coordinate(point.y, false));
                live.into_iter()
                    .map(|(index, rect)| {
                        let dx = x - x.clamp(
                            f64::from(rect.origin.x),
                            f64::from(rect.origin.x + rect.size.width),
                        );
                        let dy = y - y.clamp(
                            f64::from(rect.origin.y),
                            f64::from(rect.origin.y + rect.size.height),
                        );
                        (index, dx * dx + dy * dy)
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(index, _)| index)
            }
            Self::Grid(grid) => {
                let (row, col) = grid.cell_clamped(point)?;
                grid.position_of(row, col).map(|p| p.min(last))
            }
            Self::Uniform { top, pitch } => {
                openapp_layout::rows::FixedRows::new(*pitch).index_clamped(count, y - top)
            }
            Self::Extents { top, .. } => Some(match self.position_at(point) {
                Some(position) => position.min(last),
                // Off the rows: below them (or +inf) picks the last, above
                // them, -inf and NaN (every comparison false) the first.
                None if y > *top => last,
                None => 0,
            }),
        }
    }

    /// Row `position`'s rect across `region`'s width (a grid cell's own
    /// rect, a merged span's union).
    pub fn rect_of(&self, position: usize, region: Rect) -> Rect {
        match self {
            Self::Rects { rects } => rects
                .get(position)
                .copied()
                .unwrap_or_else(|| Rect::new(region.origin.x, region.origin.y, 0.0, 0.0)),
            Self::Grid(grid) => match grid.cell_of(position) {
                Some((row, col)) => grid.cell_rect(row, col),
                None => Rect::new(region.origin.x, region.origin.y, 0.0, 0.0),
            },
            Self::Uniform { top, pitch } => {
                let rows = openapp_layout::rows::FixedRows::new(*pitch);
                Rect::new(
                    region.origin.x,
                    top + rows.extent(position),
                    region.size.width,
                    rows.pitch(),
                )
            }
            Self::Extents { top, ends } => {
                // Past the last row: a zero-height rect at the rows' bottom.
                let start = match position {
                    0 => 0.0,
                    p => ends.get(p - 1).or(ends.last()).copied().unwrap_or(0.0),
                };
                let end = ends.get(position).copied().unwrap_or(start);
                Rect::new(
                    region.origin.x,
                    top + start,
                    region.size.width,
                    (end - start).max(0.0),
                )
            }
        }
    }
}

fn live_item_rect(rect: &Rect) -> bool {
    rect.size.width > 0.0
        && rect.size.height > 0.0
        && rect.origin.x.is_finite()
        && rect.origin.y.is_finite()
        && (rect.origin.x + rect.size.width).is_finite()
        && (rect.origin.y + rect.size.height).is_finite()
}

/// One axis of a two-axis item geometry ([`GridGeometry`]): its tracks'
/// prefix extents (a sheet's row or column axis).
///
/// User-implementable: required `count`, `offset_of`, `extent_of`, `index_at`; every other item has a default.
pub trait GridAxis {
    /// The number of tracks.
    fn count(&self) -> usize;
    /// Track `index`'s leading edge, from the axis start.
    fn offset_of(&self, index: usize) -> f32;
    /// Track `index`'s extent.
    fn extent_of(&self, index: usize) -> f32;
    /// The track whose half-open span contains `px`: `px <= 0` is track 0,
    /// a `px` at or past the axis end the last track (an empty axis: 0).
    fn index_at(&self, px: f32) -> usize;
}

/// A merged span of a [`GridGeometry`]: its anchor (top-left) cell and the
/// number of rows and columns it covers. The geometry resolves every covered
/// cell to the anchor, so a merge is ONE item, and its rect is the union of
/// the covered tracks ([`GridGeometry::logical_cell_rect`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GridSpan {
    /// The anchor's row.
    pub row: usize,
    /// The anchor's column.
    pub col: usize,
    /// The rows the span covers (≥ 1).
    pub rows: usize,
    /// The columns the span covers (≥ 1).
    pub cols: usize,
}

impl GridSpan {
    /// A span anchored at (`row`, `col`) covering `rows` × `cols` cells.
    pub const fn new(row: usize, col: usize, rows: usize, cols: usize) -> Self {
        Self {
            row,
            col,
            rows,
            cols,
        }
    }
}

/// The merges of a [`GridGeometry`]: given a cell `(row, col)`, the
/// [`GridSpan`] covering it, or `None` when the cell is not merged (a sheet
/// answers from its model's merge table).
pub type GridSpans = Rc<dyn Fn(usize, usize) -> Option<GridSpan>>;

/// **The one two-axis cell geometry**: where a grid's
/// cells lie in its node's committed frame — the forward map (a cell's
/// rect) and its ONE inverse (the cell under a point, exact or clamped).
///
/// The cells start below a top band (`top`, the column header) and beside a
/// leading band (`leading`, the row header — on the right under RTL, where
/// the column order mirrors). The first `frozen_rows` / `frozen_cols` tracks
/// stay pinned; the rest scroll by `offset`. A merged span is one cell at its
/// anchor ([`Self::spans`]).
#[derive(Clone)]
#[non_exhaustive]
pub struct GridGeometry {
    /// Empty space after each track, excluded from exact hits and cell bounds.
    pub gaps: (f32, f32),
    /// The node's committed bounds.
    pub frame: Rect,
    /// The leading band's width (the cells start after it).
    pub leading: f32,
    /// The top band's height (the cells start below it).
    pub top: f32,
    /// The scroll offset of the unpinned tracks (negative parts read as 0).
    pub offset: openapp_geo::space::Point<openapp_geo::space::Content>,
    /// The pinned leading rows.
    pub frozen_rows: usize,
    /// The pinned leading columns.
    pub frozen_cols: usize,
    /// The row axis.
    pub rows: Rc<dyn GridAxis>,
    /// The column axis.
    pub cols: Rc<dyn GridAxis>,
    /// The merged spans, if the grid has any.
    pub spans: Option<GridSpans>,
    /// The columns run right to left (the leading band on the right).
    pub rtl: bool,
}

impl GridGeometry {
    /// Cells over `rows` × `cols` in `frame`: no header bands, no scroll
    /// offset, nothing pinned, no merges, left to right.
    pub fn new(frame: Rect, rows: Rc<dyn GridAxis>, cols: Rc<dyn GridAxis>) -> Self {
        Self {
            gaps: (0.0, 0.0),
            frame,
            leading: 0.0,
            top: 0.0,
            offset: openapp_geo::space::Point::ZERO,
            frozen_rows: 0,
            frozen_cols: 0,
            rows,
            cols,
            spans: None,
            rtl: false,
        }
    }
    /// Exclude horizontal/vertical gutters from cell bounds and exact hits.
    /// Clamped drag picking continues to choose the nearest track.
    pub fn with_gaps(mut self, horizontal: f32, vertical: f32) -> Self {
        self.gaps = (
            openapp_geo::finite_or(horizontal, 0.0).max(0.0),
            openapp_geo::finite_or(vertical, 0.0).max(0.0),
        );
        self
    }
    /// Set the leading band's width.
    #[must_use]
    pub fn with_leading(mut self, leading: f32) -> Self {
        self.leading = leading;
        self
    }
    /// Set the top band's height.
    #[must_use]
    pub fn with_top(mut self, top: f32) -> Self {
        self.top = top;
        self
    }
    /// Set the scroll offset of the unpinned tracks.
    #[must_use]
    pub fn with_offset(
        mut self,
        offset: openapp_geo::space::Point<openapp_geo::space::Content>,
    ) -> Self {
        self.offset = offset;
        self
    }
    /// Set the pinned leading rows.
    #[must_use]
    pub fn with_frozen_rows(mut self, frozen_rows: usize) -> Self {
        self.frozen_rows = frozen_rows;
        self
    }
    /// Set the pinned leading columns.
    #[must_use]
    pub fn with_frozen_cols(mut self, frozen_cols: usize) -> Self {
        self.frozen_cols = frozen_cols;
        self
    }
    /// Set the merged spans.
    #[must_use]
    pub fn with_spans(mut self, spans: impl Into<Option<GridSpans>>) -> Self {
        self.spans = spans.into();
        self
    }
    /// Set whether the columns run right to left.
    #[must_use]
    pub fn with_rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }
}

impl std::fmt::Debug for GridGeometry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GridGeometry")
            .field("frame", &self.frame)
            .field("gaps", &self.gaps)
            .field("leading", &self.leading)
            .field("top", &self.top)
            .field("offset", &self.offset)
            .field("frozen", &(self.frozen_rows, self.frozen_cols))
            .field("tracks", &(self.rows.count(), self.cols.count()))
            .field("rtl", &self.rtl)
            .finish_non_exhaustive()
    }
}

impl PartialEq for GridGeometry {
    fn eq(&self, other: &Self) -> bool {
        self.frame == other.frame
            && self.gaps == other.gaps
            && self.leading == other.leading
            && self.top == other.top
            && self.offset == other.offset
            && (self.frozen_rows, self.frozen_cols, self.rtl)
                == (other.frozen_rows, other.frozen_cols, other.rtl)
            && Rc::ptr_eq(&self.rows, &other.rows)
            && Rc::ptr_eq(&self.cols, &other.cols)
            && match (&self.spans, &other.spans) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl GridGeometry {
    fn scroll(&self) -> (f32, f32) {
        (self.offset.x.max(0.0), self.offset.y.max(0.0))
    }

    /// `point` as logical `(x, y)` from the frame's leading top corner.
    fn logical(&self, point: Point) -> (f32, f32) {
        let x = point.x - self.frame.origin.x;
        (
            if self.rtl {
                self.frame.size.width - x
            } else {
                x
            },
            point.y - self.frame.origin.y,
        )
    }

    /// A logical rect (from the frame's leading top corner) in the frame,
    /// mirrored under RTL.
    fn visual(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let x = if self.rtl {
            self.frame.size.width - x - w
        } else {
            x
        };
        Rect::new(self.frame.origin.x + x, self.frame.origin.y + y, w, h)
    }

    /// The merge `(row, col)` belongs to, at its anchor (itself if unmerged).
    fn anchor(&self, row: usize, col: usize) -> (usize, usize) {
        match self.spans.as_ref().and_then(|spans| spans(row, col)) {
            Some(span) => (span.row, span.col),
            None => (row, col),
        }
    }

    /// Cell `(row, col)`'s linear position, if the axes hold it.
    pub fn position_of(&self, row: usize, col: usize) -> Option<usize> {
        if row >= self.rows.count() || col >= self.cols.count() {
            return None;
        }
        row.checked_mul(self.cols.count())?.checked_add(col)
    }

    /// The cell at linear `position`, if the axes hold it.
    pub fn cell_of(&self, position: usize) -> Option<(usize, usize)> {
        let cols = self.cols.count();
        let cell = (position.checked_div(cols)?, position % cols.max(1));
        (cell.0 < self.rows.count()).then_some(cell)
    }

    /// The content offset of a logical body coordinate `v` on an axis whose
    /// first `pinned` px stay put and the rest scroll by `scroll`.
    fn content(v: f32, pinned: f32, scroll: f32) -> f32 {
        if v < pinned {
            v
        } else {
            v + scroll
        }
    }

    /// **The cell under `point`** (a merged cell at its anchor), `None` off
    /// the cells (over a band, past the frame, or an empty axis).
    pub fn cell_at(&self, point: Point) -> Option<(usize, usize)> {
        let (x, y) = self.logical(point);
        self.cell_at_logical(x, y)
    }

    /// [`Self::cell_at`] for a logical `(x, y)` — from the frame's leading
    /// top corner, x growing toward the trailing edge (a host's own
    /// direction-oriented pointer frame).
    pub fn cell_at_logical(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if self.rows.count() == 0 || self.cols.count() == 0 {
            return None;
        }
        if !(x.is_finite() && y.is_finite())
            || x >= self.frame.size.width
            || y >= self.frame.size.height
        {
            return None;
        }
        let (vx, vy) = (x - self.leading, y - self.top);
        if vx < 0.0 || vy < 0.0 {
            return None;
        }
        let (sx, sy) = self.scroll();
        let col = self
            .cols
            .index_at(Self::content(vx, self.cols.offset_of(self.frozen_cols), sx));
        let row = self
            .rows
            .index_at(Self::content(vy, self.rows.offset_of(self.frozen_rows), sy));
        let cell = self.anchor(row, col);
        if self.gaps != (0.0, 0.0) {
            let (left, top, width, height) = self.logical_cell_rect(cell.0, cell.1);
            if x < left || x >= left + width || y < top || y >= top + height {
                return None;
            }
        }
        Some(cell)
    }

    /// **The cell under `point`, clamped to the visible cells** (a drag's
    /// picking): past the leading or top band the first track, past the
    /// trailing or bottom edge the last visible one. `None` only for an
    /// empty axis.
    pub fn cell_clamped(&self, point: Point) -> Option<(usize, usize)> {
        let (x, y) = self.logical(point);
        self.cell_clamped_logical(x, y)
    }

    /// [`Self::cell_clamped`] for a logical `(x, y)` (see
    /// [`Self::cell_at_logical`]).
    pub fn cell_clamped_logical(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if self.rows.count() == 0 || self.cols.count() == 0 {
            return None;
        }
        let (sx, sy) = self.scroll();
        let body_w = self.frame.size.width - self.leading;
        let body_h = self.frame.size.height - self.top;
        let pick = |v: f32, body: f32, axis: &dyn GridAxis, frozen: usize, scroll: f32| {
            // NaN reads as the first track (every comparison false).
            if v.is_nan() || v <= 0.0 {
                0
            } else {
                axis.index_at(Self::content(
                    v.min((body - 1.0).max(0.0)),
                    axis.offset_of(frozen),
                    scroll,
                ))
            }
        };
        let col = pick(x - self.leading, body_w, &*self.cols, self.frozen_cols, sx);
        let row = pick(y - self.top, body_h, &*self.rows, self.frozen_rows, sy);
        Some(self.anchor(row, col))
    }

    /// Track `(row, col)`'s logical rect (from the frame's leading top
    /// corner), pinned or scrolled — computed for any track, visible or not.
    pub fn logical_track_rect(&self, row: usize, col: usize) -> (f32, f32, f32, f32) {
        let (sx, sy) = self.scroll();
        let x =
            self.leading + self.cols.offset_of(col) - if col < self.frozen_cols { 0.0 } else { sx };
        let y = self.top + self.rows.offset_of(row) - if row < self.frozen_rows { 0.0 } else { sy };
        (
            x,
            y,
            (self.cols.extent_of(col) - self.gaps.0).max(0.0),
            (self.rows.extent_of(row) - self.gaps.1).max(0.0),
        )
    }

    /// Cell `(row, col)`'s logical rect: a merged span's union from its
    /// anchor — a scrolling suffix hidden behind the pinned prefix stops at
    /// the seam and never shrinks the pinned part.
    pub fn logical_cell_rect(&self, row: usize, col: usize) -> (f32, f32, f32, f32) {
        let Some(span) = self.spans.as_ref().and_then(|spans| spans(row, col)) else {
            return self.logical_track_rect(row, col);
        };
        let (last_row, last_col) = (
            span.row + span.rows.max(1) - 1,
            span.col + span.cols.max(1) - 1,
        );
        let first = self.logical_track_rect(span.row, span.col);
        let last = self.logical_track_rect(last_row, last_col);
        let mut right = last.0 + last.2;
        let mut bottom = last.1 + last.3;
        if span.col < self.frozen_cols && last_col >= self.frozen_cols {
            right = right.max(self.leading + self.cols.offset_of(self.frozen_cols));
        }
        if span.row < self.frozen_rows && last_row >= self.frozen_rows {
            bottom = bottom.max(self.top + self.rows.offset_of(self.frozen_rows));
        }
        (
            first.0,
            first.1,
            (right - first.0).max(0.0),
            (bottom - first.1).max(0.0),
        )
    }

    /// Cell `(row, col)`'s rect in the frame (mirrored under RTL): the
    /// forward map of [`Self::cell_at`].
    pub fn cell_rect(&self, row: usize, col: usize) -> Rect {
        let (x, y, w, h) = self.logical_cell_rect(row, col);
        self.visual(x, y, w, h)
    }
}

/// A grid's cells as keys: `(row, col)` at linear position `row · cols +
/// col` (the [`ItemGeometry::Grid`] vocabulary).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct GridKeys {
    /// The row count.
    pub rows: usize,
    /// The column count.
    pub cols: usize,
}

impl GridKeys {
    /// `rows` × `cols` cells.
    pub const fn new(rows: usize, cols: usize) -> Self {
        Self { rows, cols }
    }
}

impl RowKeys<(usize, usize)> for GridKeys {
    fn len(&self) -> usize {
        self.rows.saturating_mul(self.cols)
    }
    fn key_at(&self, position: usize) -> Option<(usize, usize)> {
        let cell = (
            position.checked_div(self.cols)?,
            position % self.cols.max(1),
        );
        (cell.0 < self.rows).then_some(cell)
    }
    fn position(&self, key: &(usize, usize)) -> Option<usize> {
        (key.0 < self.rows && key.1 < self.cols).then(|| key.0 * self.cols + key.1)
    }
}

type KeysFn<K> = Rc<dyn Fn(&dyn Widget) -> Rc<dyn RowKeys<K>>>;
type GeometryFn = Rc<dyn Fn(&dyn Widget, Rect) -> ItemGeometry>;
type EnabledFn<K> = Rc<dyn Fn(&dyn Widget, &K) -> bool>;

/// A host's item pointer state — the widget keeps it and hands it to its
/// [`ItemHost`] declaration; only the runtime writes it. A host reads it in
/// paint UNTRACKED ([`Self::peek`]): the runtime damages exactly the rows
/// whose state changed, so a pointer move never repaints the whole host.
pub struct ItemPointerState<K: 'static> {
    state: Signal<ItemPointer<K>>,
    /// The item a held press started on.
    pressed: Rc<RefCell<Option<K>>>,
    #[cfg(any(test, feature = "__test-support"))]
    writes: Rc<std::cell::Cell<u32>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_reads: Rc<std::cell::Cell<u32>>,
}

impl<K: 'static> Clone for ItemPointerState<K> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            pressed: Rc::clone(&self.pressed),
            #[cfg(any(test, feature = "__test-support"))]
            writes: Rc::clone(&self.writes),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_reads: Rc::clone(&self.geometry_reads),
        }
    }
}

impl<K: PartialEq + Send + 'static> Default for ItemPointerState<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: PartialEq + Send + 'static> ItemPointerState<K> {
    /// A state no item is under the pointer of.
    pub fn new() -> Self {
        Self {
            state: Signal::new(ItemPointer::default()),
            pressed: Rc::new(RefCell::new(None)),
            #[cfg(any(test, feature = "__test-support"))]
            writes: Rc::new(std::cell::Cell::new(0)),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_reads: Rc::new(std::cell::Cell::new(0)),
        }
    }
}

impl<K: Clone + PartialEq + 'static> ItemPointerState<K> {
    /// The pointer state, untracked (a host's paint reads it this way).
    pub fn peek(&self) -> ItemPointer<K> {
        self.state.peek()
    }

    /// The pointer state as a read-only signal (a tracked reader re-runs on
    /// every change).
    pub fn pointer_signal(&self) -> ReadSignal<ItemPointer<K>> {
        self.state.clone().into()
    }

    /// Test-support: how many times the runtime wrote this state.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn writes_for_test(&self) -> u32 {
        self.writes.get()
    }

    /// Test-support: how many times the runtime read the host's rows (its
    /// keys and geometry, together) — once per pointer fact it resolved.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn geometry_reads_for_test(&self) -> u32 {
        self.geometry_reads.get()
    }

    fn write(&self, next: ItemPointer<K>) -> bool {
        if self.state.peek() == next {
            return false;
        }
        #[cfg(any(test, feature = "__test-support"))]
        self.writes.set(self.writes.get() + 1);
        self.state.set(next);
        true
    }
}

/// **The item-host declaration** a collection makes at mount
/// ([`crate::MountCtx::item_host`]): the pointer state the runtime writes, the
/// rows as keys, and their geometry. `W` is the declaring widget — the mounted
/// node itself.
pub struct ItemHost<K: 'static> {
    pointer: ItemPointerState<K>,
    keys: KeysFn<K>,
    geometry: GeometryFn,
    enabled: Option<EnabledFn<K>>,
    cursor: Option<MovedCursor<K>>,
}

/// A host's keyboard cursor the pointer moves ([`ItemHost::moves_cursor`]),
/// with the key the runtime last published into it.
struct MovedCursor<K: 'static> {
    cursor: Signal<Option<K>>,
    published: RefCell<Option<K>>,
}

/// The declaring node as its widget type `W`.
fn node_as<W: Widget>(node: &dyn Widget) -> &W {
    (node as &dyn std::any::Any).downcast_ref::<W>().unwrap_or_else(|| {
        panic!(
            "an item host declared for `{}` but its node is a `{}` — the closures take the declaring widget itself",
            std::any::type_name::<W>(),
            node.type_name()
        )
    })
}

impl<K: Clone + PartialEq + 'static> ItemHost<K> {
    /// Declare the rows `keys` returns, lying where `geometry` says in the
    /// node's committed `bounds`, with `pointer` the state the runtime writes.
    pub fn new<W: Widget>(
        pointer: &ItemPointerState<K>,
        keys: impl Fn(&W) -> Rc<dyn RowKeys<K>> + 'static,
        geometry: impl Fn(&W, Rect) -> ItemGeometry + 'static,
    ) -> Self {
        Self {
            pointer: pointer.clone(),
            keys: Rc::new(move |node| keys(node_as::<W>(node))),
            geometry: Rc::new(move |node, bounds| geometry(node_as::<W>(node), bounds)),
            enabled: None,
            cursor: None,
        }
    }

    /// **The pointer moves the host's keyboard cursor** (the
    /// menu-shaped lists — Menu, Dropdown, Combobox — show ONE highlight that
    /// both the pointer and the keys move, NSMenu's model). When the pointer
    /// comes onto an item, the runtime publishes its key into `cursor`; when
    /// the pointer leaves the rows, it takes back the key it published, if
    /// the cursor still holds it — a POINTER-set highlight leaves with the
    /// pointer, a KEY-set one stays (fork F2: one rule for every host). A
    /// pointer that rests inside one item publishes nothing, so it never
    /// steals the cursor back from the keys.
    pub fn moves_cursor(mut self, cursor: &Signal<Option<K>>) -> Self {
        self.cursor = Some(MovedCursor {
            cursor: cursor.clone(),
            published: RefCell::new(None),
        });
        self
    }

    /// Only the rows `enabled` accepts take the pointer (a disabled row is
    /// never hovered or active).
    pub fn enabled<W: Widget>(mut self, enabled: impl Fn(&W, &K) -> bool + 'static) -> Self {
        self.enabled = Some(Rc::new(move |node, key| enabled(node_as::<W>(node), key)));
        self
    }

    /// The host's rows at the committed `bounds`: its keys and geometry,
    /// read ONCE per pointer fact the runtime resolves.
    fn rows(&self, node: &dyn Widget, bounds: Rect) -> Rows<K> {
        #[cfg(any(test, feature = "__test-support"))]
        self.pointer
            .geometry_reads
            .set(self.pointer.geometry_reads.get() + 1);
        Rows {
            keys: (self.keys)(node),
            geometry: (self.geometry)(node, bounds),
        }
    }

    fn key_at(
        &self,
        node: &dyn Widget,
        rows: &Rows<K>,
        region: Rect,
        point: Option<Point>,
    ) -> Option<K> {
        let p = point.filter(|p| region.contains(*p))?;
        let position = rows.geometry.position_at(p)?;
        if position >= rows.keys.len() {
            return None;
        }
        let key = rows.keys.key_at(position)?;
        match &self.enabled {
            Some(enabled) if !enabled(node, &key) => None,
            _ => Some(key),
        }
    }
}

/// One read of a host's rows (see `ItemHost::rows`).
struct Rows<K> {
    keys: Rc<dyn RowKeys<K>>,
    geometry: ItemGeometry,
}

/// What the runtime asks of a declared item host, whatever its key type.
pub(crate) trait ItemHostDyn {
    /// The pointer is at `point` in the node's committed frame (`None`: not
    /// over the host's rows, or gone). Writes the pointer state; returns the
    /// rows (in the node's frame) whose state changed.
    fn point(
        &self,
        node: &dyn Widget,
        bounds: Rect,
        region: Rect,
        point: Option<Point>,
    ) -> Vec<Rect>;
    /// A primary press went down (`true`) or up (`false`) at `point`.
    fn press(
        &self,
        node: &dyn Widget,
        bounds: Rect,
        region: Rect,
        point: Option<Point>,
        down: bool,
    ) -> Vec<Rect>;
}

impl<K: Clone + PartialEq + 'static> ItemHost<K> {
    fn settle(&self, rows: &Rows<K>, region: Rect, hovered: Option<K>) -> Vec<Rect> {
        let pressed = self.pointer.pressed.borrow().clone();
        let active = pressed.filter(|p| hovered.as_ref() == Some(p));
        let before = self.pointer.peek();
        let next = ItemPointer { hovered, active };
        if !self.pointer.write(next.clone()) {
            return Vec::new();
        }
        if before.hovered != next.hovered {
            self.move_cursor(next.hovered.clone());
        }
        let mut changed: Vec<K> = Vec::new();
        for key in [before.hovered, before.active, next.hovered, next.active]
            .into_iter()
            .flatten()
        {
            if !changed.contains(&key) {
                changed.push(key);
            }
        }
        changed
            .iter()
            .filter_map(|key| Some(rows.geometry.rect_of(rows.keys.position(key)?, region)))
            .collect()
    }
}

impl<K: Clone + PartialEq + 'static> ItemHost<K> {
    /// The hovered item changed to `hovered`: publish it into the declared
    /// cursor, or take back the key published before when it left the rows.
    fn move_cursor(&self, hovered: Option<K>) {
        let Some(moved) = &self.cursor else { return };
        match hovered {
            Some(key) => {
                moved.cursor.set_if_changed(Some(key.clone()));
                *moved.published.borrow_mut() = Some(key);
            }
            None => {
                let published = moved.published.borrow_mut().take();
                if published.is_some() && moved.cursor.peek() == published {
                    moved.cursor.set(None);
                }
            }
        }
    }
}

impl<K: Clone + PartialEq + 'static> ItemHostDyn for ItemHost<K> {
    fn point(
        &self,
        node: &dyn Widget,
        bounds: Rect,
        region: Rect,
        point: Option<Point>,
    ) -> Vec<Rect> {
        let rows = self.rows(node, bounds);
        let hovered = self.key_at(node, &rows, region, point);
        self.settle(&rows, region, hovered)
    }

    fn press(
        &self,
        node: &dyn Widget,
        bounds: Rect,
        region: Rect,
        point: Option<Point>,
        down: bool,
    ) -> Vec<Rect> {
        let rows = self.rows(node, bounds);
        let hovered = self.key_at(node, &rows, region, point);
        *self.pointer.pressed.borrow_mut() = if down { hovered.clone() } else { None };
        self.settle(&rows, region, hovered)
    }
}

/// **The one item paint door**: `state`'s surface over `rect` — the selected
/// look when selected, the pointer look over it when the item is hovered or
/// active (a pointer state outranks `selected`; the wash composes) — then the
/// item's `content`. A host never composes a row wash itself. An item paints
/// its fill and its state wash on its band only: the host's border and its
/// elevation (a slot resolved over the host's base carries them) are the
/// host's, never the row's.
pub fn paint_item(
    ctx: &mut PaintCtx<'_>,
    rect: Rect,
    radius: f32,
    state: ItemState,
    surfaces: &crate::ItemSurfaces,
    content: impl FnOnce(&mut PaintCtx<'_>),
) {
    let (selected, pointer) = {
        let app = ctx.app_theme();
        (
            state.selected.then(|| {
                crate::ResolvedSurface::of(&surfaces.selected, app)
                    .without_border()
                    .without_shadow()
            }),
            surfaces
                .pointer
                .as_ref()
                .filter(|_| state.hovered || state.active)
                .map(|look| {
                    crate::ResolvedSurface::of(look, app)
                        .without_border()
                        .without_shadow()
                }),
        )
    };
    if let Some(surface) = &selected {
        crate::paint_resolved_surface(ctx, rect, radius, surface);
    }
    if let Some(surface) = &pointer {
        crate::paint_resolved_surface(ctx, rect, radius, surface);
    }
    content(ctx);
}

// ── Accessibility: one item per row (card `w6-05b1`) ───────────────────────

/// A row key's stable accessibility identity: its hash. The publish engine
/// mints one node per `(host, ax key)`, so a row keeps its node — and an
/// assistive cursor on it — for as long as its key lives, through scrolls,
/// sorts and inserts.
pub fn ax_key<K: std::hash::Hash>(key: &K) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// **The one accessibility-item door**: the item node of the row `key` names
/// among `keys` — its identity [`ax_key`], its place in the set from
/// [`RowKeys::position`] (the engine stamps `position_in_set = position + 1`
/// and `size_of_set` from [`ax_items`]' total), `node` its role / name /
/// state, `rect` its band in the host's own box (`None`: frameless). `None`
/// when `keys` does not show `key`.
pub fn ax_item<K: std::hash::Hash>(
    keys: &dyn RowKeys<K>,
    key: &K,
    node: crate::AccessibilityNode,
    rect: Option<[f32; 4]>,
) -> Option<openapp_a11y::AxItem> {
    Some(openapp_a11y::AxItem::new(ax_key(key), keys.position(key)?, node).with_rect(rect))
}

/// The host's items as the collection the engine publishes: `items` (the
/// materialised ones, from [`ax_item`]) of a set of `keys.len()` rows.
pub fn ax_items<K>(
    keys: &dyn RowKeys<K>,
    items: impl IntoIterator<Item = openapp_a11y::AxItem>,
) -> openapp_a11y::AxItemCollection {
    openapp_a11y::AxItemCollection::new(keys.len(), items.into_iter().collect())
}

/// The inverse of [`ax_item`]'s identity: the position and key of the row an
/// inbound accessibility action names, if `keys` still shows it (a stale node
/// names none).
pub fn row_of_ax_key<K: std::hash::Hash>(keys: &dyn RowKeys<K>, ax: u64) -> Option<(usize, K)> {
    (0..keys.len()).find_map(|position| {
        keys.key_at(position)
            .filter(|key| ax_key(key) == ax)
            .map(|key| (position, key))
    })
}

// ── Card `w6-05b2-i` — a host's MOUNTED rows ──────────────────────────────

/// A row template as the host hands it to [`ItemRows::want`]: the row of `key`
/// for its item state. Called ONCE per key while the key is in the band.
pub type RowTemplate<K> = Rc<dyn Fn(&K, ReadSignal<ItemState>) -> Box<dyn Widget>>;
/// A mounted row's item state as the host derives it (tracked reads: the
/// pointer state, the selection) — each row's [`ItemState`] signal is a memo
/// over it, so a pointer move re-renders only the rows whose state changed.
pub type RowState<K> = Rc<dyn Fn(&K) -> ItemState>;

/// **A host's mounted rows**: the rows of its BAND (the
/// visible window plus the overscan the host declares) as real arena nodes,
/// keyed — minted ONCE per key while the key is in the band, retired when it
/// leaves, laid out and painted in the frame that minted them.
///
/// The host keeps one `ItemRows`, binds it at mount ([`Self::bind`]), reports
/// its rows from `children()` ([`Self::children`]), and from its layout (its
/// `structural_placement`) asks for its band ([`Self::want`]) and places the
/// mounted rows ([`Self::placements`]). A band change mints and retires
/// through the runtime's post-walk row commit, and the runtime lays the new
/// rows out at the host's committed rect before paint.
pub struct ItemRows<K: 'static> {
    inner: Rc<RowsInner<K>>,
}

struct RowsInner<K: 'static> {
    /// The host node — published at its mount, cleared at its severance.
    host: crate::IdPublication,
    mounts: crate::reactive_mount::KeyedMounts<K>,
    /// The band (and content revision) of a row commit requested and not yet
    /// run — a re-layout in the same pass asks for nothing twice.
    requested: RefCell<Option<(Vec<K>, Option<u64>)>>,
    /// The content revision the mounted rows were built from: a row's
    /// template ran over its item AT that revision.
    content: std::cell::Cell<Option<u64>>,
    /// The host's row inks, written only when they change.
    inks: Signal<ItemInks>,
    /// The text kind every row declares for its content:
    /// `Content` (a collection's rows are model text), or a picker's own
    /// kind ([`ItemRows::with_text_kind`]).
    text_kind: openapp_paint::TextKind,
    ax_key: fn(&K) -> u64,
    capture_focus: std::cell::Cell<bool>,
    measure_natural: std::cell::Cell<bool>,
    #[allow(clippy::type_complexity)]
    natural_sources: RefCell<HashMap<K, (ReadSignal<f32>, ReadSignal<openapp_geo::Size>)>>,
    focus_sources: RefCell<HashMap<K, crate::MountBound<crate::PseudoBits>>>,
    /// The mounted keys the host's last layout found no place for: their items
    /// are gone ([`ItemRows::placements`]).
    unplaced: RefCell<Vec<K>>,
}

impl<K: 'static> Clone for ItemRows<K> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<K: Eq + std::hash::Hash + Clone + 'static> Default for ItemRows<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + std::hash::Hash + Clone + 'static> ItemRows<K> {
    /// No rows mounted, bound to no host. The rows' content is model text
    /// (`TextKind::Content`).
    pub fn new() -> Self {
        Self::with_text_kind(openapp_paint::TextKind::Content)
    }

    /// Rows whose content declares `kind`: a picker's
    /// candidates (a Combobox's custom rows) are its own text, in the
    /// picker's kind (`Label` by default, `Content` opted in).
    pub fn with_text_kind(kind: openapp_paint::TextKind) -> Self {
        Self::configured(kind, ax_key::<K>)
    }

    fn configured(kind: openapp_paint::TextKind, key: fn(&K) -> u64) -> Self {
        Self {
            inner: Rc::new(RowsInner {
                host: crate::IdPublication::new(),
                mounts: crate::reactive_mount::KeyedMounts::new(),
                requested: RefCell::new(None),
                content: std::cell::Cell::new(None),
                inks: Signal::new(ItemInks::default()),
                text_kind: kind,
                ax_key: key,
                capture_focus: std::cell::Cell::new(false),
                measure_natural: std::cell::Cell::new(false),
                natural_sources: RefCell::new(HashMap::new()),
                focus_sources: RefCell::new(HashMap::new()),
                unplaced: RefCell::new(Vec::new()),
            }),
        }
    }

    /// Construct empty, unbound rows using the host's existing semantic key
    /// for AX parenting. The key policy cannot change after rows are shared.
    pub fn with_ax_key(key: fn(&K) -> u64) -> Self {
        Self::configured(openapp_paint::TextKind::Content, key)
    }

    /// Opt-in native focus observation for hosts that pin focused subtrees.
    /// Reads the runtime's existing row FOCUS/FOCUS_WITHIN publication; it
    /// introduces no focus queue or copied focus state. The optional key policy
    /// follows `with_ax_key`; None retains the normal key policy.
    pub fn with_focus_tracking(key: Option<fn(&K) -> u64>) -> Self {
        let rows = Self::configured(openapp_paint::TextKind::Content, key.unwrap_or(ax_key::<K>));
        rows.inner.capture_focus.set(true);
        rows
    }
    /// Measure native template bodies through the existing natural-body and
    /// committed-size registries. Configure before mounting rows.
    pub fn with_natural_heights(self) -> Self {
        self.inner.measure_natural.set(true);
        self
    }
    /// Mounted row measurements: key, natural content height, committed width.
    /// Negative heights have not been measured yet. Reads subscribe the host.
    pub fn natural_heights(&self) -> Vec<(K, f32, f32)> {
        self.inner
            .natural_sources
            .borrow()
            .iter()
            .map(|(key, (height, size))| (key.clone(), height.get(), size.get().width))
            .collect()
    }

    /// Mounted semantic keys whose native row or descendants hold focus.
    /// Hosts include these keys in their requested band before retiring rows.
    pub fn focused_keys(&self) -> Vec<K> {
        self.inner
            .mounts
            .mounted()
            .into_iter()
            .filter_map(|(key, _)| {
                let focused = self
                    .inner
                    .focus_sources
                    .borrow()
                    .get(&key)
                    .and_then(|source| source.get())
                    .is_some_and(|bits| {
                        bits & (crate::pseudo::FOCUS | crate::pseudo::FOCUS_WITHIN) != 0
                    });
                focused.then_some(key)
            })
            .collect()
    }

    /// **The one overscan default**: the rows mounted on
    /// each side of the visible window, so a short scroll scrolls rows that
    /// already exist.
    pub const OVERSCAN: usize = 2;

    /// The band of positions for a `visible` window over `count` rows: the
    /// window widened by [`Self::OVERSCAN`] on each side, clamped to the rows.
    pub fn band(visible: std::ops::Range<usize>, count: usize) -> std::ops::Range<usize> {
        let end = visible.end.saturating_add(Self::OVERSCAN).min(count);
        visible.start.saturating_sub(Self::OVERSCAN).min(end)..end
    }

    /// Publish the host's row inks (from its geometry preparation, where it
    /// resolves them). A write that changes nothing is no write.
    pub fn set_inks(&self, inks: ItemInks) {
        self.inner.inks.set_if_changed(inks);
    }

    /// The host node these rows mount under — from its `mount` hook (the
    /// identity publication, cleared when the host is severed).
    pub fn bind(&self, mount: &crate::MountCtx<'_>) {
        mount.publish_id(&self.inner.host);
    }

    /// The mounted rows' ids, in band order — the host's `children()`.
    pub fn children(&self, out: &mut Vec<crate::WidgetId>) {
        self.inner.mounts.children(out);
    }

    /// The arena dropped `id` — the host's `forget_child`.
    pub fn forget(&self, id: crate::WidgetId) {
        self.inner.mounts.forget(id);
    }

    /// The mounted row of `key`, if it is mounted.
    pub fn row_of(&self, key: &K) -> Option<crate::WidgetId> {
        self.inner
            .mounts
            .mounted()
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, id)| id)
    }

    /// **Ask for `band`** (keys in display order, each with an item) at the
    /// model's optional content revision `content` — from the host's layout, which
    /// reads the revision TRACKED (the host re-lays out when an item's content
    /// changes). When the mounted keys differ, ONE row commit is requested: it
    /// mints each new key's row through `template` (each with its own
    /// [`ItemState`] signal, a memo over `state`), keeps the survivors
    /// untouched and retires the leavers. When the revision moved, the rows
    /// were built from items that may have changed under their keys (a
    /// position-keyed list's every position; a keyed list's updated item), so
    /// the commit retires the band and mints it again — O(band). A refused request
    /// (outside a pass, or while the runtime lays out committed rows) asks
    /// again on the next layout.
    ///
    /// Pass None only for live templates whose changing fields read their source
    /// reactively. Surviving keys then keep their mounted scope/editor identity
    /// across content publications. Snapshot templates pass Some(revision).
    /// Leaving the mounted band retires the row in either mode, except the row a
    /// drag in flight came from: retiring it would cancel the drag, so it stays
    /// until the first commit after the drag, or until its item is gone.
    pub fn want(
        &self,
        band: Vec<K>,
        content: Option<u64>,
        state: &RowState<K>,
        template: &RowTemplate<K>,
    ) {
        let inner = &self.inner;
        let stale = content.is_some()
            && inner.content.get() != content
            && !inner.mounts.live_keys().borrow().is_empty();
        if !stale && *inner.mounts.live_keys().borrow() == band {
            *inner.requested.borrow_mut() = None;
            inner.content.set(content);
            return;
        }
        if inner
            .requested
            .borrow()
            .as_ref()
            .is_some_and(|(b, c)| *b == band && *c == content)
        {
            return;
        }
        let Some(host) = inner.host.read_only().peek() else {
            return;
        };
        *inner.requested.borrow_mut() = Some((band.clone(), content));
        let (rows, state, template) = (Rc::clone(inner), Rc::clone(state), Rc::clone(template));
        let inks: ReadSignal<ItemInks> = inner.inks.clone().into();
        let text_kind = inner.text_kind;
        let accepted = crate::runtime::request_row_commit(host, move |commit| {
            let source = commit
                .dragged_row()
                .filter(|_| !stale)
                .and_then(|row| rows.mounts.mounted().into_iter().find(|(_, id)| *id == row))
                .map(|(key, _)| key)
                .filter(|key| !band.contains(key) && !rows.unplaced.borrow().contains(key));
            let wanted: Vec<(K, RowBuilder)> = band
                .into_iter()
                .chain(source)
                .map(|key| {
                    let (state, template, k) =
                        (Rc::clone(&state), Rc::clone(&template), key.clone());
                    let row_ax_key = (rows.ax_key)(&key);
                    let inks = inks.clone();
                    let focus_owner = Rc::downgrade(&rows);
                    let build: RowBuilder = Box::new(move || {
                        let memo_key = k.clone();
                        let item = openapp_signals::derived(move || state(&memo_key));
                        let child = template(&k, item.clone());
                        let focus = focus_owner
                            .upgrade()
                            .filter(|rows| rows.capture_focus.get())
                            .map(|rows| {
                                let source = crate::MountBound::new();
                                rows.focus_sources
                                    .borrow_mut()
                                    .insert(k.clone(), source.clone());
                                source
                            });
                        let natural = focus_owner
                            .upgrade()
                            .filter(|rows| rows.measure_natural.get())
                            .map(|rows| {
                                let height = Signal::new(-1.0);
                                let size = Signal::new(openapp_geo::Size::default());
                                rows.natural_sources
                                    .borrow_mut()
                                    .insert(k.clone(), (height.read_only(), size.read_only()));
                                (height, size)
                            });
                        Box::new(ItemRow::new(
                            row_ax_key, child, item, inks, text_kind, focus, natural,
                        )) as Box<dyn Widget>
                    });
                    (key, build)
                })
                .collect();
            if content.is_some() && rows.content.get() != content {
                rows.mounts
                    .reconcile(Vec::new(), &mut CommitRows { commit });
            }
            rows.mounts.reconcile(wanted, &mut CommitRows { commit });
            let live = rows.mounts.live_keys().borrow().clone();
            rows.focus_sources
                .borrow_mut()
                .retain(|key, _| live.contains(key));
            rows.natural_sources
                .borrow_mut()
                .retain(|key, _| live.contains(key));
            rows.content.set(content);
            *rows.requested.borrow_mut() = None;
        });
        if !accepted {
            *inner.requested.borrow_mut() = None;
        }
    }

    /// The mounted rows' placements in the host's frame: `rect_of` places a
    /// key's row (in the host's visual, unscrolled frame); a key it does not
    /// place (no longer shown) is mounted but hidden until the commit that
    /// retires it.
    pub fn placements(
        &self,
        rect_of: impl Fn(&K) -> Option<openapp_geo::space::Rect<openapp_geo::space::Visual>>,
    ) -> Vec<crate::StructuralChildPlacement> {
        let mut unplaced = self.inner.unplaced.borrow_mut();
        unplaced.clear();
        self.inner
            .mounts
            .mounted()
            .into_iter()
            .map(|(key, id)| match rect_of(&key) {
                Some(rect) => crate::StructuralChildPlacement::visual(id, rect, false),
                None => {
                    unplaced.push(key);
                    crate::StructuralChildPlacement::visual(
                        id,
                        openapp_geo::space::Rect::new(0.0, 0.0, 0.0, 0.0),
                        true,
                    )
                }
            })
            .collect()
    }
}

/// **A host's row inks**: what its rows' content inks
/// on the row's ground — resolved by the host from its item slots, its focus
/// and the theme exactly as it paints the rows' surfaces, published to its
/// rows through [`ItemRows::set_inks`]. Each mounted row picks from them by
/// its [`ItemState`]; its content inherits the pick through the cascade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemInks {
    /// The content ink of a selected row.
    pub selected: Option<openapp_paint::Color>,
    /// A declared pointer ink, for the row under the pointer.
    pub pointer: Option<openapp_paint::Color>,
    /// The one disabled token: the group opacity of a row its host disables.
    pub disabled_opacity: f32,
}

impl Default for ItemInks {
    /// No ink of its own: every row inherits its host's; nothing dims.
    fn default() -> Self {
        Self {
            selected: None,
            pointer: None,
            disabled_opacity: 1.0,
        }
    }
}

impl ItemInks {
    /// The ink of a row in `state`, in the ladder's order: a declared pointer
    /// ink on the row under the pointer, then the selected ink, then none
    /// (the row inherits its host's ink).
    pub fn ink_for(&self, state: ItemState) -> Option<openapp_paint::Color> {
        match (
            state.hovered.then_some(self.pointer).flatten(),
            state.selected,
        ) {
            (Some(pointer), _) => Some(pointer),
            (None, true) => self.selected,
            (None, false) => None,
        }
    }

    /// The group opacity of a row in `state`: the disabled token for a row
    /// its host disables, else none.
    pub fn opacity_for(&self, state: ItemState) -> f32 {
        if state.disabled {
            self.disabled_opacity
        } else {
            1.0
        }
    }
}

/// One row's deferred build (the template runs inside the row's scope).
type RowBuilder = Box<dyn FnOnce() -> Box<dyn Widget>>;

/// The row commit's mints and retirements for [`KeyedMounts::reconcile`].
///
/// [`KeyedMounts::reconcile`]: crate::reactive_mount::KeyedMounts::reconcile
struct CommitRows<'c, 'a> {
    commit: &'c mut crate::runtime::RowCommit<'a>,
}

impl crate::reactive_mount::MountSink<RowBuilder> for CommitRows<'_, '_> {
    fn mint(&mut self, builder: RowBuilder) -> Option<crate::reactive_mount::SubtreeEntry> {
        self.commit
            .mint(builder)
            .map(|(scope, id)| crate::reactive_mount::SubtreeEntry { id, scope })
    }
    fn retire(&mut self, ids: &[crate::WidgetId]) {
        for &id in ids {
            self.commit.drop_row(id);
        }
    }
}

/// **The row node** an [`ItemRows`] mints around each template: its item's
/// state, and the template's widget placed over the whole row.
pub(crate) struct ItemRow {
    natural: Option<(Signal<f32>, Signal<openapp_geo::Size>)>,
    /// The row's item key as its AX item names it ([`ax_key`]) — the
    /// accessibility walk publishes the row's nodes under that item (Q5).
    pub(crate) ax_key: u64,
    focus: Option<crate::MountBound<crate::PseudoBits>>,
    pending: Option<Box<dyn Widget>>,
    child: Option<crate::WidgetId>,
    /// The row's item state (a memo over its host's pointer state and
    /// selection) and its host's inks: together they pick the row's look.
    state: ReadSignal<ItemState>,
    inks: ReadSignal<ItemInks>,
    /// The row's declarations in the ONE storage shape (`StyleSlots`): the
    /// BASE slot carries no ink of its own (its content inherits the host's),
    /// the SELECTED slot — the row's persistent pick — carries its host's ink
    /// for its state. The cascade carries the ink to the content and the
    /// runtime's layer dims a disabled row.
    slots: openapp_style::StyleSlots<crate::StyleProps>,
}

impl ItemRow {
    fn new(
        ax_key: u64,
        child: Box<dyn Widget>,
        state: ReadSignal<ItemState>,
        inks: ReadSignal<ItemInks>,
        text_kind: openapp_paint::TextKind,
        focus: Option<crate::MountBound<crate::PseudoBits>>,
        natural: Option<(Signal<f32>, Signal<openapp_geo::Size>)>,
    ) -> Self {
        let opacity = {
            let (state, inks) = (state.clone(), inks.clone());
            openapp_signals::MaybeSignal::computed(move || inks.get().opacity_for(state.get()))
        };
        let color = {
            let (state, inks) = (state.clone(), inks.clone());
            openapp_signals::MaybeSignal::computed(move || {
                openapp_style::ThemeColor::from(inks.get().ink_for(state.get()).unwrap_or_default())
            })
        };
        Self {
            natural,
            ax_key,
            focus,
            pending: Some(child),
            child: None,
            state,
            inks,
            // Both looks declare the row's text kind — its host's: MODEL text
            // (`TextKind::Content`, the collections) does not take the host's
            // chrome case transform or decoration; a picker's own text (`Label`)
            // does. A text classification only — the row masks none of its
            // content's interaction state (a button in a row keeps its own
            // hover and press).
            slots: openapp_style::StyleSlots::default()
                .with_base(
                    crate::StyleProps::default()
                        .with_opacity(opacity.clone())
                        .with_text_kind(text_kind),
                )
                .with_selected(
                    crate::StyleProps::default()
                        .with_color(color)
                        .with_opacity(opacity)
                        .with_text_kind(text_kind),
                ),
        }
    }
}

impl crate::Renderable for ItemRow {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect) {}
}

impl Widget for ItemRow {
    fn natural_measure_body(&self) -> Option<crate::WidgetId> {
        self.natural.as_ref().and(self.child)
    }
    fn mount(&self, mount: &crate::MountCtx<'_>) {
        if let Some((height, size)) = &self.natural {
            mount.natural_body_height(height.clone());
            mount.size_reporter(size.clone());
        }
        if let Some(target) = &self.focus {
            if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
                mount.bind(target, source);
            }
        }
    }

    /// The row's look: its pick of its host's inks for its state (a tracked
    /// read — the walk reading the declaration re-runs when the pick changes).
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        let inked = self.inks.get().ink_for(self.state.get()).is_some();
        if inked {
            self.slots.selected.as_ref()
        } else {
            self.slots.base.as_ref()
        }
    }
    fn type_name(&self) -> &'static str {
        "ItemRow"
    }
    /// A row is no pointer target of its own: its state is its item's
    /// (`ItemState`, from its host's pointer state). The pointer over a row's
    /// bare band is over its HOST (which takes its hover and press); a widget
    /// in the row (a button) is still the hit leaf and takes its own.
    fn mapping(&self) -> crate::Mapping {
        crate::Mapping::new().hit_self(false)
    }
    fn register_children(&mut self, arena: &mut crate::WidgetArena) {
        if let Some(child) = self.pending.take() {
            self.child = Some(arena.insert_dyn(child).0);
        }
    }
    fn children(&self, out: &mut Vec<crate::WidgetId>) {
        out.extend(self.child);
    }
    fn forget_child(&mut self, id: crate::WidgetId) {
        if self.child == Some(id) {
            self.child = None;
        }
    }
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::StructuralContainer {
            own_size: crate::OwnSize::Auto,
            children: Vec::new(),
        })
    }
    /// No child floor: a row's box is the rect its host places it at (the full
    /// row band), never a hugging axis, so there is no fixpoint to break.
    fn content_floor(&self) -> Option<crate::ContentFloor> {
        None
    }
    /// The template's widget covers the whole row (what the detached row's
    /// content box was).
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: openapp_geo::Size,
        _solved_children: &[crate::SolvedChild],
    ) -> Option<crate::StructuralPlacement> {
        Some(crate::StructuralPlacement {
            own_size: None,
            children: self
                .child
                .into_iter()
                .map(|id| {
                    crate::StructuralChildPlacement::visual(
                        id,
                        openapp_geo::space::Rect::new(
                            0.0,
                            0.0,
                            own_solved_size.width,
                            own_solved_size.height,
                        ),
                        false,
                    )
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod lower_e_fixed_rows_parity {
    use super::*;
    use openapp_layout::rows::FixedRows;
    #[test]
    fn uniform_geometry_matches_fixed_rows_for_invalid_and_extreme_pitch() {
        let region = Rect::new(5.0, 0.0, 100.0, 100.0);
        for pitch in [0.0, -1.0, f32::NAN, f32::INFINITY, 0.1, 24.0, f32::MAX] {
            let geometry = ItemGeometry::uniform(0.0, pitch);
            let rows = FixedRows::new(pitch);
            for y in [f32::NAN, f32::NEG_INFINITY, -1.0, 0.0, 24.0, f32::INFINITY] {
                assert_eq!(
                    geometry.position_clamped(Point::new(0.0, y), 100),
                    rows.index_clamped(100, y),
                    "pitch={pitch},y={y}"
                );
            }
            for index in [0, 1, 16_777_217, usize::MAX] {
                let actual = geometry.rect_of(index, region);
                assert_eq!(
                    actual.origin.y,
                    rows.extent(index),
                    "pitch={pitch},index={index}"
                );
                assert_eq!(actual.size.height, rows.pitch());
            }
        }
    }
}
