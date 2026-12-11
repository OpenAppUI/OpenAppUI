//! `Selection2D` — the pure Excel-grammar rect-union selection algebra (GR2).
//!
//! This is the grid engine's selection state machine: a PURE, widget-independent,
//! model-INDEPENDENT value type over [`CellAddr`] `{ row, col }` coordinates.
//! Its state is a `Vec<`[`CellRect`]`>` of disjoint rectangle unions plus an
//! `anchor`/`active` pair and an [`SelectionAxis`]. It carries the mouse + whole-axis
//! grammar — click / anchor-extend (shift-click) / ctrl-multi / whole-row /
//! whole-col / select-all — with a query surface (`contains`/`rects`/`bounding`
//! + a row-major TSV iterator for clipboard export).
//!
//! # The deliberate divergence from the 1D `Selection<I>`
//!
//! `openapp-model`'s [`Selection<I>`] is `BitSet`-backed, POSITION-indexed, and
//! SINGLE-AXIS: a whole-column selection over a million rows would demand a
//! million-bit set. `Selection2D` keeps that type's pure-value discipline (a
//! plain `Clone` value: no `Signal`, no `Change`, no subscription — the engine is
//! PULL) but replaces the dense bitset with 2D rect algebra.
//! A whole-column selection is ONE [`CellRect`] whose free axis is
//! OPEN (a `None` far edge), resolved in O(1) — never materialized.
//!
//! [`Selection<I>`]: https://docs.rs/openapp-model (openapp_model::selection::Selection)
//!
//! # Whole-axis representation
//!
//! `Selection2D` has no model, so it does NOT know the grid's true row/col count.
//! A whole-row/col/all selection stores a rect whose free-axis far edge is OPEN
//! (`None`), so
//! `contains` resolves any in-band coordinate as selected without a per-track
//! set: `select_col(4)` stores a single
//! `CellRect { r0: 0, c0: 4, r1: None, c1: Some(4) }` — the O(1) whole-column
//! proof, not a per-row materialization.
//!
//! [`CellRect`] and [`CellAddr`] are openapp-model's — the ONE cell rectangle
//! and the ONE cell address (`u32` lines; audit A36). A keyboard step
//! saturates at the `u32` edge on both sides ([`CellDirection::step`]).
//!
//! # Revert-replay (band-aid-immune gate)
//!
//! Each dry-run reverted ONE load-bearing line, ran
//! the behavioral witness arms, confirmed the targeted assert re-REDs, restored:
//!
//! - **REPLACE-vs-PUSH (arm a):** making [`extend_to`](Selection2D::extend_to)
//!   `push` a second rect instead of replacing the last — `self.rects.push(rect)`
//!   in place of `*last = rect` — makes `rects().len()` read 2 (not one
//!   `CellRect{2,3,5,6}`); the `anchor_extend_collapses_to_one_rect` arm re-REDs.
//!   Restored → GREEN.
//! - **PUSH-vs-REPLACE (arm b):** making [`add_disjoint`](Selection2D::add_disjoint)
//!   `clear()` before pushing makes `rects().len()` read 1 (not 2); the
//!   `ctrl_multi_pushes_disjoint_rect` arm re-REDs. Restored → GREEN.
//! - **Whole-axis materialization (arm c):** bounding [`select_col`](Selection2D::select_col)'s
//!   free band to a finite `r1` (e.g. `r1: Some(0)`) makes `contains((999_999, 4))`
//!   read false; the `whole_column_is_o1` arm re-REDs. Restored → GREEN.
//! - **Normalization:** dropping the `min`/`max` in `rect_from` (using
//!   `anchor`→`active` corners verbatim) makes an up/left `extend_to` produce an
//!   inverted (empty) rect; the `extend_to_normalizes_up_left` arm re-REDs.
//!   Restored → GREEN.
//! - **Whole-axis extend (F1):** making [`extend_col`](Selection2D::extend_col)
//!   emit a finite `r1` (e.g. `r1: Some(0)`) instead of an open edge collapses the
//!   band to a single row; the `extend_col_grows_whole_column_band` arm re-REDs
//!   (`contains((999_999, 3))` reads false). Dropping the `min`/`max` on the
//!   anchor column makes a leftward extend produce an inverted (empty) band; the
//!   `extend_col_normalizes_left` arm re-REDs. The row mirror is symmetric
//!   (`extend_row_grows_whole_row_band`). Restored → GREEN.
//! - **Keyboard collapse-vs-extend:** making
//!   [`move_active_to`](Selection2D::move_active_to)'s `extend == true` branch
//!   call `click` (collapse) instead of `extend_to` makes target (d) read
//!   `rects() == [CellRect{2,1,2,1}]` ≠ `[CellRect{1,1,2,1}]`; the
//!   `move_active_extend_grows_anchor_active_rect` arm re-REDs, and the inverse
//!   (`extend == false` calling `extend_to`) makes
//!   `move_active_collapse_moves_one_cell` read a 2-cell rect. Restored → GREEN.
//! - **Low-edge clamp:** replacing the `Up`/`Left`
//!   [`saturating_sub`](u32::saturating_sub) in
//!   [`CellDirection::step`] with a raw `- 1` underflow-panics
//!   at row/col 0; the `move_active_up_clamps_at_row_zero` /
//!   `move_active_left_clamps_at_col_zero` arms re-RED. Restored → GREEN.
//! - **CellDirection-keyed step:** hard-coding the `move_active` step to
//!   the row axis (`Down`) makes `move_active_right_grows_col_axis` read
//!   `{1,1,2,1}` ≠ `{1,1,1,2}`. Restored → GREEN. Because the source-presence
//!   witness is SHARED with the mouse selection, each keyboard dry-run re-REDs ONLY the two
//!   keyboard arms (`direction_enum_exists` /
//!   `selection2d_move_active_grows_or_collapses`) — the mouse/whole-axis
//!   arms stay GREEN, proving the keyboard arms are independently load-bearing.

