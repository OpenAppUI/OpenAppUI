//! [`Grid`] — a CSS-grid container widget.
//!
//! A grid container in the connected solve — the grid analogue of
//! [`crate::Column`] / [`crate::Row`]. (The section below describes the
//! builder era.)
//! Children are placed into explicit `(column, row)` cells (optionally
//! spanning multiple tracks) and laid out by Taffy's grid engine.
//!
//! # Why this widget exists (Entry 14 — production reachability)
//!
//! `docs/architectural_debt.md` Entry 14 recorded that the
//! `LayoutCtx::grid()` builder primitive resolved a Taffy grid tree but
//! **discarded** each child's declared `(column, row)` and exposed no
//! per-child rects — and, critically, had **zero production consumers**
//! (the col/row placement primitive was dead). The flex sibling reaches
//! production through `Column`/`Row::__lay_out_children` →
//! `flex_helper::lay_out_flex_with_rects_runtime` →
//! `FlexBuilder::__compute_with_child_rects`. This widget closes the
//! grid half of that parity: `Grid::__lay_out_children` →
//! [`crate::grid_helper::lay_out_grid_with_rects_runtime`] →
//! `GridBuilder::__compute_with_child_rects`, so the placement primitive
//! is now genuinely exercised by a real laying-out widget — col/row are
//! applied as Taffy `grid_column`/`grid_row` placements and the per-child
//! rects flow back to the runtime, which places each child in its cell.
//!
//! # Children-storage
//!
//! Mirrors [`crate::Column`]: children are owned by the runtime
//! [`openapp_widget::WidgetArena`] and referenced by
//! [`openapp_widget::WidgetId`]. The builder retains an inline buffer of
//! `(Box<dyn Widget>, placement)` pairs at construction; when the Grid
//! is inserted into an arena via
//! [`openapp_widget::WidgetArena::insert_dyn`], the runtime's
//! `register_children` hook drains the buffer (children-first /
//! post-order) and records the resulting `WidgetId`s alongside their
//! cell placements in declaration order. After registration the inline
//! buffer is empty and [`openapp_widget::Widget::children`] populates
//! `out` with the registered ids — **in the same declaration order** the
//! placements use, so the runtime's positional `zip(child_ids,
//! child_rects)` lands each child in its declared cell.
use openapp_geo::finitize_length;
use openapp_geo::WidgetId;
use openapp_layout::GridTrack;
use openapp_style::Spacing;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

use openapp_widget::ChildList;
// A2-08 (audit 2026-09) — `use openapp_layout::LayoutCtxExt;` was removed
// with the dead `ctx.grid()` ephemeral-solve block it enabled (the
// connected tree's `GridContainer` contribution owns placement).

/// A child added to the grid and held as the dual-mode value-box
/// fallback: the boxed widget plus its declared cell anchor + spans. Held
/// only when no ambient build cx was live at construction (the cx-live path
/// inserts the child immediately and records it straight into `child_ids` +
/// `placements`); drained into the arena (and split into `child_ids` +
/// `placements`) by the retained [`Grid::register_children`] compat hook.
struct GridCell {
    column: usize,
    row: usize,
    col_span: usize,
    row_span: usize,
}

/// CSS-grid container. Places children into explicit `(column, row)`
/// cells over a set of column/row tracks.
///
/// All builder methods return `Self` by value. Define tracks with
/// [`Grid::columns`] / [`Grid::rows`], then add children with
/// [`Grid::child`] (auto-placed at column 0 of the next unused row), [`Grid::child_at`] (single cell), or
/// [`Grid::child_at_span`] (multi-track span).
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{Grid, container};
/// use openapp_layout::GridTrack;
///
/// let _g = Grid::new()
///     .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
///     .rows(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
///     .gap(8.0)
///     .child_at(0, 0, container())
///     .child_at(1, 1, container());
/// ```
pub struct Grid {
    align_items: Option<openapp_widget::SelfAlign>,
    sizing: openapp_widget::LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    children: ChildList,
    /// Post-registration arena ids in declaration order. Empty until
    /// `register_children` runs.

    /// Post-registration per-child placements in declaration order,
    /// parallel to `child_ids` (`placements[i]` is the cell for
    /// `child_ids[i]`).
    placements: Vec<GridCell>,
    /// Column track definitions.
    columns: Vec<GridTrack>,
    /// Row track definitions.
    rows: Vec<GridTrack>,
    /// Horizontal (inline / column-to-column) inter-cell gap, as declared —
    /// px or a spacing token. Set via [`Grid::column_gap`]; [`Grid::gap`] sets
    /// it AND `row_gap`.
    column_gap: Spacing,
    /// Vertical (block / row-to-row) inter-cell gap, as declared. Set via
    /// [`Grid::row_gap`]; [`Grid::gap`] sets it AND `column_gap`.
    row_gap: Spacing,
    /// `(column_gap, row_gap)` resolved against the covering cascade's spacing
    /// ramp by [`Widget::layout_style_resolved`] (read before the taffy
    /// contribution in the same reconcile pass), for the cascade-less
    /// contribution.
    resolved_gaps: std::cell::Cell<(f32, f32)>,
}

