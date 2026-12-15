//! ══════════════════════════════════════════════════════════════════════════
//! SheetView FILL HANDLE (F2, 2026-08-05) — behavioral witness, RED-first.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Excel's drag-fill: grab the grip on the active selection's bottom-right
//! corner, sweep, and the source range replicates into the swept range. The
//! WIDGET owns the grip / gesture / target-range / commit; the fill SEMANTICS
//! (relative-reference adjustment) are an APP concern injected through the
//! [`SheetView::fill_content`] transform seam (pillar-2 split). This witness
//! pins the widget half, driven through the REAL `handle` pointer path and
//! observed via the REAL model cells + the REAL `Selection2D` + the REAL
//! `MockPainter` grip fill — never a return flag:
//!
//!   1. GRIP PAINT — with the handle opted in + a finite selection, a
//!      grip-sized square paints at the selection's bottom-right corner; with
//!      the handle off, no grip paints.
//!   2. DEFAULT COPY — a grip drag with no `fill_content` transform replicates
//!      the source cell's `CellContent` VERBATIM into the swept range, and
//!      extends the selection to source ∪ target.
//!   3. MODULAR REPEAT — a multi-cell source replicates with the source pattern
//!      REPEATING (wrap-around) along the drag axis.
//!   4. FILL-CONTENT SEAM — the `(source, target) -> Option<String>` transform
//!      is called with the modular-mapped source addr + the target addr, and
//!      its `Some(text)` is committed through `infer_committed_content` (typed).
//!   5. SINGLE-AXIS — a mostly-horizontal drag fills the column band ONLY (the
//!      dominant-axis rule), leaving the cross axis untouched.
//!   6. HANDLE OFF — with the handle off, a press on the corner is NOT a grip
//!      engage (it falls through to ordinary body selection); no cell replicates.
//!
//! Geometry constants MUST mirror sheet_view.rs (the FT-10 witness idiom).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! No `#[ignore]`, no assertion inversion. RED until F2 wires the grip + gesture
//! + commit; green ONLY by the real production wiring.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Rect, Size};
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter};
use openapp_widgets_testkit::{prepare_widget_geometry, refresh_widget_geometry};

// ── Constants — MUST mirror sheet_view.rs. ──────────────────────────────────
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const FILL_GRIP_SIZE: f32 = 6.0;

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
fn cell_rect(view: &SheetView, row: usize, col: usize) -> Rect {
    let row_header_w = view.header_bands_for_test().0;
    let col_header_h = view.header_bands_for_test().1;

    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            row_header_w + col as f32 * CELL_W,
            col_header_h + row as f32 * cell_h(),
        ),
        size: Size {
            width: CELL_W,
            height: cell_h(),
        },
    }
}

/// The screen point at the bottom-right corner of cell `(row, col)` — where the
/// fill grip sits.
fn cell_br_corner(
    view: &SheetView,
    row: usize,
    col: usize,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    let r = cell_rect(view, row, col);
    openapp_geo::space::Point::new(r.origin.x + r.size.width, r.origin.y + r.size.height)
}

/// Pointer position at the center of cell `(row, col)`.
fn cell_center(
    view: &SheetView,
    row: usize,
    col: usize,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    let r = cell_rect(view, row, col);
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// ── event dispatch helpers (the FT-10 witness idiom). ───────────────────────
fn dispatch<W: Widget + ?Sized>(scope: &SignalScope, w: &W, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

/// Paint once so `last_paint_bounds` is established for hit-testing.
fn prepare_and_paint(view: &SheetView) -> MockPainter {
    refresh_widget_geometry(view, bounds(600.0, 400.0));
    paint_into_mock(view, bounds(600.0, 400.0))
}

/// Select `(row, col)` as a bare 1-cell selection without going through the
/// pointer path (so no drag latch lingers).
fn select_cell(view: &SheetView, row: usize, col: usize) {
    let mut sel = Selection2D::default();
    sel.click(CellAddr::new(row as u32, col as u32));
    view.set_selection_for_test(sel);
}

/// Count MockPainter fills whose size is the grip square (~6×6).
fn grip_fills(m: &MockPainter) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|r| approx(r.size.width, FILL_GRIP_SIZE) && approx(r.size.height, FILL_GRIP_SIZE))
        .collect()
}

