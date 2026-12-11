//! api-harden Wave 3 — **`TableView` visible-window EDGES at exact row/viewport
//! boundaries** (fills AROUND Wave-2 `apih_table_view_window_overflow.rs`, which
//! pinned the `usize`-overflow at a 1e30 offset + one normal offset).
//!
//! Wave-2 covered the two extremes (an overflowing offset and a single mid-list
//! offset). It left the boundary regime untested: the `first_row =
//! floor(oy / row_h)` transition exactly AT a row boundary vs a hair below,
//! offset 0, the last row, one row past content-end, and the degenerate
//! models (0 rows, 1 row). It also never asserted that the visible-count grows
//! with the VIEWPORT height (Wave-2's `accessibility_items` call ran with a
//! zero-height cached bounds, so its window was always one row).
//!
//! This file supplies:
//!
//! - **Row-grid boundary exactness** through an explicitly prepared 0.001px
//!   body viewport, small enough to probe the floor transition without relying
//!   on the retired one-row overscan in an unprepared/empty viewport.
//! - **Degenerate models**: a 0-row model publishes `Some` with an empty
//!   window (never a panic / never `None`); a 1-row model windows exactly row
//!   0 at offset 0 and empties one row down.
//! - **Viewport-scaled window** via a real `Runtime` tick: a tall viewport
//!   makes `visible_count > 1`, and the window starts at row 0 at offset 0 —
//!   proving the viewport height (not just the offset) drives the window, the
//!   contrast the no-paint arms cannot show.
//! - A **property** (synthesis proptest #12): for arbitrary finite `offset.y`
//!   (incl. very large), `row_height ∈ [1, large]`, and `row_count ∈ {0, 1,
//!   huge}`, `accessibility_items` never panics and the window invariant holds
//!   — every item position in `[first_row, row_count)`, strictly ascending,
//!   `total == row_count`.
//!
//! All observables are the returned `AxItemCollection` (positions + total) and
//! no-panic — never source strings. AP#18: reverting the `saturating_add`
//! window fence re-REDs the huge-offset property + the one-past-end arm under
//! debug overflow-checks.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget};
use openapp_widgets::{table_view, ScrollController, TableView};

use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 20.0;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

// A minimal Rc-backed TableModel with a settable row_count; cell = row idx.
#[derive(Clone)]
struct RowsModel {
    rows: Rc<Cell<usize>>,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl RowsModel {
    fn new(rows: usize) -> Self {
        Self {
            rows: Rc::new(Cell::new(rows)),
            columns: Rc::new(vec![ColumnSpec::new(
                Col::A,
                "A",
                ColumnWidth::Fixed(100.0),
            )]),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for RowsModel {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows.get()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        (row < self.rows.get()).then_some(row)
    }
}

impl openapp_model::ModelPublisher for RowsModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

struct PlainCell;
impl Renderable for PlainCell {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlainCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
}

/// The sticky header band the fixture's table resolves (it prepares under
/// `Theme::light()`): the Small step's R15 line box + 15, floored at 28.
/// The collection's body-row items (the column headers publish as
/// `ColumnHeader` items beside them).
fn body_rows(coll: &openapp_a11y::AxItemCollection) -> impl Iterator<Item = &openapp_a11y::AxItem> {
    coll.items
        .iter()
        .filter(|it| it.node.role != openapp_a11y::AxRole::ColumnHeader)
}

fn header_band(tv: &TableView<RowsModel>) -> f32 {
    tv.header_height(&openapp_style::ComputedStyle::from_theme(
        &openapp_style::Theme::light(),
    ))
}

/// Build a table at a given offset and read back the item-window positions, with
/// a prepared 0.001px body viewport and no prior paint. Returns
/// `(positions, total)`.
fn window_positions_at_offset(rows: usize, offset_y: f32) -> (Vec<usize>, usize) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let mut tv = table_view(RowsModel::new(rows))
                .row_height(ROW_H)
                .scroll(controller.clone())
                .cell_template(|_row, _col, _item: &usize| PlainCell);
            let band = header_band(&tv);
            let _bounds = common::prepare_widget_geometry(
                &mut tv,
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, band + 0.001),
            );
            controller.offset_for_test_set(openapp_geo::space::Point::new(
                // w7-15c R2 test door: window math at and past the content end — deliberately unclamped
                0.0, offset_y,
            ));
            let coll = <TableView<RowsModel> as Widget>::accessibility_items(&tv)
                .expect("TableView always publishes an AxItemCollection");
            let positions: Vec<usize> = body_rows(&coll).map(|it| it.position).collect();
            (positions, coll.total)
        })
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Row-grid boundary exactness (prepared subpixel viewport, no paint).
// ─────────────────────────────────────────────────────────────────────────

