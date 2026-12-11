//! apih4 mutation-kill — `TableView::body_row_at`'s **row-count upper bound**
//! is EXCLUSIVE.
//!
//! Wave-4 mutation verification found a GENUINE GAP: off-by-one-ing the final
//! bound in `TableView::body_row_at` (`table_view.rs`) from
//!
//! ```text
//! if row < self.model.row_count() { Some(row) } else { None }
//! ```
//!
//! to `row <= self.model.row_count()` survived BOTH the window-math witnesses
//! (`apih_table_view_window_overflow`, `apih3_table_view_window_boundaries`,
//! `apih3_collection_window_math`) and the whole landed `*table_view*`
//! behavior suite. Those files probe the PAINT/`accessibility_items` window
//! (`first_row..last_row`), which is clamped independently — none of them
//! drives a real `MouseDown` in the dead band just past the last row.
//!
//! The damage is a selection index that does not name a row: the `MouseDown`
//! arm does `self.selected.set(Some(row))` with the raw `body_row_at` result,
//! so a click one row-height below the last row writes `Some(row_count)` into
//! the caller's `Signal<Option<usize>>` — an out-of-range index the app then
//! feeds straight back into its own model (`rows[idx]` → panic), and which
//! silently CLOBBERS a previously valid selection. The paint window never
//! reveals it (it clamps to `row_count`, so nothing is drawn selected).
//!
//! **Card `w6-05a` re-point.** `body_row_at` is retired: the runtime resolves
//! the body row under the pointer through the table's item host, whose keys
//! end at `row_count`. The arms click through the production runtime.
//!
//! Band-aid-immune: every arm drives the PRODUCTION
//! `MouseDown` path and asserts the bound `selected` `Signal` plus the
//! returned `EventResult` — never a source string. Positive controls (a real
//! in-range body click still selects; a far-below click is still `None`) stop
//! a "reject everything" cheat. Re-applying the `<=` mutant re-REDs this file.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_model::Selection;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_platform::EventResult;
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::{table_view, ScrollController};
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 20.0;
const HEADER_H: f32 = 28.0;
/// Deliberately small so the widget bounds hold a large EMPTY band below the
/// last row — that band is where the off-by-one lives.
const ROWS: usize = 3;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