impl Grid {
    /// Empty grid. No tracks, no children, gap 0 on both axes.
    pub fn new() -> Self {
        Self {
            align_items: None,
            sizing: openapp_widget::LayoutStyle::default(),
            children: ChildList::new(),

            placements: Vec::new(),
            columns: Vec::new(),
            rows: Vec::new(),
            column_gap: Spacing::ZERO,
            row_gap: Spacing::ZERO,
            resolved_gaps: std::cell::Cell::new((0.0, 0.0)),
        }
    }

    /// Align every item's block axis unless that item declares its own alignment.
    pub fn align_items(mut self, align: openapp_widget::SelfAlign) -> Self {
        self.align_items = Some(align);
        self
    }

    /// Define the column tracks (left-to-right).
    pub fn columns(mut self, tracks: Vec<GridTrack>) -> Self {
        self.columns = tracks;
        self
    }

    /// Define the row tracks (top-to-bottom).
    pub fn rows(mut self, tracks: Vec<GridTrack>) -> Self {
        self.rows = tracks;
        self
    }

    /// Set the inter-cell gap on BOTH axes (the CSS `gap` shorthand).
    ///
    /// Last-writer-wins per axis: `.gap(x)` sets `column_gap` AND `row_gap` to
    /// `x`, so a later `.column_gap(y)` / `.row_gap(z)` overrides only that
    /// axis, and a `.gap(x)` written after a longhand overwrites both.
    ///
    /// Logical pixels (`.gap(8.0)`) or a spacing token (`.gap(SpacingStep::Md)`,
    /// `.gap(SpacingStep::Lg.half())`): a token follows the covering cascade's
    /// spacing ramp (the theme's, or a `with_theme` scope's) at layout; a px
    /// gap stays a px gap and does NOT scale with the ramp.
    ///
    /// **FIX (grid_gap-4)** — a px value is floored + finitized
    /// (`NaN`/`Inf`/negative → `0.0`, [`Spacing::resolve`]), matching the bridge's
    /// `GridBuilder::gap` FIX-3: a raw `-50` gap drives the next child's origin
    /// BACKWARD (overlap) and a `NaN`/`+Inf` gap makes it non-finite (both
    /// reach the connected solve, `WidgetBounds`, + paint).
    pub fn gap(mut self, gap: impl Into<Spacing>) -> Self {
        let gap = gap.into();
        self.column_gap = gap;
        self.row_gap = gap;
        self.resolve_gaps(&openapp_style::SpacingScale::baseline());
        self
    }

