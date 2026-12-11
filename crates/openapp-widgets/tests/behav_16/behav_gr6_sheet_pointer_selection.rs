//! ══════════════════════════════════════════════════════════════════════════
//! SheetView POINTER-SELECTION COMPLETION (F1, 2026-08-05) — behavioral witness,
//! authored RED-FIRST.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The GR2 `Selection2D` engine is complete + tested, and the keyboard cursor +
//! bare click + row-header click were wired by the 2026-08-02 addendum. FOUR
//! pointer/keyboard entry points were left UNWIRED; this witness pins them all,
//! each driven through the widget's REAL `handle` pointer path and observed via
//! the REAL `Selection2D` (`view.selection_signal().get()`) + the REAL `MockPainter` wash
//! records — never a return flag:
//!
//!   1. POINTER DRAG-SELECT — a MouseDown on a body cell latches an anchor; a
//!      following MouseMove EXTENDS the anchor→pointer rect live (anchor fixed,
//!      active follows the pointer); MouseUp releases the latch. A pointer past
//!      the header edges / outside the body CLAMPS to the nearest body cell
//!      (row 0 / col 0 low-edge saturation), never ignored.
//!   2. Cmd+A → whole-sheet `Selection2D::select_all` (O(1) whole-grid rect),
//!      and the wash paint stays WINDOWED (a bounded number of wash fills — the
//!      visible cells — NOT a 1M×1M materialization).
//!   3. COLUMN-HEADER click → whole-column `select_col` (the col-axis mirror of
//!      the landed row-header → `select_row`); SHIFT-click EXTENDS the
//!      whole-column band (`extend_col`), preserving the whole-axis nature.
//!   4. Cmd+click on a body cell → a DISJOINT rect (`add_disjoint`); the wash
//!      paints over ALL rects (membership is the real rect set, not the bound).
//!
//! Geometry constants MUST mirror sheet_view.rs (the FT-10 witness idiom).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! No `#[ignore]`, no assertion inversion. RED until F1 wires the four entry
//! points; green ONLY by the real production wiring.

use openapp_geo::{Rect, Size};
use openapp_grid::engine::SelectionAxis;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter};

// ── Constants — MUST mirror sheet_view.rs. ──────────────────────────────────
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

fn bounds(w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Body rect of cell `(row, col)` at scroll origin (no frozen panes).
fn cell_rect(row: usize, col: usize) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            ROW_HEADER_W + col as f32 * CELL_W,
            COL_HEADER_H + row as f32 * cell_h(),
        ),
        size: Size {
            width: CELL_W,
            height: cell_h(),
        },
    }
}

// Header widths are measured from current row-number typography, not fixed at 44px.
fn cell_rect_for(view: &SheetView, row: usize, col: usize) -> Rect {
    let mut rect = cell_rect(row, col);
    let (width, height) = view.header_bands_for_test();
    rect.origin.x += width - ROW_HEADER_W;
    rect.origin.y += height - COL_HEADER_H;
    rect
}

/// Pointer position at the center of cell `(row, col)` at scroll origin.
fn cell_center(row: usize, col: usize) -> (f32, f32) {
    let r = cell_rect(row, col);
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Pointer position at the center of column `col`'s HEADER cell.
fn col_header_center(col: usize) -> (f32, f32) {
    (
        ROW_HEADER_W + col as f32 * CELL_W + CELL_W / 2.0,
        COL_HEADER_H / 2.0,
    )
}

// ── event dispatch helpers (the FT-10 witness idiom). ───────────────────────
fn dispatch(scope: &SignalScope, w: &SheetView, e: &UiEvent) -> EventResult {
    common::refresh_widget_geometry(w, bounds(500.0, 300.0));
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}
fn cmd() -> Modifiers {
    Modifiers::NONE.with_accelerator(true)
}

/// Record paint after the fixture explicitly prepares interaction geometry.
fn establish_paint(view: &SheetView) -> MockPainter {
    paint_into_mock(view, bounds(500.0, 300.0))
}

/// Full-cell-sized fill records exactly at `r` (the wash / substrate class).
fn full_cell_fills_at(m: &MockPainter, r: Rect) -> usize {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|f| {
            approx(f.origin.x, r.origin.x)
                && approx(f.origin.y, r.origin.y)
                && approx(f.size.width, r.size.width)
                && approx(f.size.height, r.size.height)
        })
        .count()
}