#[derive(Clone)]
struct Model {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl Model {
    fn new(rows: usize) -> Self {
        Self {
            rows,
            columns: Rc::new(vec![ColumnSpec::new(
                Col::A,
                "Alpha",
                ColumnWidth::Fixed(100.0),
            )]),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for Model {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        (row < self.rows).then_some(row)
    }
}

impl openapp_model::ModelPublisher for Model {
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
}

/// Widget-local Y at the vertical middle of body row `i` (offset 0).
fn row_center_y(i: usize) -> f32 {
    HEADER_H + (i as f32 + 0.5) * ROW_H
}

/// Card `w6-05a` re-point: the table is the window's root in the production
/// runtime, and a click resolves the body row under the pointer through the
/// table's item host (the retired `body_row_at` was the table's own). The
/// bound is the item host's: its keys end at `row_count`.
fn mounted(
    rows: usize,
    size: Size,
) -> (RuntimeProbe, openapp_signals::ReadSignal<Selection<usize>>) {
    let tv = table_view(Model::new(rows))
        .row_height(ROW_H)
        .scroll(ScrollController::new())
        .cell_template(|_row, _col, _item: &usize| PlainCell);
    let selection = tv.selection_signal().clone();
    let mut probe = RuntimeProbe::mount(tv, size, Theme::light());
    {
        let __w606_frame_h = &mut (probe.harness_mut());
        let __w606_frame_count: u64 = 2;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };
    (probe, selection)
}

#[test]
fn click_one_row_past_the_last_row_selects_nothing() {
    // Header + room for 10 rows, so the 7 rows' worth of empty band below the
    // 3 real rows is inside the widget.
    let size = Size {
        width: 200.0,
        height: HEADER_H + 10.0 * ROW_H,
    };

    let (last_row_result, after_last_row, past_end_result, after_past_end, far_below_result) =
        on_main(move || {
            let (mut probe, selection) = mounted(ROWS, size);

            // CONTROL: the LAST real row (index 2) must still select.
            let last_row_result = {
                let __w606_input_0 = &mut probe;
                let __w606_input_1 = row_center_y(ROWS - 1);
                let probe: &mut RuntimeProbe = __w606_input_0;
                let y: f32 = __w606_input_1;

                let pos = Point::new(10.0, y);
                let pressed = probe.harness_mut().mouse_down(pos);
                let _ = probe.harness_mut().mouse_up(pos);
                pressed
            };
            let after_last_row = selection.get().first().copied();

            // THE MUTANT ARM: the very next row-slot down is row index 3 ==
            // row_count — one PAST the end. Must resolve to `None` and must NOT
            // clobber the valid selection made above.
            let past_end_result = {
                let __w606_input_0 = &mut probe;
                let __w606_input_1 = row_center_y(ROWS);
                let probe: &mut RuntimeProbe = __w606_input_0;
                let y: f32 = __w606_input_1;

                let pos = Point::new(10.0, y);
                let pressed = probe.harness_mut().mouse_down(pos);
                let _ = probe.harness_mut().mouse_up(pos);
                pressed
            };
            let after_past_end = selection.get().first().copied();

            // CONTROL: far below is still `None` (the guard is a bound, not a
            // single special-cased index).
            let far_below_result = {
                let __w606_input_0 = &mut probe;
                let __w606_input_1 = row_center_y(ROWS + 5);
                let probe: &mut RuntimeProbe = __w606_input_0;
                let y: f32 = __w606_input_1;

                let pos = Point::new(10.0, y);
                let pressed = probe.harness_mut().mouse_down(pos);
                let _ = probe.harness_mut().mouse_up(pos);
                pressed
            };

            (
                last_row_result,
                after_last_row,
                past_end_result,
                after_past_end,
                far_below_result,
            )
        });

    assert_eq!(
        after_last_row,
        Some(ROWS - 1),
        "control: a click on the LAST real body row must select it"
    );
    assert_eq!(
        last_row_result,
        EventResult::Ignored,
        "control: U4 dispatch R1 selects and passes the press; PlainCell ignores it"
    );

    assert_eq!(
        after_past_end,
        Some(ROWS - 1),
        "a click one row-height BELOW the last row is not a row — the prior \
         valid selection must survive, never be clobbered by the \
         out-of-range index {ROWS} (== row_count)"
    );
    assert_eq!(
        past_end_result,
        EventResult::Ignored,
        "a click in the empty band past the last row must be Ignored"
    );
    assert_eq!(
        far_below_result,
        EventResult::Ignored,
        "control: a click far below the content is Ignored too"
    );
}

#[test]
fn empty_model_click_in_the_body_band_selects_nothing() {
    // The degenerate case the off-by-one turns into `Some(0)` on an EMPTY
    // table: row_count == 0, so `row <= row_count` admits row 0.
    let size = Size {
        width: 200.0,
        height: HEADER_H + 5.0 * ROW_H,
    };

    let (result, selected) = on_main(move || {
        let (mut probe, selection) = mounted(0, size);
        let result = {
            let __w606_input_0 = &mut probe;
            let __w606_input_1 = row_center_y(0);
            let probe: &mut RuntimeProbe = __w606_input_0;
            let y: f32 = __w606_input_1;

            let pos = Point::new(10.0, y);
            let pressed = probe.harness_mut().mouse_down(pos);
            let _ = probe.harness_mut().mouse_up(pos);
            pressed
        };
        (result, selection.get().first().copied())
    });

    assert_eq!(
        selected, None,
        "a 0-row table has no selectable row — a body-band click must leave \
         the selection None, never Some(0)"
    );
    assert_eq!(
        result,
        EventResult::Ignored,
        "a body-band click on a 0-row table is Ignored"
    );
}
