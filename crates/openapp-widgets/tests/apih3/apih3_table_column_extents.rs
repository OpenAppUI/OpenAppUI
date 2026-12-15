//! **public-widget-API airtight — Wave 3 COVERAGE (TableView column-extent
//! distribution totality).** (proptest target #11.)
//!
//! `TableView::compute_extents` distributes the viewport width across the
//! model's `ColumnSpec`s (`Fixed` / `Flex` / `Auto`), finitizing every ingested
//! width through `finitize_length(..).max(floor)` (the grid-gap / Dial-range finiteness-SSOT)
//! so a `Fixed(+Inf)` / `Fixed(NaN)` / negative spec can never leak a
//! non-finite or negative width into the painted cell rects or the running
//! x-accumulator. `compute_extents` is a PRIVATE method, so this witness
//! observes its output through the PUBLIC paint op-stream: the sticky header
//! draws one paragraph per column at `x = bounds.origin.x + col_x`, so the
//! recorded [`PaintCall::DrawParagraph`] origins ARE the column x-start
//! accumulator (`col_x[0..N]`).
//!
//! # Invariants pinned (band-aid-immune — geometry op-stream, not source)
//!
//! For ANY column list (arbitrary mix of `Fixed` incl `NaN` / `±Inf` /
//! negative, `Flex` incl weight 0, and `Auto`):
//!
//! - **Finite.** Every column x-start is finite — the `finitize_length` guard
//!   holds; a reverted guard would accumulate `+Inf` / `NaN` into `col_x` and
//!   surface it here.
//! - **Non-decreasing accumulator.** `col_x` is monotone (each finitized width
//!   is `>= 0`), so a negative `Fixed(-w)` spec that leaked through would make
//!   the accumulator go BACKWARDS and fail this.
//! - **Anchored at 0.** The first column starts at `bounds.origin.x`.
//!
//! Pure `f32` geometry (no skia raster / objc2) — the distribution math is
//! miri-viable in isolation, but the `Signal` scaffolding + the transient
//! build arena around the paint are not, so it runs under the normal harness.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::test_support::mock::PaintCall;
use openapp_signals::SignalScope;
use openapp_widgets::table_view;
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A model whose columns are supplied per proptest case; `usize` column ids
// (= display index), `usize` cells. The default `EmptyCell` paints nothing, so
// the ONLY paragraphs in the op-stream are the per-column header labels.
#[derive(Clone)]
struct PropModel {
    columns: Rc<Vec<ColumnSpec<usize>>>,
    rows: usize,
    notifier: Notifier<TableChange>,
}
impl TableModel for PropModel {
    type Item = usize;
    type ColumnId = usize;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<usize>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: usize) -> Option<usize> {
        (row < self.rows).then_some(row)
    }
}

impl openapp_model::ModelPublisher for PropModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// Arbitrary width value — hostile finite AND non-finite / negative.
fn any_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        Just(0.0f32),
        -1.0e6f32..1.0e6,
    ]
}

fn any_col_width() -> impl Strategy<Value = ColumnWidth> {
    prop_oneof![
        any_f32().prop_map(ColumnWidth::Fixed),
        (0u16..2_000).prop_map(ColumnWidth::Flex), // incl weight 0
        Just(ColumnWidth::Auto),
    ]
}

// A generous viewport — wide enough that `Flex` columns get non-zero leftover
// in the common case, tall enough that the header band paints.
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 400.0,
};

#[test]
fn prop_table_view_column_extents_are_finite_and_monotone() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 384,
            ..Config::default()
        });
        runner
            .run(
                &proptest::collection::vec(any_col_width(), 1..=6),
                |widths| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let columns: Vec<ColumnSpec<usize>> = widths
                            .iter()
                            .enumerate()
                            .map(|(i, w)| {
                                ColumnSpec::new(
                                    i,
                                    // Non-empty label so the header draws a paragraph
                                    // at this column's x-start.
                                    format!("H{i}"),
                                    *w,
                                )
                            })
                            .collect();
                        let n = columns.len();
                        let model = PropModel {
                            columns: Rc::new(columns),
                            rows: 3,
                            notifier: Notifier::<TableChange>::new(),
                        };
                        let mut tv = table_view(model).row_height(22.0);

                        let mock = prepare_and_paint(
                            &mut tv,
                            openapp_geo::space::Rect {
                                origin: openapp_geo::space::Point::new(0.0, 0.0),
                                size: VIEWPORT,
                            },
                        );

                        // The header paragraph origins, in paint order == column
                        // display order → the `col_x` accumulator.
                        let xs: Vec<f32> = mock
                            .calls
                            .iter()
                            .filter_map(|c| match c {
                                PaintCall::DrawParagraph { origin, .. } => Some(origin.x),
                                _ => None,
                            })
                            .collect();

                        prop_assert_eq!(
                            xs.len(),
                            n,
                            "each of the {} columns must draw exactly one header \
                             paragraph at its x-start",
                            n
                        );

                        // Anchored at 0 (bounds.origin.x == 0).
                        prop_assert!(
                            xs[0].abs() < 1e-3,
                            "first column x-start must be 0, got {}",
                            xs[0]
                        );

                        let mut prev = f32::NEG_INFINITY;
                        for (i, &x) in xs.iter().enumerate() {
                            prop_assert!(
                                x.is_finite(),
                                "column {i} x-start {x} is non-finite — a Fixed(NaN/±Inf) \
                                 spec leaked past finitize_length into the accumulator"
                            );
                            if i > 0 {
                                prop_assert!(
                                    x + 1e-3 >= prev,
                                    "column {i} x-start {x} went BACKWARDS from {prev} — a \
                                     negative finitized width leaked (the accumulator must \
                                     be non-decreasing)"
                                );
                            }
                            prev = x;
                        }
                        Ok(())
                    })
                },
            )
            .expect("TableView column-extent distribution stays finite + monotone");
    });
}

// Detached collection fixtures explicitly prepare before consuming geometry.
fn prepare_and_paint(
    widget: &mut dyn openapp_widget::Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> common::MockPainter {
    openapp_widgets_testkit::prepare_widget_geometry(widget, bounds);
    paint_into_mock(&*widget, bounds)
}
