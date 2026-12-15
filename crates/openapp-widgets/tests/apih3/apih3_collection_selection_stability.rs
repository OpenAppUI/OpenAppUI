//! **public-widget-API airtight — Wave 3 COVERAGE (collection selection
//! stability under model mutation) — CHARACTERIZATION.**
//!
//! The hunt flagged that the view-side selection of `ListView` / `TableView`
//! is POSITION-keyed (`Selection<usize>` / `Option<usize>`) and is NOT
//! auto-reconciled against `VecModel` mutations (`docs/MODEL_VIEW.md`): a
//! `move_item` / `remove` / `insert` shifts which ITEM lives at each index,
//! but the selection `Signal` keeps its raw index — so the selection silently
//! RE-TARGETS onto a different item, or outlives a shrunken model as a
//! now-out-of-range index.
//!
//! Per the campaign mandate this file PINS THAT CURRENT BEHAVIOR PRECISELY as
//! characterization (it is a documented design property, not a bug), and
//! proves the two safety guarantees that keep the silent-retarget BENIGN:
//!
//! - **No panic.** Every mutation + subsequent read/paint/AX-publish runs
//!   inside `on_main` (which `resume_unwind`s a worker panic into the test
//!   thread); a panicking retarget would FAIL the test.
//! - **A stale (out-of-range) index never enumerates a phantom item.**
//!   `Widget::accessibility_items` reports `total == live row_count` and
//!   materializes NO item at the stale position, and `Widget::accessibility`
//!   (the container readout) is total (no panic) even when the selected index
//!   exceeds the live model — the complement to the paint-side guard pinned by
//!   `behav_list_view_no_phantom_selection_past_len` and the readout-string
//!   pin in `collection_a11y`'s in-module `stale_single_selection_*` test.
//!
//! If a future release ADDS selection reconciliation (shift on insert/remove,
//! follow on move), these characterizations will flip — update them
//! deliberately at that point; they exist so such a change cannot land
//! SILENTLY.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::{
    ColumnSpec, ColumnWidth, ListModel, Notifier, Selection, TableChange, TableModel, VecModel,
};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::{list_view, table_view, ScrollController, TableView};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 24.0;
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 10.0 * ROW_H,
};

// A zero-ink leaf row.
struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn model_of(items: &[&str]) -> Rc<VecModel<String>> {
    Rc::new(
        items
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into(),
    )
}

// ─────────────────────────────────────────────────────────────────────────
// ListView — card `w5-24` flipped these characterizations deliberately (the
// header's "update them deliberately" clause): the selection is KEYED by the
// model (here each row's item), so it follows its item and a vanished item
// drops out.
// ─────────────────────────────────────────────────────────────────────────

/// A list of strings keyed by the row's item.
type KeyedList = openapp_widgets::ListView<Rc<VecModel<String>>, Leaf, String>;

/// A list over `model` whose selection is keyed by the row's item.
fn keyed_list(
    model: &Rc<VecModel<String>>,
    ctrl: &ScrollController,
) -> (KeyedList, Signal<Selection<String>>) {
    let selection = Signal::new(Selection::default());
    let list = list_view(Rc::clone(model), |_v: &String, _| Leaf)
        .row_height(ROW_H)
        .selection(selection.clone(), |v: &String| v.clone())
        .scroll(ctrl.clone());
    (list, selection)
}

/// The row where the selected key stands in the live model.
fn selected_row(model: &VecModel<String>, selection: &Selection<String>) -> Option<usize> {
    let key = selection.first()?;
    (0..model.len()).find(|&i| model.item(i).as_ref() == Some(key))
}

#[test]
fn listview_selection_follows_its_item_across_move_item() {
    let (selected, row, still_len) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = model_of(&["A", "B", "C", "D"]);
            let ctrl = ScrollController::new();
            let (mut lv, sel) = keyed_list(&model, &ctrl);

            // Prime paint metrics, then select item "B" (row 1).
            let mut geometry = common::FixtureGeometry::default();
            geometry.prepare(&mut lv, viewport());
            let _ = geometry.paint_into_mock(&lv);
            sel.update(|s| s.click("B".to_string()));

            // Move "B" to the end → ["A","C","D","B"].
            model.move_item(1, 3);

            let sel = sel.get();
            let keys: Vec<String> = sel.iter().collect();
            (keys, selected_row(&model, &sel), model.len())
        })
    });

    assert_eq!(still_len, 4, "move_item preserves the model length");
    assert_eq!(selected, vec!["B"], "the selection still names item B");
    assert_eq!(
        row,
        Some(3),
        "and B now stands at row 3 — the selection followed it"
    );
}

#[test]
fn listview_selection_follows_its_item_across_an_insert_before_it() {
    let (selected, row) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = model_of(&["A", "B", "C"]);
            let ctrl = ScrollController::new();
            let (mut lv, sel) = keyed_list(&model, &ctrl);

            let mut geometry = common::FixtureGeometry::default();
            geometry.prepare(&mut lv, viewport());
            let _ = geometry.paint_into_mock(&lv);
            sel.update(|s| s.click("B".to_string()));

            // Insert at the head → ["X","A","B","C"]; "B" moves down to row 2.
            model.insert(0, "X".to_string());

            let sel = sel.get();
            let keys: Vec<String> = sel.iter().collect();
            (keys, selected_row(&model, &sel))
        })
    });

    assert_eq!(
        selected,
        vec!["B"],
        "an insert above does not retarget the selection"
    );
    assert_eq!(row, Some(2), "B moved down to row 2 and stays selected");
}

