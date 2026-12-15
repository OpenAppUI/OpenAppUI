//! [`GridWindow`] — genuine 2D virtualization: the visible row×col ranges plus
//! per-cell geometry, computed from two [`AxisMetrics`] prefix-sum axes.
//!
//! # Two independent axes, windowed independently
//!
//! [`GridWindow::compute`] runs [`AxisMetrics::index_at`] on EACH axis
//! independently — rows off `offset.y`, cols off `offset.x` — so a scroll that
//! lands mid-grid returns a row range that does NOT start at `0` AND a column
//! range windowed off the horizontal offset. That is the divergence from
//! row-only virtualization: `openapp-widgets` `TableView` windows rows only and
//! paints EVERY column ([`table_view.rs` `compute_extents`]); a
//! [`VisibleGrid`] carries a real [`cols`](VisibleGrid::cols) range, so a
//! 1M×1M grid windows in O(log n) per axis, not O(cols).
//!
//! # Pure geometry — no `Signal`, no subscription, no painting
//!
//! The engine is PULL: the consumer (GR6 `SheetView`, GR5 `DocTable`, or any
//! third-party grid surface) calls [`compute`](GridWindow::compute) per
//! frame/event with the current viewport [`Rect`](openapp_geo::space::Rect) and scroll [`Point`], then
//! iterates `visible.rows × visible.cols` calling
//! [`cell_rect`](GridWindow::cell_rect). All geometry is returned in
//! UN-scrolled content space; the consumer applies the scroll translation at
//! paint time, so the engine stays scroll-agnostic and pure.
//!
//! # Revert-replay (band-aid-immune)
//!
//! Each production arm below is load-bearing against a behavioral witness arm
//! in `tests/spec_red_gr2_grid_window_2d.rs`:
//!
//! - Collapsing the col computation to `0 .. col_count` (dropping the
//!   independent col `index_at` off `offset.x`) re-REDs the
//!   `grid_window_cols_track_horizontal_offset` arm — cols no longer shift with
//!   `offset.x`.
//! - Reverting the row `index_at` consult to the uniform `content_y /
//!   row_height` division (the `VirtualList` shape) re-REDs the
//!   `grid_window_variable_extent_row_window` arm — a tall `set_extent` override
//!   makes the uniform-division stub over-count the visible rows.
//! - Making [`cell_rect`](GridWindow::cell_rect) subtract the scroll offset
//!   (returning scroll-relative geometry) re-REDs the
//!   `grid_window_cell_rect_content_space` arm (`cell_rect(10, 0).origin.y`
//!   reads `≠ 200.0`).
//!
//! All three were dry-run reverted, observed RED, and restored → GREEN.
//!
//! [`compute_with_frozen`](GridWindow::compute_with_frozen) adds a
//! fourth arm against `tests/spec_red_gr2_frozen_panes.rs`: reverting the
//! frozen-row band's pinned-axis zeroing (`frozen_row_offset` from
//! `Point { x: offset.x, y: 0.0 }` to the full `offset`) makes the header scroll
//! with the body, so `frozen_row_cell_rect(.., 0, 0).origin.y` reads `≠ 0.0` and
//! `frozen_row_pins_while_body_scrolls` re-REDs. Dry-run reverted, observed RED,
//! restored → GREEN. (The structural arm — dropping the `frozen: Frozen` param
//! or narrowing `FrozenLayout` — re-REDs the source-presence tests, verified RED
//! before the surface existed.) A fifth arm covers the quadrant windows: reverting
//! the scrolled-axis WINDOW-offset shift (`offset + pinned_prefix_extent` back
//! to the bare `offset` in `compute_with_frozen`'s per-quadrant window offsets)
//! drops visible far-edge tracks from the quadrant windows, so the
//! `frozen_body_window_covers_visible_bottom_edge` /
//! `…_right_edge` / `frozen_corner_bands_cover_their_scrolled_axis_far_edge`
//! coverage arms re-RED while the pinning arms stay GREEN (independently
//! load-bearing). Dry-run reverted, observed RED, restored → GREEN.
//!
//! [`resolve_span`](GridWindow::resolve_span) + [`span_rect`](GridWindow::span_rect)
//! add span-aware layout arms against
//! `tests/spec_red_gr2_span_resolution.rs`: replacing `resolve_span`'s
//! `Some(span) => span.anchor` arm with an echo (`Some(_) => cell`) makes an
//! interior coordinate resolve to itself, so `resolve_span(CellAddr {3, 3})` reads
//! `≠ CellAddr {2, 2}` and `resolve_span_maps_interior_to_anchor` re-REDs; making
//! `span_rect` return the single-cell `cell_rect(anchor)` instead of summing the
//! span extent makes the merged union read `Rect::new(40, 40, 20, 20) ≠
//! Rect::new(40, 40, 40, 40)` and `span_rect_is_merged_union` re-REDs. Both were
//! dry-run reverted, observed RED, restored → GREEN. (The structural arm —
//! deleting `resolve_span` / `span_rect` or narrowing their `CellAddr` param /
//! `CellAddr` + `Rect` return — re-REDs the source-presence tests.)
//!
//! [`compute_with_edit_pin`](GridWindow::compute_with_edit_pin) + the pin-aware
//! [`contains`](VisibleGrid::contains) add the edit force-pin:
//! `compute_with_edit_pin` windows in 2D via `compute` then sets
//! [`VisibleGrid.pinned`](VisibleGrid::pinned) from the editing address, and
//! `contains` reports the editing cell a mounted-set member even when it scrolls
//! beyond the windowed ranges (`… || self.pinned == Some(addr)`). Narrowing
//! `contains` back to a `rows`×`cols`-only test (dropping the `pinned` disjunct),
//! or dropping `compute_with_edit_pin`'s `editing` arg so `pinned` is always
//! `None`, makes the out-of-window editing cell report NOT-mounted → the host
//! unmounts its editor mid-edit — re-REDing the force-pin behavioral arm in
//! `tests/behav_gr3_force_pin_mounted_set.rs`. Dry-run reverted, observed RED,
//! restored → GREEN.
//!
//! [`table_view.rs` `compute_extents`]: the un-virtualized column-extent rebuild
//! this GENERALIZES (see the crate-level module doc).

