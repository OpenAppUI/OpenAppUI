//! Frozen panes — the 4-quadrant split with pinned-axis offset zeroing (GR2).
//!
//! A grid with frozen panes pins a prefix of leading rows and/or cols so they
//! stay put while the body scrolls (Excel's frozen panes, Notion's sticky
//! header row, a spreadsheet's frozen corner). The mechanism is a **4-quadrant
//! split** — frozen corner / frozen-row band / frozen-col band / scrolling body
//! — where each frozen band re-runs the SAME [`GridWindow::compute`] the
//! scrolling body uses, restricted to the pinned index range, **with the pinned
//! axis's scroll offset forced to `0`**. That single "zero the pinned axis"
//! rule is the whole design: no bespoke frozen math, one code path reused four
//! times.
//!
//! - [`Frozen`] is the descriptor — how many LEADING rows/cols are pinned.
//! - [`FrozenLayout`] is the result — the four quadrant [`VisibleGrid`] windows
//!   plus the viewport-space band [`Rect`](openapp_geo::space::Rect)s that place each quadrant, plus the
//!   per-quadrant scroll translation (the pinned axis of each frozen quadrant is
//!   `0`). Its `*_cell_rect` accessors resolve a cell's VIEWPORT-space geometry:
//!   because the frozen-row quadrant's applied vertical offset is `0`, a pinned
//!   header cell keeps `origin.y == 0` while a body cell is shifted by the
//!   scroll — the load-bearing observable of the whole surface.
//!
//! [`GridWindow::compute`]: crate::engine::GridWindow::compute

use openapp_geo::space::{Content, Local, Rect as SpaceRect};
use openapp_geo::Point; // Scroll translation vector; not a positioned point.
type Rect = SpaceRect<Local>;

use crate::engine::{AxisMetrics, GridWindow, VisibleGrid};

/// How many LEADING rows and cols are pinned.
///
/// The counts index into the pinned prefix of each axis: `Frozen { rows: 1,
/// cols: 0 }` = a sticky header row, `Frozen { rows: 0, cols: 1 }` = a pinned
/// first column, `Frozen { rows: 1, cols: 1 }` = the classic frozen corner,
/// `Frozen { rows: 0, cols: 0 }` = no freezing (the body is the whole grid).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Frozen {
    /// The count of LEADING pinned rows (`0` = no frozen rows).
    pub rows: usize,
    /// The count of LEADING pinned cols (`0` = no frozen cols).
    pub cols: usize,
}

impl Frozen {
    /// Pin the leading `rows` rows and `cols` columns.
    pub const fn new(rows: usize, cols: usize) -> Self {
        Frozen { rows, cols }
    }
}

/// The 4-quadrant frozen-panes result: four windows + four viewport-space
/// placement rects + four per-quadrant scroll translations.
///
/// Each quadrant carries a [`VisibleGrid`] (which cells are visible in that
/// quadrant) and a band [`Rect`](openapp_geo::space::Rect) (where on the viewport the quadrant paints).
/// The `*_offset` [`Point`]s are the scroll translation the consumer applies to
/// that quadrant's content — and the whole point of frozen panes lives here:
/// the PINNED axis of each frozen quadrant is forced to `0`, so a pinned band
/// does not scroll. The `*_cell_rect` accessors fold that translation into a
/// [`GridWindow::cell_rect`] to yield a cell's VIEWPORT-space rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct FrozenLayout {
    /// The frozen corner window — pinned rows × pinned cols (fully fixed; both
    /// axes' offsets zeroed).
    pub corner: VisibleGrid,
    /// The frozen-row band window — pinned rows × body cols (scrolls
    /// horizontally only; the vertical offset is zeroed).
    pub frozen_row: VisibleGrid,
    /// The frozen-col band window — body rows × pinned cols (scrolls vertically
    /// only; the horizontal offset is zeroed).
    pub frozen_col: VisibleGrid,
    /// The scrolling body window — body rows × body cols (both axes honor the
    /// full scroll offset; both ranges start past the pinned prefix).
    pub body: VisibleGrid,
    /// Viewport-space rectangle the frozen corner paints into (top-left, fixed).
    pub corner_band: Rect,
    /// Viewport-space rectangle the frozen-row band paints into (top strip,
    /// right of the corner).
    pub frozen_row_band: Rect,
    /// Viewport-space rectangle the frozen-col band paints into (left strip,
    /// below the corner).
    pub frozen_col_band: Rect,
    /// Viewport-space rectangle the scrolling body paints into (below and right
    /// of the frozen bands).
    pub body_band: Rect,
    /// The scroll translation applied to the corner quadrant — both axes zeroed.
    pub corner_offset: Point,
    /// The scroll translation applied to the frozen-row band — the pinned
    /// VERTICAL axis is zeroed (`y == 0`); the horizontal axis scrolls.
    pub frozen_row_offset: Point,
    /// The scroll translation applied to the frozen-col band — the pinned
    /// HORIZONTAL axis is zeroed (`x == 0`); the vertical axis scrolls.
    pub frozen_col_offset: Point,
    /// The scroll translation applied to the scrolling body — the full offset.
    pub body_offset: Point,
}

