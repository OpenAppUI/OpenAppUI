//! **api-harden CARD-6 — `TableView` visible-window `first_row + visible_count`
//! must not overflow `usize` on an extreme scroll offset.**
//!
//! Bug (`data-collections:table-view-window-add-overflow`): `paint` (:~728) and
//! `accessibility_items` (:~1109) compute
//! `last_row = (first_row + visible_count).min(row_count)`. For a huge finite
//! scroll offset the `oy / row_h` → `as usize` cast saturates `first_row` to
//! `usize::MAX`, and `first_row + visible_count` overflows the `usize` add
//! BEFORE the `.min`, panicking under debug overflow-checks (the test profile).
//! The `VirtualList` / `ListView` siblings compute the window from `(oy + vh)`
//! with NO `first + count` add, so they saturate harmlessly — `TableView` is the
//! outlier.
//!
//! ## What these witnesses pin (band-aid-immune)
//!
//! - `paint_extreme_scroll_offset_does_not_panic` — drives the real `paint` path
//!   through a `Runtime` tick with `controller().offset.y = 1e30`. Under debug
//!   overflow-checks the unfixed add PANICS inside the tick → the test panics
//!   (RED). The fix (a saturating window computation) lets the tick RETURN.
//! - `accessibility_items_extreme_scroll_offset_does_not_panic` — calls the real
//!   `Widget::accessibility_items` with the same extreme offset; the unfixed add
//!   at :~1109 panics identically. Asserts the fixed path returns `Some` with an
//!   EMPTY item window (the extreme offset scrolls entirely past the last row —
//!   correct virtualization), never a panic.
//! - `windowing_preserved_at_normal_offset` — a NORMAL offset still windows the
//!   SAME rows after the fix (the saturating formula is exact for finite input):
//!   asserts `accessibility_items` reports a window starting at the expected row.
//!
//! These assert observable behavior (no-panic + the computed item window), NOT
//! source strings. AP#18 revert-replay: restoring the raw `first_row +
//! visible_count` add re-REDs the two overflow arms under overflow-checks.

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

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 22.0;
const ROWS: usize = 200;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

// A minimal Rc-backed TableModel: `ROWS` rows, one fixed column, cell = row idx.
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

// A leaf cell (paints nothing — these witnesses assert window math, not ink).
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

/// A tick with `offset.y = 1e30` must not panic in the `paint` window math.
#[test]
fn paint_extreme_scroll_offset_does_not_panic() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();

            let controller = ScrollController::new();
            let tv = table_view(RowsModel::new(ROWS))
                .row_height(ROW_H)
                .scroll(controller.clone())
                .cell_template(|_row, _col, _item: &usize| PlainCell);
            let (id, _h) = rt.insert_dyn_scoped(Box::new(tv));
            rt.set_root(id);

            // Settle a frame so scroll metrics commit, THEN push the offset far
            // past the content and repaint. The unfixed `first_row +
            // visible_count` overflows `usize` here → panic (RED).
            rt.tick(&[], VIEWPORT, &mut painter);
            controller.offset_for_test_set(openapp_geo::space::Point::new(0.0, 1.0e30)); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            rt.tick(&[], VIEWPORT, &mut painter);
            rt.tick(&[], VIEWPORT, &mut painter);
            // Reaching here = no overflow panic in `paint`.
        });
    });
}

/// `accessibility_items` with `offset.y = 1e30` must not panic and must report
/// an empty window (scrolled entirely past the last row).
#[test]
fn accessibility_items_extreme_scroll_offset_does_not_panic() {
    let (items_len, total) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let mut tv = table_view(RowsModel::new(ROWS))
                .row_height(ROW_H)
                .scroll(controller.clone())
                .cell_template(|_row, _col, _item: &usize| PlainCell);

            let _bounds = common::prepare_widget_geometry(
                &mut tv,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size: VIEWPORT,
                },
            );
            controller.offset_for_test_set(openapp_geo::space::Point::new(0.0, 1.0e30)); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0

            // The unfixed add at :~1109 overflows here → panic (RED).
            let coll = <TableView<RowsModel> as Widget>::accessibility_items(&tv)
                .expect("TableView publishes an AxItemCollection for a non-empty model");
            // The column headers publish as `ColumnHeader` items beside the
            // body rows; the window is the body rows.
            (
                coll.items
                    .iter()
                    .filter(|it| it.node.role != openapp_a11y::AxRole::ColumnHeader)
                    .count(),
                coll.total,
            )
        })
    });
    assert_eq!(total, ROWS, "size_of_set must stay the full row_count");
    assert_eq!(
        items_len, 0,
        "an extreme scroll offset scrolls entirely past the last row → the visible \
         item window is empty (never an overflow panic)."
    );
}

/// The saturating formula is exact for finite input: a normal offset still
/// windows the SAME rows (window starts at the first row intersecting the
/// viewport top).
#[test]
fn windowing_preserved_at_normal_offset() {
    let (first, last, total) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let mut tv = table_view(RowsModel::new(ROWS))
                .row_height(ROW_H)
                .scroll(controller.clone())
                .cell_template(|_row, _col, _item: &usize| PlainCell);

            let _bounds = common::prepare_widget_geometry(
                &mut tv,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size: VIEWPORT,
                },
            );
            // Scroll to row 5 (5 * ROW_H). first_row = floor(oy/row_h) = 5,
            // in an explicitly prepared nonempty body viewport.
            controller.offset_for_test_set(openapp_geo::space::Point::new(
                // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
                0.0,
                5.0 * ROW_H,
            ));

            let coll = <TableView<RowsModel> as Widget>::accessibility_items(&tv)
                .expect("AxItemCollection present");
            // The column headers publish as `ColumnHeader` items beside the
            // body rows; the window is the body rows.
            let rows: Vec<usize> = coll
                .items
                .iter()
                .filter(|it| it.node.role != openapp_a11y::AxRole::ColumnHeader)
                .map(|it| it.position)
                .collect();
            (rows.first().copied(), rows.last().copied(), coll.total)
        })
    });

    assert_eq!(total, ROWS, "size_of_set stays the full row_count");
    assert_eq!(
        first,
        Some(5),
        "normal offset must window starting at the first row intersecting the \
         viewport top (row 5)"
    );
    let last = last.expect("non-empty window at a normal offset");
    assert!(
        (5..ROWS).contains(&last),
        "the windowed rows stay in range [5, {ROWS}); got last = {last}"
    );
}