// ════════════════════════════════════════════════════════════════════════════
// 1. POINTER DRAG-SELECT
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn body_drag_extends_the_selection_anchor_fixed_active_follows() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            // Press on (1,1) — latches the drag anchor + selects the cell.
            let (px, py) = cell_center(1, 1);
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = px;
                    let __w606_input_1 = py;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled
            );

            // Drag across to (3,4): each MouseMove extends the anchor→pointer rect.
            let (mx, my) = cell_center(2, 2);
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = mx;
                    let __w606_input_1 = my;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(x, y),
                        modifiers: Modifiers::default(),
                    }
                    .build()
                }),
                EventResult::Handled,
                "a MouseMove while a body drag is latched must be Handled \
                 (it was Ignored pre-F1)"
            );
            let (mx, my) = cell_center(3, 4);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = mx;
                let __w606_input_1 = my;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            let sel = view.selection_signal().get();
            assert_eq!(
                (sel.anchor().row, sel.anchor().col),
                (1, 1),
                "the drag anchor stays FIXED at the press cell"
            );
            assert_eq!(
                (sel.active().row, sel.active().col),
                (3, 4),
                "active FOLLOWS the pointer to the last dragged cell"
            );
            let b = sel.bounding().expect("a non-empty selection has a bound");
            assert_eq!(
                (b.r0, b.c0, b.r1, b.c1),
                (1, 1, Some(3), Some(4)),
                "the dragged rect covers anchor..pointer"
            );
            assert_eq!(
                sel.rects().len(),
                1,
                "a drag GROWS ONE rect (extend, not push)"
            );

            // Release ends the drag; a later stray MouseMove must NOT keep extending.
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = mx;
                    let __w606_input_1 = my;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseUp {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build()
                }),
                EventResult::Handled
            );
            let (sx, sy) = cell_center(8, 8);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = sx;
                let __w606_input_1 = sy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let sel = view.selection_signal().get();
            assert_eq!(
                (sel.active().row, sel.active().col),
                (3, 4),
                "after MouseUp the latch is released — a stray move does not extend"
            );
        });
    });
}

#[test]
fn body_drag_clamps_past_header_edges_to_row0_col0() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            // Anchor at (4,4), then drag the pointer LEFT past the row-header edge
            // (x well inside the row-header strip). Column saturates to 0; the
            // anchor→pointer rect spans cols [0,4].
            let (px, py) = cell_center(4, 4);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let sel = view.selection_signal().get();
            assert_eq!(
                sel.active().col,
                0,
                "a drag past the LEFT header edge saturates active to col 0"
            );
            assert_eq!(
                sel.bounding()
                    .expect("a non-empty selection has a bound")
                    .c0,
                0,
                "the rect reaches col 0"
            );
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = 5.0;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            // Fresh anchor at (4,4), drag UP past the column-header edge (y inside
            // the column-header strip). Row saturates to 0.
            let (px, py) = cell_center(4, 4);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = 3.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let sel = view.selection_signal().get();
            assert_eq!(
                sel.active().row,
                0,
                "a drag past the TOP header edge saturates active to row 0"
            );
            assert_eq!(
                sel.bounding()
                    .expect("a non-empty selection has a bound")
                    .r0,
                0,
                "the rect reaches row 0"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 2. Cmd+A — whole-sheet select-all, wash stays WINDOWED
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cmd_a_selects_the_whole_sheet_o1() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::Character("a".to_string());
                    let __w606_input_1 = cmd();
                    let k: Key = __w606_input_0;
                    let modifiers: Modifiers = __w606_input_1;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers,
                        repeat: false,
                    }
                    .build()
                }),
                EventResult::Handled,
                "Cmd+A must be Handled by the select-all key-bind"
            );
            let sel = view.selection_signal().get();
            assert_eq!(
                sel.mode(),
                SelectionAxis::All,
                "Cmd+A enters whole-sheet mode"
            );
            assert_eq!(
                sel.rects().len(),
                1,
                "select-all is ONE O(1) whole-grid rect, never materialized"
            );
            assert!(
                sel.contains(openapp_model::CellAddr {
                    row: 999_999,
                    col: 999_999
                }),
                "the far corner of the sheet is selected in O(1)"
            );
            // Case-insensitive, like the c/v binds.
            let mut view2 = SheetView::new(SparseGridModel::new());
            let _geometry_view2 = common::prepare_widget_geometry(&mut view2, bounds(500.0, 300.0));
            let _ = establish_paint(&view2);
            let _ = dispatch(&scope, &view2, &{
                let __w606_input_0 = Key::Character("A".to_string());
                let __w606_input_1 = cmd();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(view2.selection_signal().get().mode(), SelectionAxis::All);
        });
    });
}