use std::ops::Range;

use openapp_geo::space::{Content, Local, Rect as SpaceRect};
use openapp_geo::Point; // Scroll translation vector; not a positioned point.
type Rect = SpaceRect<Local>;
use openapp_model::{CellAddr, SparseGridModel};

use crate::engine::frozen::{Frozen, FrozenLayout};
use crate::engine::AxisMetrics;

/// The 2D window result: two INDEPENDENT half-open axis ranges.
///
/// [`rows`](Self::rows) and [`cols`](Self::cols) are each a genuine windowed
/// `Range<usize>` — the divergence from row-only virtualization (a `TableView`
/// never windows columns). Both are half-open (`start..end`, `end` exclusive)
/// and always within `[0, count]` on their axis; a `count == 0` axis yields the
/// empty range `0..0`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct VisibleGrid {
    /// The windowed row range (inclusive first visible row .. exclusive one past
    /// the last visible row), clamped to the row axis's track count.
    pub rows: Range<usize>,
    /// The INDEPENDENTLY-windowed column range — computed off `offset.x` and the
    /// viewport width, NOT hard-wired to `0..col_count`. This is what proves
    /// genuine 2D windowing.
    pub cols: Range<usize>,
    /// The FORCE-PINNED editing cell — held in the mounted set
    /// even when its `(row, col)` scrolls beyond the windowed [`rows`](Self::rows)
    /// × [`cols`](Self::cols) ranges, so an in-flight edit is never torn down by a
    /// scroll that windows its cell out. [`GridWindow::compute`] leaves this
    /// `None`; [`GridWindow::compute_with_edit_pin`] sets it from the editing
    /// address, and [`contains`](Self::contains) treats it as a mounted-set member
    /// regardless of the range test. The GR2 `{ rows, cols }` shape cannot express
    /// "keep this out-of-window cell mounted"; this slot is the representation.
    pub pinned: Option<CellAddr>,
}

