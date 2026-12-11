//! **BT3 (B18, p5-3-16 slice) — `TableView` per-cell template + virtualization.**
//! Phase 5.3 p5-3-16. INDEX behavioral registry row B18 ("per-cell template").
//!
//! ## What this pins (band-aid-immune)
//!
//! A `cell_template` whose body increments a spy `AtomicUsize` per invocation,
//! over a 1000-row × 2-column model painted into a ~300px viewport. After one
//! settled frame, the spy must have incremented `visible_rows × columns` times
//! (the virtualized window), NOT `1000 × columns` (eager-all-N). The painted
//! cell ink must also reach PAINT (a per-cell fill appears), and the
//! per-(row,col) values the template received must match `model.cell(row,col)`
//! for the visible window. The observable is a REAL spy count + the REAL
//! painted fill — NOT a return value.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the visible-window loop to `0..row_count` drives the spy to
//! `1000 × columns` (2000) → re-RED the `<= window` bound. Do NOT weaken,
//! ignore, invert, or delete this witness to pass.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::{Color, Paint};
use openapp_signals::SignalScope;
use openapp_widget::Renderable;
use openapp_widgets::table_view;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

const ROW_H: f32 = 22.0;
const HEADER_H: f32 = 28.0;
const N_ROWS: usize = 1000;
const N_COLS: usize = 2;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    Index,
    Doubled,
}

// A model whose cell(row, col) returns a DETERMINISTIC value: for Col::Index it
// is `row`, for Col::Doubled it is `row * 10` — so the witness can verify the
// template received the correct per-(row,col) value.
#[derive(Clone)]
struct BigModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl BigModel {
    fn new(rows: usize) -> Self {
        let columns = vec![
            ColumnSpec::new(Col::Index, "Index", ColumnWidth::Fixed(100.0)),
            ColumnSpec::new(Col::Doubled, "Doubled", ColumnWidth::Fixed(100.0)),
        ];
        Self {
            rows,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for BigModel {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: Col) -> Option<usize> {
        if row >= self.rows {
            return None;
        }
        Some(match col {
            Col::Index => row,
            Col::Doubled => row * 10,
        })
    }
}

impl openapp_model::ModelPublisher for BigModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

const CELL_FILL: Color = Color::from_rgba_u32(0x33_44_55_FF);
struct InkCell;
impl Renderable for InkCell {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(CELL_FILL));
    }
}
impl openapp_widget::Widget for InkCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn bt3_cell_template_builds_only_the_visible_window_and_receives_correct_values() {
    // ~300px viewport (incl. header). body viewport = 272; visible body rows
    // ~= ceil(272/22)+1 = 14. With 2 columns → ~28 cell builds, NOT 2000.
    let bounds: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 220.0,
                height: 300.0,
            },
        };

    let (calls, recorded_pairs, ink_present) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let cell_calls = Rc::new(AtomicUsize::new(0));
            // Records (row, col_discriminant, value) the template received.
            let received: Rc<RefCell<Vec<(usize, u8, usize)>>> = Rc::new(RefCell::new(Vec::new()));
            let cc = Rc::clone(&cell_calls);
            let rec = Rc::clone(&received);

            let tv = table_view(BigModel::new(N_ROWS))
                .row_height(ROW_H)
                .cell_template(move |row, col, item: &usize| {
                    cc.fetch_add(1, Ordering::SeqCst);
                    let disc = match col {
                        Col::Index => 0u8,
                        Col::Doubled => 1u8,
                    };
                    rec.borrow_mut().push((row, disc, *item));
                    InkCell
                });

            // The mounted table mints its banded rows' cells ONCE — the count
            // is the mint over the first frames, and a further frame builds
            // none.
            let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount(
                tv,
                bounds.size,
                openapp_style::Theme::light(),
            );
            probe.frames(2);
            let calls = cell_calls.load(Ordering::SeqCst);
            let recorded_pairs = received.borrow().clone();
            probe.frames(1);
            let mock: MockPainter = probe.paint_mock();
            assert_eq!(
                cell_calls.load(Ordering::SeqCst),
                calls,
                "BT3: a frame with no scroll and no model change builds no cell — the \
                 mounted rows are reused, not rebuilt per frame or per paint."
            );

            let ink_present = mock.calls.iter().any(|c| {
                matches!(
                    c,
                    PaintCall::FillRect { paint: Paint::Solid(color), .. } if *color == CELL_FILL
                )
            });

            (calls, recorded_pairs, ink_present)
        })
    });

    // Visible body rows ~= ceil((300-28)/22)+1 = 14 → 14*2 = 28 cells. Allow a
    // generous slack window (fringe rows) but FAR below 2000.
    let body_viewport = 300.0 - HEADER_H;
    let visible_rows_floor = (body_viewport / ROW_H).floor() as usize; // 12
    let visible_rows_ceil = (body_viewport / ROW_H).ceil() as usize + 2; // 15
    let lower = visible_rows_floor * N_COLS; // 24
    let upper = visible_rows_ceil * N_COLS; // 30

    assert!(
        calls >= lower && calls <= upper,
        "BT3: a TableView over {N_ROWS} rows × {N_COLS} cols must build ONLY the visible \
         window's cells ([{lower}, {upper}]), but the cell_template fired {calls} times. A \
         non-virtualizing paint (iterate 0..row_count) drives this to {} and FAILS here.",
        N_ROWS * N_COLS
    );
    assert_ne!(
        calls,
        N_ROWS * N_COLS,
        "BT3: the cell_template MUST NOT fire once per (row × col) over the whole model — the \
         exact non-virtualizing regression this witness exists to catch."
    );

    // The recorder length tracks the call count (one record per invocation).
    assert_eq!(
        recorded_pairs.len(),
        calls,
        "BT3: the per-cell recorder and the call counter must agree (one record per \
         template invocation)."
    );

    // Every received (row, col, value) must match model.cell semantics:
    // Col::Index → row, Col::Doubled → row*10.
    for (row, disc, value) in &recorded_pairs {
        let expected = if *disc == 0 { *row } else { *row * 10 };
        assert_eq!(
            *value, expected,
            "BT3: the cell_template must receive `model.cell(row, col)` — for row {row} \
             col-disc {disc} expected {expected}, got {value}."
        );
    }

    assert!(
        ink_present,
        "BT3: the per-cell widget must reach PAINT — an InkCell CELL_FILL fill must appear in \
         the painted buffer (proves the cell_template's widget is painted, not just \
         constructed)."
    );
}