#[test]
fn cmd_a_wash_paint_stays_windowed() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = Key::Character("a".to_string());
                let __w606_input_1 = cmd();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });

            // Re-paint with the whole sheet selected. The wash must land on the
            // VISIBLE cells only — a bounded count — proving membership is asked
            // per visible cell (contains() is O(1)), NOT a 1M×1M iteration.
            common::refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = establish_paint(&view);
            // A 500×300 viewport minus headers ⇒ ~7 cols × ~14 rows visible.
            // The whole visible window is washed; assert a bounded, sane count
            // (never anywhere near the 1_000_000² address space).
            let washed = full_cell_fills_at(&m, cell_rect_for(&view, 3, 3));
            assert!(
                washed >= 1,
                "a visible cell under select-all carries a wash fill"
            );
            assert!(
                m.calls.len() < 100_000,
                "the paint is WINDOWED — a whole-sheet select-all must not \
                 iterate the address space (got {} paint calls)",
                m.calls.len()
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 3. COLUMN-HEADER click → whole-column select (+ shift extend)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn column_header_click_selects_the_whole_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            let (hx, hy) = col_header_center(2);
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = hx;
                    let __w606_input_1 = hy;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled,
                "a column-header click must be Handled (it was Ignored pre-F1)"
            );
            let sel = view.selection_signal().get();
            assert_eq!(sel.mode(), SelectionAxis::Cols, "whole-column mode");
            assert_eq!(sel.rects().len(), 1, "one O(1) whole-column rect");
            assert!(
                sel.contains(openapp_model::CellAddr {
                    row: 999_999,
                    col: 2
                }),
                "every row of column 2 is selected"
            );
            assert!(
                !sel.contains(openapp_model::CellAddr { row: 0, col: 3 }),
                "column 3 is NOT selected"
            );

            // A second bare column-header click REPLACES (no accumulating rects).
            let (hx, hy) = col_header_center(5);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = hx;
                let __w606_input_1 = hy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let sel = view.selection_signal().get();
            assert_eq!(sel.rects().len(), 1, "a bare header click REPLACES");
            assert!(sel.contains(openapp_model::CellAddr { row: 7, col: 5 }));
        });
    });
}

#[test]
fn shift_column_header_click_extends_the_whole_column_band() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            // Anchor: whole-column 2.
            let (hx, hy) = col_header_center(2);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = hx;
                let __w606_input_1 = hy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            // Shift-click column 4: extend the whole-column BAND [2,4].
            let (hx, hy) = col_header_center(4);
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = hx;
                    let __w606_input_1 = hy;
                    let __w606_input_2 = shift();
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;
                    let modifiers: Modifiers = __w606_input_2;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers,
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            let sel = view.selection_signal().get();
            assert_eq!(
                sel.mode(),
                SelectionAxis::Cols,
                "shift-extend keeps the whole-column (whole-axis) nature"
            );
            // Every column in [2,4] is fully selected (all rows), 5 not.
            for col in 2..=4 {
                assert!(
                    sel.contains(openapp_model::CellAddr { row: 999_999, col }),
                    "column {col} fully selected in the extended band"
                );
            }
            assert!(
                !sel.contains(openapp_model::CellAddr {
                    row: 999_999,
                    col: 5
                }),
                "column 5 outside the band"
            );
            assert!(
                !sel.contains(openapp_model::CellAddr {
                    row: 999_999,
                    col: 1
                }),
                "column 1 outside the band"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 4. Cmd+click → disjoint rect; wash paints over ALL rects
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cmd_click_adds_a_disjoint_rect() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            // Click (1,1), then Cmd+click (4,5): TWO disjoint rects.
            let (px, py) = cell_center(1, 1);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let (px, py) = cell_center(4, 5);
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = px;
                    let __w606_input_1 = py;
                    let __w606_input_2 = cmd();
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;
                    let modifiers: Modifiers = __w606_input_2;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers,
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            let sel = view.selection_signal().get();
            assert_eq!(
                sel.rects().len(),
                2,
                "Cmd+click PUSHES a disjoint rect (not replace)"
            );
            assert!(sel.contains(openapp_model::CellAddr { row: 1, col: 1 }));
            assert!(sel.contains(openapp_model::CellAddr { row: 4, col: 5 }));
        });
    });
}

#[test]
fn disjoint_wash_paints_over_all_rects() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            let (px, py) = cell_center(1, 1);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let (px, py) = cell_center(4, 5);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let __w606_input_2 = cmd();
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                let modifiers: Modifiers = __w606_input_2;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers,
                    click_count: 1,
                }
                .build()
            });

            // Both disjoint cells must carry a wash fill (membership is the real
            // rect set, not the bounding rect — a bounding-only wash would ALSO
            // wash the interior, but here we assert BOTH endpoints are washed).
            common::refresh_widget_geometry(&view, bounds(500.0, 300.0));
            let m = establish_paint(&view);
            let a = cell_rect_for(&view, 1, 1);
            let b = cell_rect_for(&view, 4, 5);
            let unselected = cell_rect_for(&view, 1, 5); // inside the bounding box, NOT a rect
            assert!(
                full_cell_fills_at(&m, a) >= 2,
                "disjoint cell A carries substrate + wash"
            );
            assert!(
                full_cell_fills_at(&m, b) >= 2,
                "disjoint cell B carries substrate + wash"
            );
            // A cell inside the bounding box but in NEITHER disjoint rect must
            // carry only its substrate (no wash) — proving membership consults
            // the real rect set, not the bound.
            assert!(
                full_cell_fills_at(&m, unselected) < full_cell_fills_at(&m, a),
                "a cell inside the bounding box but outside both rects is NOT washed \
                 (membership is the real rect set, not the bound)"
            );
        });
    });
}