impl VisibleGrid {
    /// The mounted-set membership the host consults per candidate cell to decide
    /// mount vs unmount.
    ///
    /// `addr` is a mounted-set member when it falls inside the windowed
    /// [`rows`](Self::rows) × [`cols`](Self::cols) ranges **OR** it is the
    /// force-[`pinned`](Self::pinned) editing cell. The `|| self.pinned ==
    /// Some(addr)` disjunct is the load-bearing force-pin: without it, the editing
    /// cell reports NOT-mounted the instant it scrolls beyond the window, the host
    /// unmounts its editor, and the in-flight edit is destroyed (narrowing
    /// this to a `rows`×`cols`-only test re-REDs the scroll-out Drop-spy
    /// observable). A cell that is both windowed and pinned is a single member —
    /// the host keys its mount diff on [`CellAddr`], so it is not mounted twice.
    #[must_use]
    pub fn contains(&self, addr: CellAddr) -> bool {
        self.rows.contains(&(addr.row as usize)) && self.cols.contains(&(addr.col as usize))
            || self.pinned == Some(addr)
    }
}

/// The 2D windowing entry point + `cell_rect` geometry holder.
///
/// A `GridWindow` borrows the two [`AxisMetrics`] axes (rows, cols) so
/// [`cell_rect`](Self::cell_rect) can resolve un-scrolled content-space
/// geometry from their `offset_of`/`extent_of`. The windowing computation
/// itself, [`compute`](Self::compute), is a pure associated function over the
/// two axes + viewport + offset (it needs no instance).
///
/// # Example
///
/// ```
/// use openapp_geo::Point;
/// use openapp_geo::space::{Local, Rect as SpaceRect};
/// type Rect = SpaceRect<Local>;
/// use openapp_grid::engine::{AxisMetrics, GridWindow};
///
/// let rows = AxisMetrics::new(1000, 20.0);
/// let cols = AxisMetrics::new(1000, 20.0);
///
/// // A 100×100 viewport scrolled to y = 210 over a 20px-uniform grid.
/// let viewport = Rect::new(0.0, 0.0, 100.0, 100.0);
/// let offset = Point::new (  0.0,  210.0 );
///
/// let visible = GridWindow::compute(&rows, &cols, viewport, offset);
/// assert_eq!(visible.rows, 10..16); // windowed off offset.y — not 0..N
/// assert_eq!(visible.cols, 0..6);   // windowed independently off offset.x
///
/// let window = GridWindow::from_axes(&rows, &cols);
/// assert_eq!(window.cell_rect(10, 0), openapp_geo::space::Rect::<openapp_geo::space::Content>::new(0.0, 200.0, 20.0, 20.0));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct GridWindow<'a> {
    /// The row axis (borrowed) — resolves the vertical `cell_rect` geometry.
    rows: &'a AxisMetrics,
    /// The column axis (borrowed) — resolves the horizontal `cell_rect`
    /// geometry.
    cols: &'a AxisMetrics,
}

impl<'a> GridWindow<'a> {
    /// Borrow the two axes so [`cell_rect`](Self::cell_rect) can resolve
    /// per-cell geometry. The axes are read-only; the window holds no scroll
    /// state (geometry is returned in content space).
    ///
    /// (Named `from_axes` rather than `new` deliberately: it is a zero-cost
    /// borrow of two existing axes, and the sibling source-presence
    /// witness pins `AxisMetrics::new` as the crate's sole `fn new` head.)
    #[must_use]
    pub fn from_axes(rows: &'a AxisMetrics, cols: &'a AxisMetrics) -> Self {
        Self { rows, cols }
    }