use openapp_model::{CellAddr, CellRect};
#[path = "selection_index.rs"]
mod membership;

/// Is `cell` inside `rect`? An open far edge admits every line from its near
/// edge on.
#[inline]
fn covers(rect: &CellRect, cell: CellAddr) -> bool {
    rect.r0 <= cell.row
        && rect.r1.is_none_or(|r1| cell.row <= r1)
        && rect.c0 <= cell.col
        && rect.c1.is_none_or(|c1| cell.col <= c1)
}

/// Which axis a [`Selection2D`] last spanned — the header-highlight / clipboard
/// hint the mouse + whole-axis grammar records.
///
/// The membership answer lives entirely in the rect unions (via open edges),
/// so `SelectionAxis` is advisory metadata for consumers (e.g. "highlight the whole
/// column 4 header"), NOT a second source of truth for `contains`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionAxis {
    /// Ordinary cell/rect selection (click, extend, ctrl-multi).
    #[default]
    Cells,
    /// One or more whole rows are selected.
    Rows,
    /// One or more whole columns are selected.
    Cols,
    /// The whole grid is selected (select-all).
    All,
}

/// The four arrow directions of the cell cursor — the ONE navigation
/// vocabulary of the grid (audit A36): [`Selection2D::move_active`] steps the
/// selection's active corner with it, and the edit controller advances the live
/// cell with it after a commit (`Tab` is [`Right`](Self::Right), `Enter`
/// [`Down`](Self::Down)).
///
/// This is the grid cell-cursor axis, distinct from the reading direction
/// (`openapp::LayoutDirection`). The app builds it and the framework consumes
/// it, but the set is closed by nature (a 2-D cursor has four arrows), so it is
/// exhaustive and not a growable enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellDirection {
    /// One row up (toward row `0`; clamps there).
    Up,
    /// One row down (toward higher row indices; clamps at [`u32::MAX`]).
    Down,
    /// One column left (toward col `0`; clamps there).
    Left,
    /// One column right (toward higher col indices; clamps at [`u32::MAX`]).
    Right,
}

impl CellDirection {
    /// The address one step in this direction from `cell`, saturating at the
    /// `u32` grid edge (`0` on the low side, [`u32::MAX`] on the high side), so a
    /// step off either edge stays put instead of overflowing.
    pub fn step(self, cell: CellAddr) -> CellAddr {
        match self {
            CellDirection::Up => CellAddr::new(cell.row.saturating_sub(1), cell.col),
            CellDirection::Down => CellAddr::new(cell.row.saturating_add(1), cell.col),
            CellDirection::Left => CellAddr::new(cell.row, cell.col.saturating_sub(1)),
            CellDirection::Right => CellAddr::new(cell.row, cell.col.saturating_add(1)),
        }
    }
}

/// Build the NORMALIZED anchor→active rectangle (`r0 ≤ r1`, `c0 ≤ c1`) even when
/// the drag runs up/left.
#[inline]
fn rect_from(anchor: CellAddr, active: CellAddr) -> CellRect {
    CellRect::new(
        anchor.row.min(active.row),
        anchor.col.min(active.col),
        anchor.row.max(active.row),
        anchor.col.max(active.col),
    )
}

/// The pure Excel-grammar 2D selection state machine.
///
/// A plain `Clone` value type (no `Signal`, no `Change`, no subscription — PULL,
/// PULL). Its state is a `Vec<`[`CellRect`]`>` of disjoint unions plus an
/// `anchor`/`active` pair (the last-committed corner + the moving corner, for
/// anchor-extend) and an [`SelectionAxis`]. Cross-view sync is the caller's job (wrap
/// it in a `Signal<Selection2D>`); `#[derive(Clone)]` is what that requires.
///
/// # Grammar
///
/// - [`click`](Self::click) REPLACES with a 1-cell rect (bare click).
/// - [`extend_to`](Self::extend_to) REPLACES the last rect with the anchor→cell
///   rectangle (shift-click / drag).
/// - [`add_disjoint`](Self::add_disjoint) PUSHES a fresh disjoint 1-cell rect
///   (ctrl-click); the anchor moves.
/// - [`select_row`](Self::select_row) / [`select_col`](Self::select_col) PUSH one
///   O(1) whole-axis rect.
/// - [`select_all`](Self::select_all) enters [`SelectionAxis::All`] with one
///   whole-grid rect.
///
/// # Queries
///
/// - [`contains`](Self::contains) — O(rects) membership over the unions.
/// - [`rects`](Self::rects) — the real selection-set observable.
/// - [`bounding`](Self::bounding) — the covering rect of all unions.
/// - [`iter_tsv`](Self::iter_tsv) — row-major cell order for TSV clipboard export.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection2D {
    /// The disjoint rect unions that make up the selection.
    rects: Vec<CellRect>,
    /// The last-committed corner — the fixed end of an anchor-extend.
    anchor: CellAddr,
    /// The moving corner — the end `extend_to` drags.
    active: CellAddr,
    /// Which axis the selection last spanned (advisory; see [`SelectionAxis`]).
    mode: SelectionAxis,
    membership: membership::Cache,
}