/// Offset EXACTLY on a row boundary `k·row_h` windows row `k`.
#[test]
fn offset_exactly_on_row_boundary_windows_that_row() {
    let (pos, total) = window_positions_at_offset(100, 5.0 * ROW_H);
    assert_eq!(total, 100);
    assert_eq!(
        pos,
        vec![5],
        "offset == 5·row_h must floor to row 5 exactly"
    );
}

/// Offset a hair BELOW a boundary `k·row_h − ε` still windows row `k−1` (floor
/// has not yet ticked over).
#[test]
fn offset_just_below_boundary_windows_previous_row() {
    let (pos, _) = window_positions_at_offset(100, 5.0 * ROW_H - 0.001);
    assert_eq!(
        pos,
        vec![4],
        "offset just below 5·row_h must still floor to row 4"
    );
}

/// Offset 0 windows row 0.
#[test]
fn offset_zero_windows_row_zero() {
    let (pos, _) = window_positions_at_offset(100, 0.0);
    assert_eq!(pos, vec![0], "offset 0 windows the first row");
}

/// Offset at the LAST row `(n−1)·row_h` windows exactly the last row.
#[test]
fn offset_at_last_row_windows_last_row() {
    let (pos, total) = window_positions_at_offset(100, 99.0 * ROW_H);
    assert_eq!(total, 100);
    assert_eq!(pos, vec![99], "offset at (n-1)·row_h windows the last row");
}