    /// Compute the visible 2D window — the first-through-last visible row range
    /// AND the INDEPENDENTLY-windowed column range — from the two axes, the
    /// viewport [`Rect`](openapp_geo::space::Rect), and the scroll [`Point`].
    ///
    /// Each axis is windowed by [`AxisMetrics::index_at`] (an O(log n) monotone
    /// descent): the row range is
    /// `rows.index_at(offset.y) .. rows.index_at(offset.y + viewport.height) +
    /// 1` (half-open, the `+ 1` including the last partially-visible track), and
    /// the col range is the SAME computation on the col axis off `offset.x` +
    /// `viewport.width` — run independently, never collapsed to `0..col_count`.
    /// Both ranges are clamped to their axis's track count; a `count == 0` axis
    /// yields `0..0` (no panic). No allocation is proportional to the grid, so a
    /// 1M×1M grid windows in O(log n) per axis.
    // `#[rustfmt::skip]`: the spec'd signature is kept on ONE line so the AP#15
    // SOURCE-PRESENCE witness (`tests/spec_red_gr2_grid_window_2d.rs`), which
    // matches the whitespace-collapsed exact signature and keeps spaces adjacent
    // to punctuation, sees `compute(rows: …, offset: Point) -> VisibleGrid`
    // contiguous. rustfmt would otherwise wrap the >100-col line and insert a
    // space after `(` / a trailing comma, breaking the exact match.
    #[rustfmt::skip]
    #[must_use]
    pub fn compute<S>(rows: &AxisMetrics, cols: &AxisMetrics, viewport: SpaceRect<S>, offset: Point) -> VisibleGrid {
        VisibleGrid {
            rows: axis_window(rows, offset.y, viewport.size.height),
            cols: axis_window(cols, offset.x, viewport.size.width),
            pinned: None,
        }
    }

    /// Compute the visible 2D window WHILE an edit is live, FORCE-PINNING the
    /// editing cell into the mounted set.
    ///
    /// This is the entry the host calls per frame/event while editing: it windows
    /// in 2D EXACTLY like [`compute`](Self::compute) (it delegates to it), then
    /// records `editing` in [`VisibleGrid::pinned`]. The result's mounted-set
    /// membership ([`VisibleGrid::contains`]) therefore includes the editing cell
    /// even after a scroll moves its `(row, col)` beyond the windowed ranges, so
    /// the in-cell editor is never unmounted mid-edit (Excel keeps the edit live;
    /// commit-on-scroll-out is rejected as surprising silent data loss).
    /// Passing `editing == None` yields exactly [`compute`](Self::compute)'s
    /// result (`pinned == None`) — the non-editing frame path is unchanged.
    ///
    /// The `editing: Option<CellAddr>` param is load-bearing: a `compute` that
    /// drops it cannot force-pin (reverting to `compute` re-REDs the
    /// scroll-out Drop-spy observable).
    // `#[rustfmt::skip]`: the spec'd signature is kept on ONE line so the AP#15
    // SOURCE-PRESENCE witness (`behav_gr3_editing_cell_pinned_in_window.rs`),
    // which matches the whitespace-collapsed exact signature, sees it contiguous.
    #[rustfmt::skip]
    #[must_use]
    pub fn compute_with_edit_pin<S>(rows: &AxisMetrics, cols: &AxisMetrics, viewport: SpaceRect<S>, offset: Point, editing: Option<CellAddr>) -> VisibleGrid {
        VisibleGrid {
            pinned: editing,
            ..Self::compute(rows, cols, viewport, offset)
        }
    }