// Field-wise `MemoEq` — the TOTAL equality `openapp_signals::derived` memoizes
// on. `derived(move || sheet.selection())` is the single most natural reactive
// read in a grid app ("how many cells are selected", "is the active cell in a
// frozen band"), and the orphan rule means an application cannot declare this
// impl for itself — so the crate that owns the type declares it.
//
// Written HERE rather than in `crate::memo_eq_impls` because the fields are
// private to this module. `Selection2D` is float-free, so `reflexive_eq!` would
// also serve today; the field-wise form is chosen because its exhaustive
// destructuring turns a future float-bearing field into a compile error rather
// than a silently irreflexive memo. Pinned from `memo_eq_impls`'s tests.
openapp_geo::memo_eq_fields!(Selection2D {
    rects,
    anchor,
    active,
    mode,
    membership
});

impl Selection2D {
    /// Bare click: REPLACE the whole selection with a single 1-cell rect and set
    /// both `anchor` and `active` to `cell` (mode → [`SelectionAxis::Cells`]).
    pub fn click(&mut self, cell: CellAddr) {
        self.membership.invalidate();
        self.rects.clear();
        self.rects.push(CellRect::cell(cell.row, cell.col));
        self.anchor = cell;
        self.active = cell;
        self.mode = SelectionAxis::Cells;
    }

    /// Shift-click / drag: move `active` to `cell` and REPLACE the last rect with
    /// the NORMALIZED anchor→active rectangle (`r0 ≤ r1`, `c0 ≤ c1`, even when the
    /// drag runs up/left). Does NOT push — anchor-extend keeps one rect.
    ///
    /// With no prior [`click`](Self::click) (empty state), the anchor→active rect
    /// is pushed (the anchor is the default `(0, 0)`).
    pub fn extend_to(&mut self, cell: CellAddr) {
        self.membership.invalidate();
        self.active = cell;
        self.mode = SelectionAxis::Cells;
        let rect = rect_from(self.anchor, cell);
        if let Some(last) = self.rects.last_mut() {
            *last = rect;
        } else {
            self.rects.push(rect);
        }
    }

    /// Ctrl-click: PUSH a fresh disjoint 1-cell rect (does NOT replace) and move
    /// `anchor`/`active` to `cell` so a following [`extend_to`](Self::extend_to)
    /// grows the new rect (mode → [`SelectionAxis::Cells`]).
    pub fn add_disjoint(&mut self, cell: CellAddr) {
        self.membership.invalidate();
        self.rects.push(CellRect::cell(cell.row, cell.col));
        self.anchor = cell;
        self.active = cell;
        self.mode = SelectionAxis::Cells;
    }

    /// Whole-row select: PUSH one O(1) axis-spanning rect — `row` × every column
    /// (`c1: None`, an open edge) — NOT a per-column bitset (mode →
    /// [`SelectionAxis::Rows`]).
    pub fn select_row(&mut self, row: u32) {
        self.membership.invalidate();
        self.rects.push(CellRect {
            r0: row,
            c0: 0,
            r1: Some(row),
            c1: None,
        });
        self.anchor = CellAddr { row, col: 0 };
        self.active = self.anchor;
        self.mode = SelectionAxis::Rows;
    }

    /// Whole-column select: PUSH one O(1) axis-spanning rect — every row
    /// (`r1: None`, an open edge) × `col` — NOT a per-row bitset (mode →
    /// [`SelectionAxis::Cols`]).
    pub fn select_col(&mut self, col: u32) {
        self.membership.invalidate();
        self.rects.push(CellRect {
            r0: 0,
            c0: col,
            r1: None,
            c1: Some(col),
        });
        self.anchor = CellAddr { row: 0, col };
        self.active = self.anchor;
        self.mode = SelectionAxis::Cols;
    }

    /// Shift-click on a COLUMN header: extend the whole-column selection to a
    /// whole-column BAND spanning `anchor.col ..= col` (every row via an open
    /// `r1`), keeping [`SelectionAxis::Cols`]. REPLACES the last rect (the
    /// column mirror of [`extend_to`](Self::extend_to)'s replace-last discipline)
    /// so a shift-click GROWS the band rather than pushing a second rect; `active`
    /// moves to `{ row: 0, col }`, the anchor stays fixed.
    ///
    /// Unlike a bare [`extend_to`](Self::extend_to) — which would replace the
    /// whole-column rect with a single-ROW anchor→active cell rect and DESTROY the
    /// whole-axis nature — this preserves the whole-column span [`select_col`](crate::engine::selection::Selection2D::select_col)
    /// established. With no prior rect (empty state) the band is pushed.
    pub fn extend_col(&mut self, col: u32) {
        self.membership.invalidate();
        self.active = CellAddr { row: 0, col };
        self.mode = SelectionAxis::Cols;
        let rect = CellRect {
            r0: 0,
            c0: self.anchor.col.min(col),
            r1: None,
            c1: Some(self.anchor.col.max(col)),
        };
        if let Some(last) = self.rects.last_mut() {
            *last = rect;
        } else {
            self.rects.push(rect);
        }
    }