impl FrozenLayout {
    /// The frozen corner cell's VIEWPORT-space rectangle — both axes pinned, so
    /// the geometry is the un-scrolled content rect ([`corner_offset`] is
    /// `(0, 0)`).
    ///
    /// [`corner_offset`]: Self::corner_offset
    #[must_use]
    pub fn corner_cell_rect(
        &self,
        rows: &AxisMetrics,
        cols: &AxisMetrics,
        row: usize,
        col: usize,
    ) -> Rect {
        translate(
            GridWindow::from_axes(rows, cols).cell_rect(row, col),
            self.corner_offset,
        )
    }

    /// A frozen-row-band cell's VIEWPORT-space rectangle. Because
    /// [`frozen_row_offset`](Self::frozen_row_offset) has `y == 0` (the pinned
    /// vertical axis is zeroed), a pinned header cell keeps `origin.y == 0`
    /// regardless of the scroll — it does NOT slide with the body.
    #[must_use]
    pub fn frozen_row_cell_rect(
        &self,
        rows: &AxisMetrics,
        cols: &AxisMetrics,
        row: usize,
        col: usize,
    ) -> Rect {
        translate(
            GridWindow::from_axes(rows, cols).cell_rect(row, col),
            self.frozen_row_offset,
        )
    }

    /// A frozen-col-band cell's VIEWPORT-space rectangle. Because
    /// [`frozen_col_offset`](Self::frozen_col_offset) has `x == 0` (the pinned
    /// horizontal axis is zeroed), a pinned first-column cell keeps
    /// `origin.x == 0` regardless of the horizontal scroll.
    #[must_use]
    pub fn frozen_col_cell_rect(
        &self,
        rows: &AxisMetrics,
        cols: &AxisMetrics,
        row: usize,
        col: usize,
    ) -> Rect {
        translate(
            GridWindow::from_axes(rows, cols).cell_rect(row, col),
            self.frozen_col_offset,
        )
    }

    /// A scrolling-body cell's VIEWPORT-space rectangle — the full scroll offset
    /// ([`body_offset`](Self::body_offset)) is applied, so a body cell's
    /// `origin` is shifted by the scroll (the divergence from the pinned bands).
    #[must_use]
    pub fn body_cell_rect(
        &self,
        rows: &AxisMetrics,
        cols: &AxisMetrics,
        row: usize,
        col: usize,
    ) -> Rect {
        translate(
            GridWindow::from_axes(rows, cols).cell_rect(row, col),
            self.body_offset,
        )
    }
}

/// Translate a content-space cell rect into viewport space by subtracting the
/// quadrant's applied scroll offset (the consumer's paint-time translation).
fn translate(cell: SpaceRect<Content>, offset: Point) -> Rect {
    Rect::new(
        cell.origin.x - offset.x,
        cell.origin.y - offset.y,
        cell.size.width,
        cell.size.height,
    )
}