/// Offset EXACTLY one row past content-end `n·row_h` windows nothing (the
/// `first_row < total` guard empties the window) — no panic, `Some` with an
/// empty item list.
#[test]
fn offset_one_past_content_end_windows_empty() {
    let (pos, total) = window_positions_at_offset(100, 100.0 * ROW_H);
    assert_eq!(total, 100, "size_of_set stays the full row_count");
    assert!(
        pos.is_empty(),
        "offset at exactly n·row_h scrolls past the last row → empty window; got {pos:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Degenerate models.
// ─────────────────────────────────────────────────────────────────────────

/// A 0-row model publishes `Some` with `total == 0` and an EMPTY window — never
/// `None`, never a panic (the `first_row < total` guard is `0 < 0 == false`).
#[test]
fn zero_row_model_publishes_empty_collection() {
    let (pos, total) = window_positions_at_offset(0, 0.0);
    assert_eq!(total, 0, "an empty model reports size_of_set 0");
    assert!(pos.is_empty(), "an empty model windows no items");
}

/// A 0-row model at a nonzero offset is equally total (no floor/overflow issue).
#[test]
fn zero_row_model_at_offset_is_total() {
    let (pos, total) = window_positions_at_offset(0, 12_345.0);
    assert_eq!(total, 0);
    assert!(pos.is_empty());
}

/// A 1-row model windows exactly row 0 at offset 0 and empties one row down.
#[test]
fn single_row_model_windows_edge() {
    let (pos0, total) = window_positions_at_offset(1, 0.0);
    assert_eq!(total, 1);
    assert_eq!(pos0, vec![0], "a 1-row model windows row 0 at offset 0");

    let (pos1, _) = window_positions_at_offset(1, ROW_H);
    assert!(
        pos1.is_empty(),
        "a 1-row model scrolled one row down windows nothing; got {pos1:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Viewport-scaled window (real paint → visible_count > 1).
// ─────────────────────────────────────────────────────────────────────────

/// After a real tick with a TALL viewport, the item window at offset 0 starts
/// at row 0 and spans MORE than one row — proving the viewport height drives
/// the window (the contrast the no-paint arms cannot show, since their cached
/// bounds height is 0). Reads the item window after the tick commits the paint
/// bounds.
#[test]
fn tall_viewport_windows_multiple_rows_from_top() {
    let (first, len, total) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();

            let controller = ScrollController::new();
            let tv = table_view(RowsModel::new(500))
                .row_height(ROW_H)
                .scroll(controller.clone())
                .cell_template(|_row, _col, _item: &usize| PlainCell);
            let (id, _h) = rt.insert_dyn_scoped(Box::new(tv));
            rt.set_root(id);

            // A viewport far taller than one row (400px body-ish over 20px rows).
            let viewport = Size {
                width: 200.0,
                height: 400.0,
            };
            rt.tick(&[], viewport, &mut painter);
            controller.offset_for_test_set(openapp_geo::space::Point::new(0.0, 0.0)); // w7-15c R2 test door: window math at and past the content end — deliberately unclamped
            rt.tick(&[], viewport, &mut painter);

            // Re-read the widget's a11y window (the SAME body window math paint
            // ran, now against the committed cached bounds).
            let arena = rt.arena();
            let node = arena.get(id).expect("root present");
            let coll = node
                .accessibility_items()
                .expect("TableView publishes an AxItemCollection");
            (
                body_rows(&coll).next().map(|it| it.position),
                body_rows(&coll).count(),
                coll.total,
            )
        })
    });
    assert_eq!(total, 500, "size_of_set stays the full row_count");
    assert_eq!(
        first,
        Some(0),
        "a top-anchored (offset 0) window starts at row 0"
    );
    assert!(
        len > 1,
        "a viewport far taller than one row must window MORE than one row \
         (visible_count scales with viewport height); got {len}"
    );
    // Sanity: the window can never exceed the row_count.
    assert!(
        len <= 500,
        "the window never exceeds the row_count; got {len}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// PROPERTY (synthesis proptest #12) — window math no-panic + invariant.
// ─────────────────────────────────────────────────────────────────────────

/// For arbitrary finite `offset.y` (incl. very large), `row_height ∈ [1, large]`,
/// and `row_count ∈ {0, 1, huge}`, `accessibility_items` never panics and the
/// window invariant holds: `total == row_count`, positions strictly ascending,
/// every position in `[floor(oy/row_h), row_count)`.
///
/// This is the overflow-fence property: a very large offset saturates
/// `first_row` toward `usize::MAX`, and the `saturating_add(visible_count)`
/// must not overflow before the `.min(total)` (the exact Wave-2 fix). The
/// prepared subpixel viewport exercises nonempty window arithmetic; an empty
/// viewport must publish no rows and is tested separately below.
#[test]
fn prop_window_math_total_and_bounded() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 400,
            ..Config::default()
        });
        runner
            .run(
                &(
                    // finite offsets incl. tiny, mid, and enormous
                    prop_oneof![0.0f32..1.0e6, 1.0e6f32..1.0e30, Just(0.0f32),],
                    // row heights (TableView floors at 1.0)
                    1.0f32..5_000.0,
                    // row counts: empty, single, mid, huge
                    prop_oneof![
                        Just(0usize),
                        Just(1usize),
                        1usize..10_000,
                        Just(usize::MAX / 2),
                    ],
                ),
                |(offset_y, row_h, rows)| {
                    let (positions, total) = {
                        let scope = SignalScope::new();
                        scope.run(|| {
                            let controller = ScrollController::new();
                            let mut tv = table_view(RowsModel::new(rows))
                                .row_height(row_h)
                                .scroll(controller.clone())
                                .cell_template(|_r, _c, _i: &usize| PlainCell);
                            let band = header_band(&tv);
                            let _bounds = common::prepare_widget_geometry(
                                &mut tv,
                                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, band + 0.001),
                            );
                            controller.offset_for_test_set(openapp_geo::space::Point::new(
                                // w7-15c R2 test door: window math at and past the content end — deliberately unclamped
                                0.0, offset_y,
                            ));
                            let coll = <TableView<RowsModel> as Widget>::accessibility_items(&tv)
                                .expect("always Some");
                            let p: Vec<usize> = body_rows(&coll).map(|it| it.position).collect();
                            (p, coll.total)
                        })
                    };

                    prop_assert_eq!(total, rows, "total must equal row_count");

                    // Effective floored first row (row_h >= 1.0 already).
                    let first_row =
                        (f64::from(offset_y.max(0.0)) / f64::from(row_h)).floor() as usize;

                    // Strictly ascending + in [first_row, rows).
                    let mut prev: Option<usize> = None;
                    for &pos in &positions {
                        prop_assert!(pos < rows, "position {} >= row_count {}", pos, rows);
                        prop_assert!(
                            pos >= first_row,
                            "position {} < first_row {}",
                            pos,
                            first_row
                        );
                        if let Some(pv) = prev {
                            prop_assert!(pos > pv, "positions not strictly ascending");
                        }
                        prev = Some(pos);
                    }
                    // Past-end offset must window empty.
                    if first_row >= rows {
                        prop_assert!(
                            positions.is_empty(),
                            "first_row {} >= rows {} must window empty, got {:?}",
                            first_row,
                            rows,
                            positions
                        );
                    }
                    Ok(())
                },
            )
            .expect("TableView window math is total + bounded");
    });
}

#[test]
fn specialized_wave_table_without_body_viewport_publishes_no_rows() {
    on_main(|| {
        let mut tv = table_view(RowsModel::new(100)).cell_template(|_, _, _: &usize| PlainCell);
        assert!(tv.accessibility_items().unwrap().items.is_empty());
        let band = header_band(&tv);
        let _bounds = common::prepare_widget_geometry(
            &mut tv,
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, band),
        );
        let items = tv.accessibility_items().unwrap();
        assert_eq!(items.total, 100);
        assert!(
            items.items.is_empty(),
            "a header-only allocation has no visible body rows"
        );
    });
}