    /// Shift-click on a ROW header: the row-axis MIRROR of
    /// [`extend_col`](Self::extend_col) — extend the whole-row selection to a
    /// whole-row BAND spanning `anchor.row ..= row` (every column via an open
    /// `c1`), keeping [`SelectionAxis::Rows`]. REPLACES the last rect;
    /// `active` moves to `{ row, col: 0 }`, the anchor stays fixed. Preserves the
    /// whole-row span [`select_row`](crate::engine::selection::Selection2D::select_row) established (a bare [`extend_to`](crate::engine::selection::Selection2D::extend_to) would
    /// collapse it to a single-COLUMN cell rect).
    pub fn extend_row(&mut self, row: u32) {
        self.membership.invalidate();
        self.active = CellAddr { row, col: 0 };
        self.mode = SelectionAxis::Rows;
        let rect = CellRect {
            r0: self.anchor.row.min(row),
            c0: 0,
            r1: Some(self.anchor.row.max(row)),
            c1: None,
        };
        if let Some(last) = self.rects.last_mut() {
            *last = rect;
        } else {
            self.rects.push(rect);
        }
    }

    /// Select-all: REPLACE with one whole-grid rect (both far edges open) and
    /// enter [`SelectionAxis::All`], all in O(1).
    pub fn select_all(&mut self) {
        self.membership.invalidate();
        self.rects.clear();
        self.rects.push(CellRect {
            r0: 0,
            c0: 0,
            r1: None,
            c1: None,
        });
        self.anchor = CellAddr::default();
        self.active = CellAddr::default();
        self.mode = SelectionAxis::All;
    }

    /// O(rects) membership: is `cell` in ANY of the rect unions? A whole-axis rect
    /// resolves any in-band coordinate (`contains((999_999, 4))` is true after
    /// `select_col(4)` with no per-row set).
    pub fn contains(&self, cell: CellAddr) -> bool {
        self.membership.contains(&self.rects, cell)
    }

    /// The real selection-set observable: the disjoint rect unions.
    pub fn rects(&self) -> &[CellRect] {
        &self.rects
    }

    /// The covering bounding rect of ALL unions (clipboard extent /
    /// scroll-into-view), or `None` for an empty selection (never a
    /// degenerate `{0,0,0,0}` indistinguishable from cell `(0, 0)`).
    ///
    /// An open far edge propagates into the bound (the bound of a whole-column
    /// selection is itself open on that axis).
    pub fn bounding(&self) -> Option<CellRect> {
        let mut it = self.rects.iter();
        let first = *it.next()?;
        Some(it.fold(first, |acc, r| acc.union(r)))
    }

    /// Row-major (TSV) order over the selected cells, for clipboard export.
    ///
    /// Yields each selected cell once, sorted by `(row, col)`, so a `click((1,1));
    /// extend_to((2,2))` block exports `(1,1),(1,2),(2,1),(2,2)`. Disjoint rects
    /// are merged into one row-major stream (deduplicated on overlap).
    ///
    /// Traversal is lazy, using O(rectangles) storage regardless of selected area.
    ///
    /// Whole-axis rects (an open far edge) are SKIPPED: they cannot be
    /// materialized without the grid's true track count, which this pure algebra
    /// does not carry — the consumer clamps a whole-axis selection to the model's
    /// row/col count before TSV export.
    pub fn iter_tsv(&self) -> impl Iterator<Item = CellAddr> + use<> {
        // One cursor per finite rectangle: merging their sorted streams costs
        // O(rectangles) storage even for a selection covering the entire u32 grid.
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let mut cursors: BinaryHeap<_> = self
            .rects
            .iter()
            .filter_map(|r| {
                let (Some(r1), Some(c1)) = (r.r1, r.c1) else {
                    return None;
                };
                (r.r0 <= r1 && r.c0 <= c1).then_some(Reverse((r.r0, r.c0, r1, c1, r.c0)))
            })
            .collect();
        let mut previous = None;
        std::iter::from_fn(move || {
            while let Some(Reverse((row, col, r1, c1, c0))) = cursors.pop() {
                if col < c1 {
                    cursors.push(Reverse((row, col + 1, r1, c1, c0)));
                } else if row < r1 {
                    cursors.push(Reverse((row + 1, c0, r1, c1, c0)));
                }
                if previous != Some((row, col)) {
                    previous = Some((row, col));
                    return Some(CellAddr { row, col });
                }
            }
            None
        })
    }

    /// The last-spanned axis mode (advisory metadata for header-highlight /
    /// clipboard hints; membership always resolves from [`rects`](Self::rects)).
    pub fn mode(&self) -> SelectionAxis {
        self.mode
    }

    /// The fixed end of an anchor-extend (the last-committed corner).
    pub fn anchor(&self) -> CellAddr {
        self.anchor
    }