    /// Compute the FROZEN-PANES 4-quadrant split: pin `frozen.rows` leading rows
    /// and/or `frozen.cols` leading cols so they stay put while the body
    /// scrolls, returning a [`FrozenLayout`] of four [`VisibleGrid`] windows +
    /// their viewport-space band [`Rect`](openapp_geo::space::Rect)s.
    ///
    /// The mechanism is a reuse of [`compute`](Self::compute) FOUR times, once
    /// per quadrant, each frozen band with its **pinned axis's scroll offset
    /// forced to `0`** — the whole design in one rule (no bespoke frozen math):
    ///
    /// - **corner** (pinned rows × pinned cols): BOTH offsets zeroed
    ///   (`Point { x: 0.0, y: 0.0 }`); ranges restricted to `0..frozen.rows` ×
    ///   `0..frozen.cols`.
    /// - **frozen-row band** (pinned rows × body cols): the VERTICAL offset is
    ///   zeroed (translation `Point { x: offset.x, y: 0.0 }`) so the pinned rows
    ///   do not slide; the row range is the pinned prefix, the col range windows
    ///   past the pinned cols.
    /// - **frozen-col band** (body rows × pinned cols): the HORIZONTAL offset is
    ///   zeroed (translation `Point { x: 0.0, y: offset.y }`).
    /// - **body** (body rows × body cols): the full `offset` is honored in the
    ///   translation, both ranges starting past the pinned prefix.
    ///
    /// Each quadrant's WINDOW is computed off its **window offset**, which on a
    /// SCROLLED axis is the applied translation PLUS the pinned-prefix extent:
    /// under the `viewport = content − applied_offset` mapping the
    /// [`FrozenLayout`] `*_cell_rect` accessors implement, a scrolled-axis band
    /// sits past the pinned prefix on the viewport, so its first visible
    /// content line is `offset + pinned_prefix_extent` (windowing off the bare
    /// `offset` would drop visible tracks at the bottom/right edge). Pinned
    /// axes window their prefix from content `0`, matching their zeroed
    /// translation.
    ///
    /// Because the frozen-row band's applied vertical offset is `0`, a pinned
    /// header cell keeps `origin.y == 0`
    /// ([`FrozenLayout::frozen_row_cell_rect`]) while a body cell is shifted by
    /// the scroll ([`FrozenLayout::body_cell_rect`]) — that `Rect.y` divergence
    /// is the load-bearing observable. See [`Frozen`] / [`FrozenLayout`].
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::Point;
    /// use openapp_geo::space::{Local, Rect as SpaceRect};
    /// type Rect = SpaceRect<Local>;
    /// use openapp_grid::engine::{AxisMetrics, Frozen, GridWindow};
    ///
    /// let rows = AxisMetrics::new(1000, 20.0);
    /// let cols = AxisMetrics::new(50, 80.0);
    /// let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    /// let offset = Point::new (  0.0,  210.0 ); // scrolled DOWN 210px
    ///
    /// let layout = GridWindow::compute_with_frozen(
    ///     &rows, &cols, viewport, offset, Frozen::new(1, 0));
    ///
    /// // The pinned header row ignores the scroll — its cell keeps viewport y == 0.
    /// assert_eq!(layout.frozen_row_cell_rect(&rows, &cols, 0, 0).origin.y, 0.0);
    /// // A body cell honors the scroll — its viewport y is shifted by the offset.
    /// assert_ne!(layout.body_cell_rect(&rows, &cols, 11, 0).origin.y, 0.0);
    /// ```
    #[must_use]
    pub fn compute_with_frozen<S>(
        rows: &AxisMetrics,
        cols: &AxisMetrics,
        viewport: SpaceRect<S>,
        offset: Point,
        frozen: Frozen,
    ) -> FrozenLayout {
        // Pinned-prefix extents. `offset_of(0) == 0`, so these are exactly the
        // summed sizes of the pinned rows / cols (the height/width of the frozen
        // bands on the viewport).
        let pinned_row_h = rows.offset_of(frozen.rows);
        let pinned_col_w = cols.offset_of(frozen.cols);

        // The body sub-viewport size (viewport minus the pinned bands), floored
        // at 0 so a viewport smaller than the pinned prefix never goes negative.
        let body_w = (viewport.size.width - pinned_col_w).max(0.0);
        let body_h = (viewport.size.height - pinned_row_h).max(0.0);

        // Per-quadrant applied scroll translation — the PINNED axis is forced to
        // `0`. This is the whole frozen-panes rule; reverting any of these
        // zeroings re-REDs the behavioral witness (AP#18).
        let corner_offset = Point::new(0.0, 0.0);
        let frozen_row_offset = Point::new(offset.x, 0.0);
        let frozen_col_offset = Point::new(0.0, offset.y);
        let body_offset = offset;

        // Per-quadrant viewports (only the SIZE is consulted by `compute`; the
        // origin is where the consumer paints the band).
        let corner_band = Rect::new(0.0, 0.0, pinned_col_w, pinned_row_h);
        let frozen_row_band = Rect::new(pinned_col_w, 0.0, body_w, pinned_row_h);
        let frozen_col_band = Rect::new(0.0, pinned_row_h, pinned_col_w, body_h);
        let body_band = Rect::new(pinned_col_w, pinned_row_h, body_w, body_h);

        // Per-quadrant WINDOW offsets — where each quadrant's visible CONTENT
        // starts. Distinct from the applied paint translations above: under the
        // `viewport = content − applied_offset` mapping the `*_cell_rect`
        // accessors implement, a SCROLLED-axis band sits PAST the pinned prefix
        // on the viewport, so its first visible content line is
        // `offset + pinned_prefix_extent` — windowing off the bare `offset`
        // would drop up to one pinned-band's worth of visible tracks at the
        // bottom/right edge (the far-edge coverage arms of the behavioral
        // witness pin this shift; AP#18). Each PINNED axis windows its prefix
        // from content `0`, matching its zeroed translation.
        let corner_window_offset = corner_offset;
        let frozen_row_window_offset = Point::new(offset.x + pinned_col_w, 0.0);
        let frozen_col_window_offset = Point::new(0.0, offset.y + pinned_row_h);
        let body_window_offset = Point::new(offset.x + pinned_col_w, offset.y + pinned_row_h);

        // The FOUR reuses of `compute`, each off its quadrant's window offset
        // (pinned axes from 0, scrolled axes shifted past the pinned prefix).
        let corner_win = Self::compute(rows, cols, corner_band, corner_window_offset);
        let frozen_row_win = Self::compute(rows, cols, frozen_row_band, frozen_row_window_offset);
        let frozen_col_win = Self::compute(rows, cols, frozen_col_band, frozen_col_window_offset);
        let body_win = Self::compute(rows, cols, body_band, body_window_offset);

        FrozenLayout {
            // Pinned axes are capped to the pinned prefix; body axes start past
            // it — so the four quadrants tile the index space without overlap.
            corner: VisibleGrid {
                rows: clamp_end(corner_win.rows, frozen.rows),
                cols: clamp_end(corner_win.cols, frozen.cols),
                pinned: None,
            },
            frozen_row: VisibleGrid {
                rows: clamp_end(frozen_row_win.rows, frozen.rows),
                cols: clamp_start(frozen_row_win.cols, frozen.cols),
                pinned: None,
            },
            frozen_col: VisibleGrid {
                rows: clamp_start(frozen_col_win.rows, frozen.rows),
                cols: clamp_end(frozen_col_win.cols, frozen.cols),
                pinned: None,
            },
            body: VisibleGrid {
                rows: clamp_start(body_win.rows, frozen.rows),
                cols: clamp_start(body_win.cols, frozen.cols),
                pinned: None,
            },
            corner_band,
            frozen_row_band,
            frozen_col_band,
            body_band,
            corner_offset,
            frozen_row_offset,
            frozen_col_offset,
            body_offset,
        }
    }