// A drag started with Cmd extends the freshly-added DISJOINT rect (the anchor
// moved to the Cmd+click cell), not the original.
#[test]
fn cmd_click_then_drag_extends_the_disjoint_rect() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            let (px, py) = cell_center(1, 1);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let (px, py) = cell_center(4, 5);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let __w606_input_2 = cmd();
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                let modifiers: Modifiers = __w606_input_2;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers,
                    click_count: 1,
                }
                .build()
            });
            // Drag from the disjoint cell (4,5) to (7,5) — a VISIBLE endpoint
            // (col 5 center x=484 < 500 viewport; a col past the viewport would be
            // correctly clamped to the visible fringe, no auto-scroll).
            let (mx, my) = cell_center(7, 5);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = mx;
                let __w606_input_1 = my;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let sel = view.selection_signal().get();
            assert_eq!(sel.rects().len(), 2, "still two rects");
            assert!(
                sel.contains(openapp_model::CellAddr { row: 1, col: 1 }),
                "the original single-cell rect survives"
            );
            assert!(
                sel.contains(openapp_model::CellAddr { row: 7, col: 5 }),
                "the disjoint rect grew to the drag endpoint"
            );
            assert!(
                sel.contains(openapp_model::CellAddr { row: 5, col: 5 }),
                "the disjoint rect covers the anchor→pointer block"
            );
        });
    });
}

/// Seed a model so a Cmd+C over a disjoint selection has values (documents the
/// per-piece TSV stance — G2).
fn model_block() -> SparseGridModel<CellContent> {
    let model = SparseGridModel::new();
    for r in 0..6u32 {
        for c in 0..6u32 {
            model.set_cell(
                CellAddr::new(r, c),
                CellContent::Value(CellValue::Int((r * 10 + c) as i64)),
            );
        }
    }
    model
}

// SANCTIONED CONTRACT SWAP (F1 → G2): Cmd+C over a disjoint selection exports
// each piece as its OWN TSV block — NOT the covering bounding rect. This drives
// the REAL Cmd+C event path (pointer Cmd+click builds the disjoint selection,
// then a `c`+Cmd key event routes into `copy_selection_to_clipboard`) and pins
// the STRONGER replacement: per-piece blocks + separator + the old bounding
// INTERIOR absent (the swapped v1 pin asserted the interior `0\t1\n10\t11`).
#[test]
fn cmd_c_over_disjoint_exports_per_piece_not_bounding_rect() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            use openapp_platform::clipboard::with_mock_backend;
            use openapp_platform::Clipboard;

            let mut view = SheetView::new(model_block());
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let _ = establish_paint(&view);

            // Select (0,0) then Cmd+click (1,1): two disjoint 1×1 pieces —
            // values (0,0)=0 and (1,1)=11 (the interior (0,1)=1 / (1,0)=10 lies
            // BETWEEN the pieces and must not appear).
            let (px, py) = cell_center(0, 0);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let (px, py) = cell_center(1, 1);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = px;
                let __w606_input_1 = py;
                let __w606_input_2 = cmd();
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                let modifiers: Modifiers = __w606_input_2;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers,
                    click_count: 1,
                }
                .build()
            });

            with_mock_backend(|| {
                let _ = dispatch(&scope, &view, &{
                    let __w606_input_0 = Key::Character("c".to_string());
                    let __w606_input_1 = cmd();
                    let k: Key = __w606_input_0;
                    let modifiers: Modifiers = __w606_input_1;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers,
                        repeat: false,
                    }
                    .build()
                });
                let tsv = Clipboard::get_text().expect("Cmd+C copied text");
                // Per-piece: each corner is its own block, ONE blank line between,
                // NOT the bounding 2×2 `0\t1\n10\t11`.
                assert_eq!(
                    tsv, "0\n\n11",
                    "Cmd+C over a disjoint selection serializes EACH piece as its \
                     own TSV block (G2 per-piece), NOT the covering bounding rect"
                );
                assert!(
                    !tsv.contains('\t') && !tsv.contains("10"),
                    "the bounding INTERIOR (a TAB-joined block, and the interior \
                     value (1,0)=10) must NOT appear in a per-piece export"
                );
            });
        });
    });
}