// ─────────────────────────────────────────────────────────────────────────
// ListView — a selected item the shrink removes drops out of the selection
// (card `w5-24`, R1): nothing else is selected, the AX readout stays total and
// no phantom item is enumerated ("no phantom" holds by construction — a key
// the model no longer has is never selected).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn listview_shrink_drops_the_vanished_selection_and_publishes_live_a11y() {
    let (selected, ax_total, positions, selected_positions, container_has_value) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = model_of(&["A", "B", "C", "D", "E"]);
            let ctrl = ScrollController::new();
            let (mut lv, sel) = keyed_list(&model, &ctrl);

            let mut geometry = crate::common::FixtureGeometry::default();
            geometry.prepare(&mut lv, viewport());
            let _ = geometry.paint_into_mock(&lv);
            sel.update(|s| s.click("E".to_string())); // last row

            // Shrink to 3 live rows: "E" is gone.
            model.remove(4);
            model.remove(3);

            // Re-prepare (the view drops the vanished key) and re-paint.
            geometry.prepare(&mut lv, viewport());
            let _ = geometry.paint_into_mock(&lv);

            let selected: Vec<String> = sel.get().iter().collect();

            // The container readout must be TOTAL (no panic).
            let container = <_ as Widget>::accessibility(&lv);
            let has_value = container.and_then(|n| n.value).is_some();

            // The synthetic item window must not enumerate a phantom row 4.
            let coll = <_ as Widget>::accessibility_items(&lv)
                .expect("ListView publishes an AxItemCollection");
            let positions: Vec<usize> = coll.items.iter().map(|it| it.position).collect();
            (
                selected,
                coll.total,
                positions,
                coll.items
                    .iter()
                    .filter(|item| item.node.state.selected)
                    .map(|item| item.position)
                    .collect::<Vec<_>>(),
                has_value,
            )
        })
    });

    assert!(
        selected.is_empty(),
        "the removed item E dropped out; nothing took its place ({selected:?})"
    );
    assert!(
        selected_positions.is_empty(),
        "AX marks no row selected (no jump, no phantom)"
    );
    assert_eq!(ax_total, 3, "size_of_set tracks the LIVE row_count (3)");
    assert!(
        !positions.contains(&4),
        "the vanished row 4 must NOT be materialized as a synthetic item node \
         (positions were {positions:?})"
    );
    assert!(
        positions.iter().all(|&p| p < 3),
        "every enumerated position stays within the live model [0,3)"
    );
    assert!(
        container_has_value,
        "the container AX node still publishes a (total, non-panicking) readout \
         value after selection reconciliation"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// TableView — the `Option<usize>` selection is likewise position-keyed and
// stale-safe after the row_count shrinks under it.
// ─────────────────────────────────────────────────────────────────────────

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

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
                ColumnWidth::Fixed(120.0),
            )]),
            notifier: Notifier::<TableChange>::new(),
        }
    }
    /// Resize the table and PUBLISH it, as the `TableModel` contract requires
    /// (a view's row keys are cached until the model publishes).
    fn set_rows(&self, n: usize) {
        self.rows.set(n);
        self.notifier.notify(&openapp_model::TableChange::Reset);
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

/// TableView — card `w5-24` (R1): the selection is keyed by the row's content
/// (here each row's number), so the selected row the shrink removes DROPS OUT
/// of it — no other row takes its place; no phantom by construction.
#[test]
fn tableview_shrink_drops_the_vanished_selection_and_publishes_live_a11y() {
    let (sel, ax_total, positions, selected_positions) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = RowsModel::new(5);
            let selected: Signal<Selection<usize>> = Signal::new(Selection::default());
            let ctrl = ScrollController::new();
            let mut tv = table_view(model.clone())
                .row_height(ROW_H)
                .scroll(ctrl.clone())
                .selection(selected.clone(), |table_row| {
                    let model = table_row.model();
                    let row = table_row.index();
                    model.cell(row, Col::A).unwrap_or(row)
                });

            let mut geometry = crate::common::FixtureGeometry::default();
            geometry.prepare(&mut tv, viewport());
            let _ = geometry.paint_into_mock(&tv);
            selected.update(|s| s.click(4)); // the last row (row number 4)

            // Shrink the model to 3 rows: row 4 is gone.
            model.set_rows(3);
            geometry.prepare(&mut tv, viewport());
            let _ = geometry.paint_into_mock(&tv);

            let coll = <TableView<RowsModel, usize> as Widget>::accessibility_items(&tv)
                .expect("TableView publishes an AxItemCollection");
            let positions: Vec<usize> = coll.items.iter().map(|it| it.position).collect();
            let selected_positions: Vec<usize> = coll
                .items
                .iter()
                .filter(|it| it.node.state.selected)
                .map(|it| it.position)
                .collect();
            (
                selected.get().first().copied(),
                coll.total,
                positions,
                selected_positions,
            )
        })
    });

    assert_eq!(
        sel, None,
        "the removed row 4 dropped out; nothing took its place"
    );
    assert_eq!(ax_total, 3, "size_of_set tracks the live row_count");
    assert!(
        positions.iter().all(|&p| p < 3),
        "no synthetic item is materialized past the live model (positions {positions:?})"
    );
    assert!(
        selected_positions.is_empty(),
        "AX marks no row selected (no jump, no phantom)"
    );
}

// A ListView-sized viewport (10 rows tall).
fn viewport() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: VIEWPORT,
    }
}