    /// Set ONLY the horizontal (inline / column-to-column) inter-cell gap (the
    /// CSS `column-gap` longhand). Leaves `row_gap` untouched.
    ///
    /// **FIX (grid_gap-4)** — a px value is finitized (`NaN`/`Inf`/negative →
    /// `0.0`), like [`Self::gap`]; a spacing token follows the ramp.
    pub fn column_gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.column_gap = gap.into();
        self.resolve_gaps(&openapp_style::SpacingScale::baseline());
        self
    }

    /// Set ONLY the vertical (block / row-to-row) inter-cell gap (the CSS
    /// `row-gap` longhand). Leaves `column_gap` untouched.
    ///
    /// **FIX (grid_gap-4)** — a px value is finitized (`NaN`/`Inf`/negative →
    /// `0.0`), like [`Self::gap`]; a spacing token follows the ramp.
    pub fn row_gap(mut self, gap: impl Into<Spacing>) -> Self {
        self.row_gap = gap.into();
        self.resolve_gaps(&openapp_style::SpacingScale::baseline());
        self
    }

    /// Resolve both declared gaps against `spacing` into [`Self::resolved_gaps`].
    fn resolve_gaps(&self, spacing: &openapp_style::SpacingScale) {
        self.resolved_gaps.set((
            self.column_gap.resolve(spacing),
            self.row_gap.resolve(spacing),
        ));
    }

    /// Append a child auto-placed at column 0 of the next unused row: the row
    /// after the lowest row any earlier child occupies (explicit placements
    /// and their row spans included), row 0 for the first child. One
    /// auto-placed child per row; use [`Self::child_at`] for explicit
    /// placement.
    ///
    /// The row is the same whether the child is inserted at construction or
    /// when the grid itself is inserted: it is computed from the placements
    /// declared so far.
    pub fn child(self, child: impl Widget + 'static) -> Self {
        let row = self
            .placements
            .iter()
            .map(|p| p.row + p.row_span.max(1))
            .max()
            .unwrap_or(0);
        self.adopt_or_defer(0, row, 1, 1, child.into_boxed_widget())
    }

    /// Append a child at an explicit single cell (`column`, `row`).
    ///
    /// The argument order is `child_at(column, row,
    /// child)` — the *widget* layer is column-first single-cell,
    /// consistent with the `GridBuilder` primitive's
    /// `child_at(id, column, row)`.
    pub fn child_at(self, column: usize, row: usize, child: impl Widget + 'static) -> Self {
        self.child_at_span(column, row, 1, 1, child)
    }

    /// Append a child spanning `col_span` columns × `row_span` rows,
    /// anchored at the top-left cell (`column`, `row`). The spanning
    /// entry point (the `col_range` capability, expressed
    /// column-first with explicit spans). A span of `0` is clamped to
    /// `1` by the builder.
    pub fn child_at_span(
        self,
        column: usize,
        row: usize,
        col_span: usize,
        row_span: usize,
        child: impl Widget + 'static,
    ) -> Self {
        self.adopt_or_defer(column, row, col_span, row_span, child.into_boxed_widget())
    }

    /// The shared dual-mode child-adoption boundary
    /// for every `Grid` builder (`child` / `child_at` / `child_at_span`),
    /// threading the child's declared `(column, row, col_span, row_span)`
    /// placement metadata unchanged.
    ///
    /// - **cx-live** — with a live ambient build cx the child is inserted
    ///   through the `insert_dyn` funnel AT CONSTRUCTION
    ///   ([`openapp_widget::ChildList::push`]); its minted id
    ///   is appended to `child_ids` and its placement recorded in the
    ///   parallel `placements` (`child_ids[i]` and `placements[i]` stay
    ///   aligned — the SAME invariant [`Self::register_children`] maintains).
    /// - **value-box fallback** — outside a session (or in-funnel, where the
    ///   published arena is already mutably borrowed) the child is retained as
    ///   an [`InlineGridChild`] value box, drained by the retained
    ///   `register_children` compat hook at the Grid's own insert.
    ///
    /// **Mode-stable ordering:** cx-live adoption is attempted
    /// ONLY while the pending `inline_children` buffer is empty; once a value
    /// box is pending, later children stay pending, so the cx-adopted ids
    /// always precede the drained ids and declaration order survives mixed
    /// modes (the drain appends its placements after the adopted ones).
    fn adopt_or_defer(
        mut self,
        column: usize,
        row: usize,
        col_span: usize,
        row_span: usize,
        child: Box<dyn Widget>,
    ) -> Self {
        self.children.push(child);
        self.placements.push(GridCell {
            column,
            row,
            col_span,
            row_span,
        });
        self
    }
}

impl Default for Grid {
    fn default() -> Self {
        Self::new()
    }
}

/// Shorthand free fn — equivalent to [`Grid::new`].
pub fn grid() -> Grid {
    Grid::new()
}

/// Map an `openapp_layout::GridTrack` to its
/// `openapp_widget`-local [`openapp_widget::GridTrackContribution`] mirror
/// for the `Grid::taffy_style_contribution` contribution. The mapping is a pure
/// re-expression (no track math): the reconciler turns each contribution
/// back into the SAME `taffy::TrackSizingFunction` the bridge's
/// `grid_track_to_taffy` builds, so the connected solve resolves tracks
/// byte-identically. `GridTrack` is `#[non_exhaustive]`; the catch-all
/// maps any future track kind to `Auto` (the safe content-sized default)
/// until it is wired — there is no such variant today
/// (the four below are exhaustive on this tree).
fn grid_track_to_contribution(t: &GridTrack) -> openapp_widget::GridTrackContribution {
    grid_track_to_contribution_bounded(t, 0)
}

/// Maximum `MinMax` nesting depth honored when building the connected-tree
/// grid contribution — the widget-ingestion twin of the bridge's
/// `GRID_MINMAX_MAX_DEPTH` and the shadow `shadow::GRID_MINMAX_MAX_DEPTH`.
/// Past this the over-deep remainder collapses to the unconstrained `Auto`
/// track, so the STORED contribution is always shallow (`<= 64`) and every
/// later compiler-derived recursive `Clone` / `Debug` / `Drop` on it — and
/// the shadow reconciler's `grid_track_to_minmax` map — stays bounded (a
/// pathologically-deep `MinMax(MinMax(...))` tower cannot stack-overflow).
const GRID_MINMAX_MAX_DEPTH: usize = openapp_geo::grid_limits::MINMAX_MAX_DEPTH;