    /// The per-cell rectangle in UN-scrolled content space, assembled from
    /// `offset_of`/`extent_of` on each axis:
    /// `Rect::new(cols.offset_of(col), rows.offset_of(row), cols.extent_of(col),
    /// rows.extent_of(row))`.
    ///
    /// Content-space, NOT scroll-relative: the origin is the cell's absolute
    /// position within the grid content (e.g. `cell_rect(10, 0).origin.y ==
    /// 200.0` on a 20px row axis regardless of scroll). The consumer applies the
    /// scroll translation at paint time — the engine stays scroll-agnostic. This
    /// is the paint + hit-test + selection-fill geometry observable.
    #[must_use]
    pub fn cell_rect(&self, row: usize, col: usize) -> SpaceRect<Content> {
        SpaceRect::new(
            self.cols.offset_of(col),
            self.rows.offset_of(row),
            self.cols.extent_of(col),
            self.rows.extent_of(row),
        )
    }

    /// Resolve ANY cell coordinate to the merge it belongs to — a covered
    /// interior cell maps to the merge's top-left ANCHOR, the anchor maps to
    /// itself (idempotent), a non-merged cell maps to itself (identity).
    ///
    /// This is the merged-cell **hit-resolution + focus-routing** observable: a
    /// pointer or keyboard hit landing on any covered cell of a merged region
    /// behaves as a hit on the one logical (anchor) cell, so the resolved anchor
    /// is what feeds [`Selection2D`](crate::engine::Selection2D) (interior click
    /// → `resolve_span` → anchor → `Selection2D::click`).
    ///
    /// The merge records live as data on GR1's [`SparseGridModel`]; this method
    /// re-derives no merge storage — it consults
    /// [`SparseGridModel::span_at`], which returns the SAME
    /// [`Span`](openapp_model::Span) (carrying its top-left `anchor`) for an
    /// interior query as for the anchor query. `span_at` returning `None` means
    /// the cell is not part of any merge, so it resolves to itself.
    ///
    /// Cells are GR1's one [`CellAddr`] (`u32`); the axes index tracks in
    /// `usize`, converted where the window reads them.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_grid::engine::{AxisMetrics, GridWindow};
    /// use openapp_model::{CellAddr, CellRect, SparseGridModel};
    ///
    /// let model: SparseGridModel = SparseGridModel::new();
    /// model.merge(CellRect::new(2, 2, 3, 3)).unwrap();
    ///
    /// let rows = AxisMetrics::new(1000, 20.0);
    /// let cols = AxisMetrics::new(50, 20.0);
    /// let win = GridWindow::from_axes(&rows, &cols);
    ///
    /// // Any interior cell of the (2,2)..=(3,3) merge resolves to the anchor.
    /// assert_eq!(win.resolve_span(&model, CellAddr::new(3, 3)), CellAddr::new(2, 2));
    /// // The anchor resolves to itself.
    /// assert_eq!(win.resolve_span(&model, CellAddr::new(2, 2)), CellAddr::new(2, 2));
    /// // A non-merged cell resolves to itself.
    /// assert_eq!(win.resolve_span(&model, CellAddr::new(9, 9)), CellAddr::new(9, 9));
    /// ```
    #[must_use]
    pub fn resolve_span<C>(&self, model: &SparseGridModel<C>, cell: CellAddr) -> CellAddr {
        match model.span_at(cell) {
            Some(span) => span.anchor,
            None => cell,
        }
    }