    /// The moving end of an anchor-extend (the corner `extend_to` drags).
    pub fn active(&self) -> CellAddr {
        self.active
    }

    /// Grow finite intersecting pieces to include a complete merged or generated block.
    /// Whole-axis selections retain their open edges and their axis mode.
    pub fn include_intersecting_rect(&mut self, block: CellRect) -> bool {
        let (Some(r1), Some(c1)) = (block.r1, block.c1) else {
            return false;
        };
        if block.r0 > r1 || block.c0 > c1 {
            return false;
        }
        let mut changed = false;
        for rect in &mut self.rects {
            let (Some(rr1), Some(cc1)) = (rect.r1, rect.c1) else {
                continue;
            };
            if rect.r0 > r1 || rr1 < block.r0 || rect.c0 > c1 || cc1 < block.c0 {
                continue;
            }
            let next = rect.union(&block);
            if *rect != next {
                *rect = next;
                changed = true;
            }
        }
        if changed {
            self.membership.invalidate();
            let mut seen = std::collections::BTreeSet::new();
            self.rects.reverse();
            self.rects.retain(|r| seen.insert((r.r0, r.c0, r.r1, r.c1)));
            self.rects.reverse();
        }
        changed
    }

    /// Move the active cell within the existing union without changing its anchor.
    pub fn set_active_cell(&mut self, cell: CellAddr) -> bool {
        if !self.contains(cell) {
            return false;
        }
        self.active = cell;
        true
    }

    /// Keyboard arrow move — the Excel cell-cursor grammar. Steps `active` one
    /// track in `dir` ([`CellDirection::step`]: `Up`/`Left` clamp at row/col `0`,
    /// `Down`/`Right` at the `u32` edge), then
    /// applies the collapse-vs-extend rule via
    /// [`move_active_to`](Self::move_active_to):
    ///
    /// - `extend == false` — **collapse-then-move**: the selection becomes a
    ///   single 1-cell rect at the moved cell and `anchor` follows `active`.
    /// - `extend == true` — **anchor-extend**: `anchor` stays fixed, `active`
    ///   advances, and the LAST rect is re-derived as the normalized
    ///   `anchor→active` rectangle — it GROWS, or SHRINKS back toward the anchor
    ///   as `active` retreats (the rect is re-derived each move, not monotonically
    ///   grown). It reuses the exact `rect_from` normalization
    ///   [`extend_to`](Self::extend_to) uses, so a shift-arrow and a shift-drag
    ///   converge on one rect shape.
    pub fn move_active(&mut self, dir: CellDirection, extend: bool) {
        self.membership.invalidate();
        self.move_active_to(dir.step(self.active), extend);
    }