fn model_int(model: &SparseGridModel, row: u32, col: u32) -> Option<i64> {
    match model.cell(CellAddr::new(row, col)) {
        Some(CellContent::Value(CellValue::Int(i))) => Some(i),
        _ => None,
    }
}

// ════════════════════════════════════════════════════════════════════════════
// 1. GRIP PAINT — a grip square at the selection's bottom-right corner when the
//    handle is opted in; nothing when it is off.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn grip_paints_at_selection_corner_when_enabled() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new()).with_fill_handle(true);
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            select_cell(&view, 1, 1);
            let m = prepare_and_paint(&view);
            let grips = grip_fills(&m);
            assert_eq!(
                grips.len(),
                1,
                "exactly one grip square paints when the fill handle is opted in"
            );
            // Centered on the bottom-right corner of the selected cell (1,1).
            let corner = cell_br_corner(&view, 1, 1);
            let g = grips[0];
            assert!(
                approx(g.origin.x + g.size.width * 0.5, corner.x)
                    && approx(g.origin.y + g.size.height * 0.5, corner.y),
                "grip is centered on the selection's bottom-right corner \
                 (grip {:?}, corner {:?})",
                g,
                corner
            );
        });
    });
}

#[test]
fn no_grip_paints_when_handle_disabled() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new()); // handle OFF (default)
            select_cell(&view, 1, 1);
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            let m = prepare_and_paint(&view);
            assert!(
                grip_fills(&m).is_empty(),
                "no grip square paints when the fill handle is off"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 2. DEFAULT COPY — a grip drag replicates the source cell verbatim + extends
//    the selection to source ∪ target.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn fill_default_copies_source_cell_verbatim_and_extends_selection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(5)));
            let mut view = SheetView::new(model).with_fill_handle(true);
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            select_cell(&view, 0, 0);
            let _ = prepare_and_paint(&view);

            // Grab the grip on A1's corner and drag down two rows.
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = cell_br_corner(&view, 0, 0);
                    let p: openapp_geo::space::Point<openapp_geo::space::Committed> =
                        __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled,
                "a MouseDown in the grip hot-zone latches a fill drag (Handled)"
            );
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 2, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = cell_center(&view, 2, 0);
                    let p: openapp_geo::space::Point<openapp_geo::space::Committed> =
                        __w606_input_0;

                    openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build()
                }),
                EventResult::Handled
            );

            // A2 + A3 now hold A1's value, VERBATIM (the default copy).
            assert_eq!(model_int(view.model(), 1, 0), Some(5), "A2 filled from A1");
            assert_eq!(model_int(view.model(), 2, 0), Some(5), "A3 filled from A1");

            // The selection now covers source ∪ target (A1:A3).
            let b = view
                .selection_signal()
                .get()
                .bounding()
                .expect("a non-empty selection has a bound");
            assert_eq!(
                (b.r0, b.c0, b.r1, b.c1),
                (0, 0, Some(2), Some(0)),
                "selection extended to source ∪ target"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 3. MODULAR REPEAT — a 2-cell source replicates with wrap-around down the band.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn fill_modular_repeat_over_multi_cell_source() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(10)));
            model.set_cell(CellAddr::new(1, 0), CellContent::Value(CellValue::Int(20)));
            let mut view = SheetView::new(model).with_fill_handle(true);
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            // Source = A1:A2 (two cells).
            let mut sel = Selection2D::default();
            sel.click(CellAddr { row: 0, col: 0 });
            sel.extend_to(CellAddr { row: 1, col: 0 });
            view.set_selection_for_test(sel);
            let _ = prepare_and_paint(&view);

            // Grip on A2's corner, drag down to row 3.
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_br_corner(&view, 1, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 3, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 3, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            // Pattern repeats: A3 ← A1 (10), A4 ← A2 (20).
            assert_eq!(model_int(view.model(), 2, 0), Some(10), "A3 = A1 (modular)");
            assert_eq!(model_int(view.model(), 3, 0), Some(20), "A4 = A2 (modular)");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 4. FILL-CONTENT SEAM — the transform receives the modular-mapped source addr
//    + the target addr, and its Some(text) is committed typed (infer).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn fill_content_transform_maps_source_and_infers_committed_text() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let calls: Rc<RefCell<Vec<(CellAddr, CellAddr)>>> = Rc::new(RefCell::new(Vec::new()));
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(1)));
            let recorder = Rc::clone(&calls);
            let mut view =
                SheetView::new(model)
                    .with_fill_handle(true)
                    .fill_content(move |source, target| {
                        recorder.borrow_mut().push((source, target));
                        // A typed number so `infer_committed_content` yields Int —
                        // proving the commit rides the typed-inference path, not raw
                        // Text. Encode the target row so each cell differs.
                        Some(format!("{}", 100 + target.row))
                    });
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            select_cell(&view, 0, 0);
            let _ = prepare_and_paint(&view);

            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_br_corner(&view, 0, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 2, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 2, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            // The transform saw the mapped source (A1) + each target.
            let seen = calls.borrow().clone();
            assert_eq!(
                seen,
                vec![
                    (CellAddr::new(0, 0), CellAddr::new(1, 0)),
                    (CellAddr::new(0, 0), CellAddr::new(2, 0)),
                ],
                "transform called with (modular source, target) for each swept cell"
            );
            // Committed TYPED (Int), not raw Text — the infer path.
            assert_eq!(
                model_int(view.model(), 1, 0),
                Some(101),
                "A2 = infer(\"101\")"
            );
            assert_eq!(
                model_int(view.model(), 2, 0),
                Some(102),
                "A3 = infer(\"102\")"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 5. SINGLE-AXIS — a mostly-horizontal drag fills the column band ONLY.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn fill_extends_single_dominant_axis_only() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(7)));
            let mut view = SheetView::new(model).with_fill_handle(true);
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            select_cell(&view, 0, 0);
            let _ = prepare_and_paint(&view);

            // Drag from A1's corner to C1 (three columns right, same row) —
            // horizontal is the dominant axis.
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_br_corner(&view, 0, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 0, 3);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 0, 3);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            // The row 0 band filled…
            assert_eq!(model_int(view.model(), 0, 1), Some(7), "B1 filled");
            assert_eq!(model_int(view.model(), 0, 2), Some(7), "C1 filled");
            assert_eq!(model_int(view.model(), 0, 3), Some(7), "D1 filled");
            // …and the cross (row) axis did NOT: A2 stays empty.
            assert_eq!(
                model_int(view.model(), 1, 0),
                None,
                "single-axis fill leaves the cross axis untouched (A2 empty)"
            );
            let b = view
                .selection_signal()
                .get()
                .bounding()
                .expect("a non-empty selection has a bound");
            assert_eq!(
                (b.r0, b.c0, b.r1, b.c1),
                (0, 0, Some(0), Some(3)),
                "selection covers the horizontal source ∪ target only"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// 6. HANDLE OFF — a press on the corner is NOT a grip engage; no cell replicates.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn no_fill_when_handle_disabled() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(5)));
            let mut view = SheetView::new(model); // handle OFF
            select_cell(&view, 0, 0);
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            let _ = prepare_and_paint(&view);

            // The same corner press + drag that would fill with the handle on.
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_br_corner(&view, 0, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 2, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = cell_center(&view, 2, 0);
                let p: openapp_geo::space::Point<openapp_geo::space::Committed> = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            // Nothing replicated — the press engaged ordinary body selection.
            assert_eq!(
                model_int(view.model(), 1, 0),
                None,
                "no fill when the handle is off — A2 stays empty"
            );
            assert_eq!(
                model_int(view.model(), 2, 0),
                None,
                "no fill when the handle is off — A3 stays empty"
            );
        });
    });
}