    /// The merged **union rectangle** covering a whole spanned region — the
    /// paint + selection-fill + merged-`cell_rect` geometry. A merge is drawn
    /// and selected as ONE rectangle, NOT as N separate cells.
    ///
    /// The origin is the anchor's axis position ([`AxisMetrics::offset_of`]) and
    /// the size is the summed extents of the spanned tracks
    /// (`offset_of(anchor + span) - offset_of(anchor)`) — reusing the
    /// prefix-sum axes this window borrows; no axis geometry is re-derived. The
    /// span's true top-left `anchor` (from the consulted
    /// [`Span`](openapp_model::Span)) drives BOTH the origin and the extent, so
    /// passing any covered member cell yields the same union rect as passing the
    /// anchor.
    ///
    /// A non-merged cell degenerates to its single-cell
    /// [`cell_rect`](Self::cell_rect) (a `1 × 1` region).
    ///
    /// Note the divergence from [`cell_rect`](Self::cell_rect): for the
    /// `(2,2)..=(3,3)` merge on a 20px-uniform grid, `span_rect` is the
    /// `2 × 2`-track `Rect::new(40.0, 40.0, 40.0, 40.0)` — NOT the single 20×20
    /// `cell_rect(2, 2)`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::space::{Content, Rect};
    /// use openapp_grid::engine::{AxisMetrics, GridWindow};
    /// use openapp_model::{CellAddr, CellRect, SparseGridModel};
    ///
    /// let model: SparseGridModel = SparseGridModel::new();
    /// model.merge(CellRect::new(2, 2, 3, 3)).unwrap();
    ///
    /// let rows = AxisMetrics::new(1000, 20.0);
    /// let cols = AxisMetrics::new(50, 20.0);
    /// let win = GridWindow::from_axes(&rows, &cols);
    ///
    /// // The 2×2 union rect at (40, 40) — NOT a single 20×20 cell.
    /// assert_eq!(win.span_rect(&model, CellAddr::new(2, 2)), Rect::<Content>::new(40.0, 40.0, 40.0, 40.0));
    /// // A non-merged anchor degenerates to its single-cell rect.
    /// assert_eq!(win.span_rect(&model, CellAddr::new(9, 9)), win.cell_rect(9, 9));
    /// ```
    #[must_use]
    pub fn span_rect<C>(&self, model: &SparseGridModel<C>, anchor: CellAddr) -> SpaceRect<Content> {
        match model.span_at(anchor) {
            Some(span) => {
                // The span's OWN top-left anchor drives the geometry, so any
                // covered member cell yields the same union rect.
                let row = span.anchor.row as usize;
                let col = span.anchor.col as usize;
                let x = self.cols.offset_of(col);
                let y = self.rows.offset_of(row);
                // Summed extents of the spanned tracks =
                // `offset_of(anchor + span) - offset_of(anchor)`.
                let width = self.cols.offset_of(col + span.cols as usize) - x;
                let height = self.rows.offset_of(row + span.rows as usize) - y;
                SpaceRect::new(x, y, width, height)
            }
            // Non-merged anchor: the single-cell rect.
            None => self.cell_rect(anchor.row as usize, anchor.col as usize),
        }
    }
}