    /// Bound-aware jump companion — the Home / End / Ctrl-jump codepath over the
    /// SAME collapse-vs-extend grammar as [`move_active`](Self::move_active).
    ///
    /// `Selection2D` is model-independent and does not know the axis count,
    /// so the caller resolves the target `CellAddr` and feeds it here: Home →
    /// `{ row: active.row, col: 0 }`, Ctrl-Home → `{ 0, 0 }` (the low edges are a
    /// constant `0`); End / Ctrl-End → the model-supplied last col / last cell
    /// (the high edge the pure algebra cannot bound itself). The move then obeys
    /// the identical rule:
    ///
    /// - `extend == false` — collapse to a single 1-cell rect at `target`
    ///   (`anchor` follows, via [`click`](Self::click)).
    /// - `extend == true` — keep `anchor`, set `active = target`, and re-derive
    ///   the last rect as the normalized `anchor→target` rectangle (via
    ///   [`extend_to`](Self::extend_to)).
    ///
    /// It introduces no new normalization — it routes through the proven mouse
    /// grammar, so a keyboard jump and a mouse click/drag stay in lockstep.
    pub fn move_active_to(&mut self, target: CellAddr, extend: bool) {
        self.membership.invalidate();
        if extend {
            self.extend_to(target);
        } else {
            self.click(target);
        }
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Behavioral acceptance — the band-aid-immune value gate (model-INDEPENDENT:
// each test constructs a Selection2D directly and asserts real &[CellRect]/bool
// observables, no model, no widget, no painting).
// ════════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;

    // (a) ANCHOR-EXTEND collapses to ONE normalized rect.
    #[test]
    fn anchor_extend_collapses_to_one_rect() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 2, col: 3 });
        sel.extend_to(CellAddr { row: 5, col: 6 });
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 2,
                c0: 3,
                r1: Some(5),
                c1: Some(6)
            }],
            "extend_to REPLACES the 1-cell rect with the anchor→active rectangle \
             (one rect, not two)"
        );
    }

    // (a-edge) extend_to running UP/LEFT still normalizes to the same rect.
    #[test]
    fn extend_to_normalizes_up_left() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 5, col: 6 });
        sel.extend_to(CellAddr { row: 2, col: 3 });
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 2,
                c0: 3,
                r1: Some(5),
                c1: Some(6)
            }],
            "an up/left drag normalizes (r0≤r1, c0≤c1) to the same rectangle"
        );
    }

    // (b) CTRL-MULTI pushes a DISJOINT rect; anchor moves.
    #[test]
    fn ctrl_multi_pushes_disjoint_rect() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 2, col: 3 });
        sel.extend_to(CellAddr { row: 5, col: 6 });
        sel.add_disjoint(CellAddr { row: 0, col: 0 });
        assert_eq!(
            sel.rects().len(),
            2,
            "add_disjoint PUSHES (does not replace)"
        );
        assert!(sel.contains(CellAddr { row: 0, col: 0 }));
        assert!(sel.contains(CellAddr { row: 4, col: 5 }));
        assert_eq!(
            sel.anchor(),
            CellAddr { row: 0, col: 0 },
            "anchor moved to the new rect"
        );
    }

    // (b-edge) bounding() over the two disjoint rects covers both.
    #[test]
    fn bounding_covers_disjoint_rects() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 2, col: 3 });
        sel.extend_to(CellAddr { row: 5, col: 6 });
        sel.add_disjoint(CellAddr { row: 0, col: 0 });
        assert_eq!(
            sel.bounding(),
            Some(CellRect {
                r0: 0,
                c0: 0,
                r1: Some(5),
                c1: Some(6)
            })
        );
    }

    // (c) WHOLE-COLUMN is O(1), NOT a million-bit set.
    #[test]
    fn whole_column_is_o1() {
        let mut col = Selection2D::default();
        col.select_col(4); // on a logical 1_000_000-row grid — no count, no alloc.
        assert_eq!(col.rects().len(), 1, "one axis-spanning rect");
        assert!(
            col.contains(CellAddr {
                row: 999_999,
                col: 4
            }),
            "any row in the band"
        );
        assert!(
            !col.contains(CellAddr {
                row: 999_999,
                col: 5
            }),
            "outside the col band"
        );
        assert_eq!(col.mode(), SelectionAxis::Cols);
    }

    // (c-edge) WHOLE-ROW spans every column, one row band.
    #[test]
    fn whole_row_spans_every_col() {
        let mut sel = Selection2D::default();
        sel.select_row(7);
        assert_eq!(sel.rects().len(), 1);
        assert!(
            sel.contains(CellAddr {
                row: 7,
                col: 999_999
            }),
            "any col in row 7"
        );
        assert!(
            !sel.contains(CellAddr { row: 8, col: 0 }),
            "outside the row band"
        );
        assert_eq!(sel.mode(), SelectionAxis::Rows);
    }

    // (c-extend) whole-COLUMN band: select_col then extend_col grows a
    // multi-column whole-axis band, ONE rect, whole-axis on rows preserved.
    #[test]
    fn extend_col_grows_whole_column_band() {
        let mut sel = Selection2D::default();
        sel.select_col(2);
        sel.extend_col(4);
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 0,
                c0: 2,
                r1: None,
                c1: Some(4)
            }],
            "extend_col REPLACES with the whole-column band [2,4] (one rect, \
             whole-axis on rows preserved — NOT a single-row extend_to)"
        );
        assert!(sel.contains(CellAddr {
            row: 999_999,
            col: 3
        }));
        assert!(!sel.contains(CellAddr { row: 0, col: 5 }));
        assert_eq!(sel.mode(), SelectionAxis::Cols);
        assert_eq!(sel.anchor(), CellAddr { row: 0, col: 2 }, "anchor held");
        assert_eq!(sel.active(), CellAddr { row: 0, col: 4 }, "active advanced");
    }

    // (c-extend-edge) extend_col LEFT of the anchor normalizes the band.
    #[test]
    fn extend_col_normalizes_left() {
        let mut sel = Selection2D::default();
        sel.select_col(5);
        sel.extend_col(2);
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 0,
                c0: 2,
                r1: None,
                c1: Some(5)
            }],
            "a leftward whole-column extend normalizes (c0 ≤ c1)"
        );
    }

    // (c-extend) whole-ROW band mirror.
    #[test]
    fn extend_row_grows_whole_row_band() {
        let mut sel = Selection2D::default();
        sel.select_row(2);
        sel.extend_row(5);
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 2,
                c0: 0,
                r1: Some(5),
                c1: None
            }],
            "extend_row REPLACES with the whole-row band [2,5] (whole-axis on cols \
             preserved)"
        );
        assert!(sel.contains(CellAddr {
            row: 3,
            col: 999_999
        }));
        assert!(!sel.contains(CellAddr { row: 6, col: 0 }));
        assert_eq!(sel.mode(), SelectionAxis::Rows);
    }

    // (c-edge) select_all covers every cell in one rect.
    #[test]
    fn select_all_covers_everything() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 3, col: 3 });
        sel.select_all();
        assert_eq!(sel.rects().len(), 1);
        assert!(sel.contains(CellAddr {
            row: 999_999,
            col: 999_999
        }));
        assert_eq!(sel.mode(), SelectionAxis::All);
    }

    // click REPLACES with a single 1-cell rect.
    #[test]
    fn click_replaces_with_one_cell() {
        let mut sel = Selection2D::default();
        sel.add_disjoint(CellAddr { row: 1, col: 1 });
        sel.add_disjoint(CellAddr { row: 2, col: 2 });
        sel.click(CellAddr { row: 9, col: 9 });
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 9,
                c0: 9,
                r1: Some(9),
                c1: Some(9)
            }],
            "click clears prior rects"
        );
    }

    // TSV iterator yields row-major order.
    #[test]
    fn tsv_iterator_is_row_major() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 1, col: 1 });
        sel.extend_to(CellAddr { row: 2, col: 2 });
        let cells: Vec<CellAddr> = sel.iter_tsv().collect();
        assert_eq!(
            cells,
            vec![
                CellAddr { row: 1, col: 1 },
                CellAddr { row: 1, col: 2 },
                CellAddr { row: 2, col: 1 },
                CellAddr { row: 2, col: 2 },
            ]
        );
    }

    // TSV iterator skips unbounded whole-axis rects (no model count to clamp to).
    #[test]
    fn tsv_iterator_skips_whole_axis() {
        let mut sel = Selection2D::default();
        sel.select_col(4);
        assert_eq!(
            sel.iter_tsv().count(),
            0,
            "a whole-column rect is not materialized"
        );
    }

    // bounding() over an empty selection is None (w7-11: was a degenerate
    // origin rect indistinguishable from cell (0, 0)).
    #[test]
    fn bounding_empty_is_origin() {
        let sel = Selection2D::default();
        assert_eq!(sel.bounding(), None);
    }

    // ── Keyboard grammar (p7-7-14) ──────────────────────────────────────────

    // (d) EXTEND grows the anchor→active rect (the pinned keyboard target).
    #[test]
    fn move_active_extend_grows_anchor_active_rect() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 1, col: 1 });
        sel.move_active(CellDirection::Down, true); // extend=true
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 1,
                c0: 1,
                r1: Some(2),
                c1: Some(1)
            }],
            "extend=true keeps the anchor at (1,1), advances active to (2,1), and \
             re-derives the anchor→active rect (GROWS, not collapse-then-move)"
        );
        assert!(sel.contains(CellAddr { row: 2, col: 1 }));
        assert_eq!(sel.anchor(), CellAddr { row: 1, col: 1 }, "anchor held");
        assert_eq!(sel.active(), CellAddr { row: 2, col: 1 }, "active advanced");
    }

    // COLLAPSE-then-move (extend=false) does NOT grow — one 1-cell rect at the
    // moved active, anchor follows.
    #[test]
    fn move_active_collapse_moves_one_cell() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 1, col: 1 });
        sel.move_active(CellDirection::Down, false); // extend=false
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 2,
                c0: 1,
                r1: Some(2),
                c1: Some(1)
            }],
            "extend=false collapses to ONE 1-cell rect at the moved active"
        );
        assert_eq!(
            sel.anchor(),
            CellAddr { row: 2, col: 1 },
            "anchor follows active on a collapse-move"
        );
    }

    // Low-edge clamp (row axis): Up at row 0 saturates — no underflow / wrap.
    #[test]
    fn move_active_up_clamps_at_row_zero() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 0, col: 0 });
        sel.move_active(CellDirection::Up, true);
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 0,
                c0: 0,
                r1: Some(0),
                c1: Some(0)
            }],
            "saturating_sub keeps active at row 0 — no underflow to usize::MAX"
        );
        assert_eq!(sel.active(), CellAddr { row: 0, col: 0 });
    }

    // Low-edge clamp (col axis): Left at col 0 saturates too.
    #[test]
    fn move_active_left_clamps_at_col_zero() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 3, col: 0 });
        sel.move_active(CellDirection::Left, true);
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 3,
                c0: 0,
                r1: Some(3),
                c1: Some(0)
            }],
            "col 0 is the low edge — Left saturates, no underflow"
        );
    }

    // CellDirection independence: Right steps the COL axis, not a Down-hardcoded row.
    #[test]
    fn move_active_right_grows_col_axis() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 1, col: 1 });
        sel.move_active(CellDirection::Right, true);
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 1,
                c0: 1,
                r1: Some(1),
                c1: Some(2)
            }],
            "Right advances the col axis — proving the step is direction-keyed, \
             not hard-coded to Down"
        );
    }

    // Extend-then-shrink: active retreats toward the anchor, rect re-derived each
    // move (NOT monotonically grown).
    #[test]
    fn move_active_extend_then_shrink() {
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 1, col: 1 });
        sel.move_active(CellDirection::Down, true); // → {1,1,2,1}
        sel.move_active(CellDirection::Down, true); // → {1,1,3,1}
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 1,
                c0: 1,
                r1: Some(3),
                c1: Some(1)
            }]
        );
        sel.move_active(CellDirection::Up, true); // active retreats → {1,1,2,1}
        assert_eq!(
            sel.rects(),
            &[CellRect {
                r0: 1,
                c0: 1,
                r1: Some(2),
                c1: Some(1)
            }],
            "the rect is re-derived from anchor→active each move, so it SHRINKS \
             when active retreats — not monotonic"
        );
    }

    // Home jump (caller-resolved col-0 target) under both extend values.
    #[test]
    fn move_active_to_home_jump() {
        // extend=false: collapse to (3, 0).
        let mut collapse = Selection2D::default();
        collapse.click(CellAddr { row: 3, col: 3 });
        collapse.move_active_to(CellAddr { row: 3, col: 0 }, false); // Home
        assert_eq!(
            collapse.rects(),
            &[CellRect {
                r0: 3,
                c0: 0,
                r1: Some(3),
                c1: Some(0)
            }],
            "Home collapse → one 1-cell rect at col 0 of the active row"
        );
        // extend=true: grow from anchor (3,3) leftward to col 0 → {3,0,3,3}.
        let mut extend = Selection2D::default();
        extend.click(CellAddr { row: 3, col: 3 });
        extend.move_active_to(CellAddr { row: 3, col: 0 }, true);
        assert_eq!(
            extend.rects(),
            &[CellRect {
                r0: 3,
                c0: 0,
                r1: Some(3),
                c1: Some(3)
            }],
            "Home extend normalizes the leftward anchor→active span"
        );
    }

    // Ctrl-Home jumps to (0,0); End / Ctrl-End to the caller-supplied last cell.
    #[test]
    fn move_active_to_ctrl_jump() {
        // Ctrl-Home extend from (3,3) → whole block back to the origin.
        let mut home = Selection2D::default();
        home.click(CellAddr { row: 3, col: 3 });
        home.move_active_to(CellAddr { row: 0, col: 0 }, true); // Ctrl-Home
        assert_eq!(
            home.rects(),
            &[CellRect {
                r0: 0,
                c0: 0,
                r1: Some(3),
                c1: Some(3)
            }]
        );
        // Ctrl-End extend to a caller-supplied last cell (e.g. (9,9)).
        let mut end = Selection2D::default();
        end.click(CellAddr { row: 3, col: 3 });
        end.move_active_to(CellAddr { row: 9, col: 9 }, true); // Ctrl-End
        assert_eq!(
            end.rects(),
            &[CellRect {
                r0: 3,
                c0: 3,
                r1: Some(9),
                c1: Some(9)
            }]
        );
    }
}