/// Depth-tracked inner of [`grid_track_to_contribution`].
///
/// **FIX (grid_gap-3 / grid_gap-5).** Finitizes the `Px` / `Fr` track value
/// at ingestion and bounds the `MinMax` recursion to [`GRID_MINMAX_MAX_DEPTH`]
/// (collapsing any deeper remainder to `Auto`), so neither a non-finite track
/// value nor a deeply-nested `MinMax` tower can reach the connected solve raw.
fn grid_track_to_contribution_bounded(
    t: &GridTrack,
    depth: usize,
) -> openapp_widget::GridTrackContribution {
    use openapp_widget::GridTrackContribution as C;
    // The variant match lives in `openapp-layout` (the enum's home); a new
    // track kind is a new parameter here, not a silent `Auto`.
    openapp_layout::__private::lower_grid_track(
        t,
        |v| C::Px(finitize_length(v)),
        |v| C::Fr(finitize_length(v)),
        || C::Auto,
        |min, max| {
            if depth >= GRID_MINMAX_MAX_DEPTH {
                // Over-deep tower — collapse to the unconstrained Auto track
                // rather than descend (and clone) further (FIX: totality).
                return C::Auto;
            }
            C::MinMax(
                Box::new(grid_track_to_contribution_bounded(min, depth + 1)),
                Box::new(grid_track_to_contribution_bounded(max, depth + 1)),
            )
        },
    )
}

impl Renderable for Grid {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Structural container — children are painted by the runtime's
        // `paint_subtree` recursion via the arena traversal (mirrors
        // `Column::paint`). No own visuals.
        let _ = (ctx, bounds);
    }
}

impl openapp_widget::Sizable for Grid {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Grid {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Resolves spacing-token gaps against the covering cascade's ramp; the
    /// reconcile reads this before the contribution.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.resolve_gaps(&cascade.spacing);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Q39 Path B: registered ids in declaration order — the SAME
        // order `__lay_out_children`'s rects come back in, so the
        // runtime's positional `zip` lands each rect on its child.
        out.extend(self.children.ids().iter().copied());
    }

    fn type_name(&self) -> &'static str {
        "Grid"
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.children.realize(arena);
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // **Phase 4.15 (P4.15.8)** — the connected-tree style source for
        // a `Grid` container, the successor to the TRANSIENT per-pass
        // `GridBuilder` style (`layout_ctx.rs:739-769`, rebuilt + thrown
        // away each pass). The reconciler
        // (`openapp_widget::shadow::ShadowTree`) stamps this onto the
        // grid's PERSISTENT real-`WidgetId`-keyed shadow node:
        // `display: Grid` + the track templates + per-axis `column_gap` /
        // `row_gap` + `justify_content: Start`, with the per-child cell placements
        // (`placements`, real-id keyed) carried so the reconciler can
        // stamp each child's `grid_column` / `grid_row` — a grid child's
        // cell is owned HERE (the parent grid's `placements` vec), not by
        // the child widget (GAP §2). REUSES the existing track translation
        // semantics (no new track math): each `GridTrack` maps to the
        // `GridTrackContribution` mirror the reconciler turns back into the
        // SAME `taffy::TrackSizingFunction` the bridge's
        // `grid_track_to_taffy` builds. The bridge stays authoritative
        // this card; this contribution is the additive shadow-side source.
        Some(
            openapp_widget::TaffyStyleContribution::grid(
                self.columns
                    .iter()
                    .map(grid_track_to_contribution)
                    .collect(),
                self.rows.iter().map(grid_track_to_contribution).collect(),
            )
            .with_align_items(self.align_items)
            .with_gaps(self.resolved_gaps.get().0, self.resolved_gaps.get().1)
            .with_placements(
                self.placements
                    .iter()
                    .zip(self.children.ids())
                    .map(|(p, &id)| {
                        openapp_widget::GridChildPlacement::new(id, p.column, p.row)
                            .with_span(p.col_span, p.row_span)
                    })
                    .collect(),
            ),
        )
    }

    fn forget_child(&mut self, id: WidgetId) {
        if let Some(index) = self.children.forget(id) {
            self.placements.remove(index);
        }
    }

    // P4.15.14-a — `Grid::__lay_out_children` (the SA32 grid placement hook
    // the deleted old per-container driver called: it pre-measured each
    // child + drove `lay_out_grid_with_rects_runtime`) is RETIRED. Under the
    // connected tree the Grid contributes its tracks + per-child placements
    // via `taffy_style_contribution`'s `GridContainer`, the per-child intrinsic content
    // floor is sourced from each leaf's `measure_context` / `IntrinsicLeaf`
    // (`grid_child_content_floor`), and the single solve places each child in
    // its declared `(column, row)` cell.
}