/// Window ONE axis: the half-open track range `[first, last + 1)` spanning the
/// viewport slice `[offset, offset + extent)`, clamped to the axis.
///
/// `first = index_at(offset)` and `last = index_at(offset + extent)` are both
/// O(log n) monotone descents that already clamp to `count - 1` on a non-empty
/// axis — so `last + 1 <= count` needs no further clamp there. The one case
/// `index_at` cannot self-clamp is an EMPTY axis: an axis with no content
/// (`total_extent() <= 0.0`, i.e. `count == 0`) has no track to resolve, so it
/// short-circuits to the empty range `0..0` (and `compute` never panics).
fn axis_window(axis: &AxisMetrics, offset: f32, extent: f32) -> Range<usize> {
    // An axis with zero total content (notably `count == 0`) has no visible
    // track. `index_at` would resolve to `0` on both ends and yield `0..1`, so
    // guard the empty range explicitly. `AxisMetrics` exposes no `count()`, and
    // an empty axis is exactly the zero-total-extent axis — a well-defined,
    // paint-nothing window.
    if axis.total_extent() <= 0.0 {
        return 0..0;
    }
    let first = axis.index_at(offset);
    // `index_at` clamps to `count - 1` on a non-empty axis, so `last + 1` is at
    // most `count` — the half-open exclusive end never exceeds the track count.
    let last = axis.index_at(offset + extent);
    first..last + 1
}

/// Restrict a windowed range to start no earlier than `floor` — the frozen
/// split uses this to push a scrolling (body) axis PAST the pinned prefix, so
/// the body quadrant never re-covers a pinned row/col. The end is kept `>=` the
/// new start so the range stays well-formed (never inverted).
fn clamp_start(r: Range<usize>, floor: usize) -> Range<usize> {
    let start = r.start.max(floor);
    start..r.end.max(start)
}

/// Restrict a windowed range to end no later than `cap` — the frozen split uses
/// this to cap a pinned axis at the pinned prefix (`0..frozen.rows` /
/// `0..frozen.cols`), so a frozen band never spills into the body. The start is
/// kept `<=` the new end so the range stays well-formed (never inverted).
fn clamp_end(r: Range<usize>, cap: usize) -> Range<usize> {
    let end = r.end.min(cap);
    r.start.min(end)..end
}