impl Selection2D {
    /// Map selected original axes through finite complete permutations
    /// (`order[new]=old`), preserving anchor, active corner, mode and unions.
    /// Open suffixes remain open; discontiguous images become rect unions.
    /// Invalid bijections refuse without changing this selection.
    pub fn permuted(&self, rows: &[u32], cols: &[u32]) -> Option<Self> {
        fn inverse(order: &[u32]) -> Option<Vec<u32>> {
            let mut result = vec![u32::MAX; order.len()];
            for (new, &old) in order.iter().enumerate() {
                let slot = result.get_mut(old as usize)?;
                if *slot != u32::MAX {
                    return None;
                }
                *slot = new as u32;
            }
            Some(result)
        }
        fn axis(lo: u32, hi: Option<u32>, map: &[u32]) -> Vec<(u32, Option<u32>)> {
            let n = map.len() as u32;
            let mut points: Vec<_> = (lo..hi.map_or(n, |v| v.saturating_add(1)).min(n))
                .map(|i| map[i as usize])
                .collect();
            points.sort_unstable();
            let mut out: Vec<(u32, Option<u32>)> = Vec::new();
            for p in points {
                if let Some((_, Some(end))) = out.last_mut()
                    && end.checked_add(1) == Some(p)
                {
                    *end = p;
                } else {
                    out.push((p, Some(p)));
                }
            }
            if hi.is_none_or(|end| end >= n) {
                let suffix = lo.max(n);
                if let Some((_, end)) = out.last_mut()
                    && end.and_then(|v| v.checked_add(1)) == Some(suffix)
                {
                    *end = hi;
                } else {
                    out.push((suffix, hi));
                }
            }
            out
        }
        let rows = inverse(rows)?;
        let cols = inverse(cols)?;
        let remap = |at: CellAddr| {
            CellAddr::new(
                rows.get(at.row as usize).copied().unwrap_or(at.row),
                cols.get(at.col as usize).copied().unwrap_or(at.col),
            )
        };
        let mut result = self.clone();
        result.rects.clear();
        result.membership.invalidate();
        for rect in &self.rects {
            for (r0, r1) in axis(rect.r0, rect.r1, &rows) {
                for (c0, c1) in axis(rect.c0, rect.c1, &cols) {
                    result.rects.push(CellRect { r0, r1, c0, c1 });
                }
            }
        }
        result.anchor = remap(self.anchor);
        result.active = remap(self.active);
        Some(result)
    }
}

#[cfg(test)]
mod g249_permutation_checks {
    use super::*;
    #[test]
    fn original_rect_union_and_corners_follow_axes_without_inventing_selected_cells() {
        let mut source = Selection2D::default();
        source.click(CellAddr::new(0, 0));
        source.extend_to(CellAddr::new(1, 1));
        let mapped = source.permuted(&[0, 2, 1], &[1, 0]).unwrap();
        assert!(mapped.contains(CellAddr::new(0, 0)));
        assert!(mapped.contains(CellAddr::new(2, 1)));
        assert!(!mapped.contains(CellAddr::new(1, 0)));
        assert_eq!(mapped.iter_tsv().count(), 4);
        assert!(source.permuted(&[1, 1], &[]).is_none());
        let mut rows = Selection2D::default();
        rows.select_row(1);
        let mapped = rows.permuted(&[1, 0], &[]).unwrap();
        assert!(mapped.contains(CellAddr::new(0, 999_999)));
        assert!(!mapped.contains(CellAddr::new(1, 0)));
    }
}
