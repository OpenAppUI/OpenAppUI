//! ══════════════════════════════════════════════════════════════════════════
//! p7-7-51 (GR6 / GR6-c) — BEHAVIORAL proof of the SheetView frozen-pane paint
//! split + header pointer routing.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The source-presence acceptance gates
//! (`behav_gr6_frozen_panes_paint.rs`, `behav_gr6_header_resize_select.rs`)
//! pin that the production FRAGMENTS are present. This file is the band-aid-
//! immune BEHAVIORAL companion the card's banners mandate as binding prose: it
//! drives the REAL `SheetView` paint + pointer path and asserts REAL observables
//! — captured `MockPainter` rect x for the frozen split, and REAL
//! `SparseGridModel::col_width` / `Selection2D::rects`/`contains` state for the
//! header routing — never a getter or return flag.
//!
//! Landed as a SEPARATE file (the p7-7-32/33 precedent) so the AP#15 witnesses
//! green UNEDITED by the production mechanism; this file is the AP#18-live
//! behavioral proof on both axes.
//!
//! ── AP#18 revert-replay (recorded) ──────────────────────────────────────────
//! - Frozen split: narrowing `SheetView::paint` to read only the `body` quadrant
//!   (or reverting to a single `GridWindow::compute` window) moves the frozen
//!   col-0 cell by `-offset.x` → `frozen_x0 == unscrolled_x0 - 200 != unscrolled_x0`
//!   and `frozen_x0 == body_x` → `frozen_col_pinned_body_scrolled` re-REDs.
//! - Divider→resize: dropping the `set_col_width` call → `col_width(C) == w0` →
//!   `divider_drag_writes_col_width` re-REDs.
//! - Row-header→select: routing into `Selection2D::click` instead of `select_row`
//!   → a 1×1 rect, `contains((R, huge_col)) == false` → `row_header_click_*`
//!   re-REDs.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_grid::engine::{Frozen, Selection2D};
use openapp_model::CellAddr;
use openapp_model::SparseGridModel;
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, MockPainter};

// The default axis extents SheetView constructs (sheet_view.rs constants).
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
// Header strip dims (sheet_view.rs COL_HEADER_HEIGHT / ROW_HEADER_WIDTH).
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;
// GR1 model col-width metadata defaults (openapp_model::grid).
const DEFAULT_COL_WIDTH_PUB: f32 = 80.0;
const COLUMN_MIN_WIDTH_PUB: f32 = 8.0;

// ── event dispatch helper (drive a synthetic pointer through Widget::handle) ─
fn dispatch<W: Widget + ?Sized>(scope: &SignalScope, w: &W, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

/// The x-origins of every DATA-CELL fill (`CELL_W × CELL_H`) painted in the
/// TOP visible row (smallest painted y). Header-strip fills are a different size
/// and are excluded, so this isolates the cells the frozen split places.
fn top_row_cell_xs(painter: &MockPainter) -> Vec<f32> {
    let cells: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = painter
        .calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|r| (r.size.width - CELL_W).abs() < 0.5 && (r.size.height - cell_h()).abs() < 0.5)
        .collect();
    let min_y = cells
        .iter()
        .map(|r| r.origin.y)
        .fold(f32::INFINITY, f32::min);
    cells
        .iter()
        .filter(|r| (r.origin.y - min_y).abs() < 0.5)
        .map(|r| r.origin.x)
        .collect()
}

// ════════════════════════════════════════════════════════════════════════════
// FROZEN-PANE PAINT SPLIT — the frozen leading column is painted PINNED while
// the body scrolls (captured MockPainter rect x oracle).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn frozen_col_pinned_body_scrolled() {
    let (unscrolled_x0, frozen_x0, body_x) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            let mut view = SheetView::new(model).frozen(Frozen::new(0, 1));
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 500.0,
                    height: 300.0,
                },
            };

            // (1) unscrolled paint — record the frozen col-0 cell's x.
            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(0.0, 0.0));
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds);
            let mock0 = paint_into_mock(&view, bounds);
            let xs0 = top_row_cell_xs(&mock0);
            let unscrolled_x0 = xs0.iter().cloned().fold(f32::INFINITY, f32::min);

            // (2) horizontal scroll — the body slides, the frozen column must not.
            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(200.0, 0.0));
            common::refresh_widget_geometry(&view, bounds);
            let mock200 = paint_into_mock(&view, bounds);
            let xs200 = top_row_cell_xs(&mock200);
            let frozen_x0 = xs200.iter().cloned().fold(f32::INFINITY, f32::min);
            let body_x = xs200.iter().cloned().fold(f32::NEG_INFINITY, f32::max);

            (unscrolled_x0, frozen_x0, body_x)
        })
    });

    // The frozen col-0 cell keeps its PINNED x under the 200px scroll.
    assert!(
        (frozen_x0 - unscrolled_x0).abs() < 0.5,
        "frozen col-0 must be PINNED: frozen_x0 ({frozen_x0}) must equal \
         unscrolled_x0 ({unscrolled_x0}) — a paint reading only `body` moves it \
         by -offset.x."
    );
    // The body IS scroll-translated — its cells do not coincide with the pinned
    // frozen column.
    assert!(
        (frozen_x0 - body_x).abs() > 0.5,
        "the body must be scroll-translated: a body cell's x ({body_x}) must \
         diverge from the pinned frozen column ({frozen_x0})."
    );
    // Positive control: the pinned column sits at the content origin (row-header
    // inset); the scroll did not drag it left.
    assert!(
        frozen_x0 >= ROW_HEADER_W,
        "the pinned frozen column should sit at the content origin \
         (at least the minimum {ROW_HEADER_W}); got {frozen_x0}."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// NO-FREEZE edge arm — with `Frozen::new(0,0)` every column is scroll-translated,
// identical to the p7-7-50 single-window path (guards against a split that always
// pins col-0).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn no_freeze_translates_every_column() {
    let (x0_unscrolled, x0_scrolled) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new()).frozen(Frozen::new(0, 0));
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 500.0,
                    height: 300.0,
                },
            };
            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(0.0, 0.0));
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds);
            let m0 = paint_into_mock(&view, bounds);
            let x0_unscrolled = top_row_cell_xs(&m0)
                .iter()
                .cloned()
                .fold(f32::INFINITY, f32::min);

            // A sub-column scroll (40 < CELL_W) keeps col 0 visible but drags it
            // left — so its painted x moves, proving nothing is pinned. (A
            // column-aligned scroll would just realign the NEXT column at the
            // left edge, masking the translation.)
            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(40.0, 0.0));
            common::refresh_widget_geometry(&view, bounds);
            let m1 = paint_into_mock(&view, bounds);
            let x0_scrolled = top_row_cell_xs(&m1)
                .iter()
                .cloned()
                .fold(f32::INFINITY, f32::min);
            (x0_unscrolled, x0_scrolled)
        })
    });
    // The leftmost visible cell's x shifts with the scroll — nothing is pinned.
    assert!(
        (x0_unscrolled - x0_scrolled - 40.0).abs() < 0.5,
        "no-freeze: with Frozen{{0,0}} col 0 must be scroll-translated by the \
         full 40px offset (x {x0_unscrolled} -> {x0_scrolled}), not pinned."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// HEADER DIVIDER DRAG → GR1 col-width write (REAL model.col_width oracle).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn divider_drag_writes_col_width() {
    // Column C = 3, a body column; press exactly on its trailing edge in the
    // column-header strip, move by +delta, release.
    const C: u32 = 3;
    const DELTA: f32 = 25.0;

    let (w0, wc, w_left, w_right) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 600.0,
                    height: 300.0,
                },
            };
            // One paint primes `last_paint_bounds` (the hit-test reads it).
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds);
            let painted = paint_into_mock(&view, bounds);
            let header_width = top_row_cell_xs(&painted)
                .into_iter()
                .fold(f32::INFINITY, f32::min);

            let w0 = view.model().col_width(C);
            // Trailing edge of C in content space == (C+1)*CELL_W; add the row-
            // header inset; y inside the column-header strip.
            let press_x = header_width + ((C + 1) as f32) * CELL_W;
            let press_y = COL_HEADER_H * 0.5;
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = press_x;
                    let __w606_input_1 = press_y;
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
            assert_eq!(
                dispatch(&scope, &view, &{
                    let __w606_input_0 = press_x + DELTA;
                    let __w606_input_1 = press_y;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(x, y),
                        modifiers: Modifiers::default(),
                    }
                    .build()
                }),
                EventResult::Handled
            );
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x + DELTA;
                let __w606_input_1 = press_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });

            let wc = view.model().col_width(C);
            let w_left = view.model().col_width(C - 1);
            let w_right = view.model().col_width(C + 1);
            (w0, wc, w_left, w_right)
        })
    });

    assert!(
        (w0 - DEFAULT_COL_WIDTH_PUB).abs() < 0.01,
        "pre-drag width should be the default ({DEFAULT_COL_WIDTH_PUB}); got {w0}"
    );
    assert!(
        (wc - (w0 + DELTA)).abs() < 0.01,
        "the +{DELTA} divider drag must write col_width(C) == w0 + delta \
         ({}); got {wc}",
        w0 + DELTA
    );
    // No OTHER column moved.
    assert!(
        (w_left - DEFAULT_COL_WIDTH_PUB).abs() < 0.01
            && (w_right - DEFAULT_COL_WIDTH_PUB).abs() < 0.01,
        "only column C resized: neighbours must stay default ({DEFAULT_COL_WIDTH_PUB}); \
         got left {w_left}, right {w_right}"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Interior header press (NOT a divider hot-zone) must NOT resize — guards a
// router that treats every header press as a resize.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn interior_header_press_does_not_resize() {
    const C: u32 = 3;
    let (w0, wc) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 600.0,
                    height: 300.0,
                },
            };
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds);
            let _ = paint_into_mock(&view, bounds);
            let w0 = view.model().col_width(C);
            // Press at the CENTRE of column C's header (far from any divider).
            let press_x = ROW_HEADER_W + (C as f32 + 0.5) * CELL_W;
            let press_y = COL_HEADER_H * 0.5;
            let r = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x;
                let __w606_input_1 = press_y;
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
                let __w606_input_0 = press_x + 30.0;
                let __w606_input_1 = press_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x + 30.0;
                let __w606_input_1 = press_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let wc = view.model().col_width(C);
            let _ = r;
            (w0, wc)
        })
    });
    assert!(
        (wc - w0).abs() < 0.01,
        "an interior header press is not a divider grab: col_width(C) must stay \
         {w0}; got {wc}"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Degenerate drag clamps to the MIN floor — a bad drag cannot collapse or
// non-finitize a column.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn degenerate_drag_clamps_to_min() {
    const C: u32 = 3;
    let wc = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 600.0,
                    height: 300.0,
                },
            };
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds);
            let _ = paint_into_mock(&view, bounds);
            let press_x = ROW_HEADER_W + ((C + 1) as f32) * CELL_W;
            let press_y = COL_HEADER_H * 0.5;
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x;
                let __w606_input_1 = press_y;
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
            // Drag far LEFT — new width would be strongly negative.
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x - 400.0;
                let __w606_input_1 = press_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = press_x - 400.0;
                let __w606_input_1 = press_y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            view.model().col_width(C)
        })
    });
    assert!(
        wc.is_finite() && wc >= COLUMN_MIN_WIDTH_PUB - 0.01,
        "a degenerate drag must clamp to the MIN floor ({COLUMN_MIN_WIDTH_PUB}); \
         got {wc}"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// ROW-HEADER CLICK → GR2 whole-row selection (REAL Selection2D rects/contains).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn row_header_click_selects_whole_row() {
    const R: usize = 4;
    let sel: Selection2D = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 600.0,
                    height: 400.0,
                },
            };
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds);
            let _ = paint_into_mock(&view, bounds);
            // Click inside the row-header strip (x < ROW_HEADER_W) at row R's band.
            let click_x = ROW_HEADER_W * 0.5;
            let click_y = COL_HEADER_H + (R as f32 + 0.5) * cell_h();
            let r = dispatch(&scope, &view, &{
                let __w606_input_0 = click_x;
                let __w606_input_1 = click_y;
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
            assert_eq!(r, EventResult::Handled);
            view.selection_signal().get()
        })
    });

    // Exactly ONE whole-row rect for row R.
    assert_eq!(
        sel.rects().len(),
        1,
        "one whole-row rect, got {:?}",
        sel.rects()
    );
    let rect = sel.rects()[0];
    assert_eq!(rect.r0 as usize, R, "top corner is row R");
    assert_eq!(
        rect.r1.map(|r1| r1 as usize),
        Some(R),
        "bottom corner is row R"
    );
    assert_eq!(rect.c0, 0, "left corner is col 0");
    assert_eq!(
        rect.c1, None,
        "the whole-row rect spans the whole column axis (an open far edge)"
    );
    // A far column of row R is selected; the next row is not.
    assert!(
        sel.contains(CellAddr {
            row: R as u32,
            col: 1_000_000
        }),
        "a whole-row selection covers every column of row R"
    );
    assert!(
        !sel.contains(CellAddr {
            row: R as u32 + 1,
            col: 0
        }),
        "the whole-row selection does not spill into row R+1"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// A SECOND row-header click REPLACES — the selection does not accumulate.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn second_row_header_click_replaces() {
    let sel: Selection2D = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 600.0,
                    height: 400.0,
                },
            };
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds);
            let _ = paint_into_mock(&view, bounds);
            let click = |r: usize| {
                (
                    ROW_HEADER_W * 0.5,
                    COL_HEADER_H + (r as f32 + 0.5) * cell_h(),
                )
            };
            let (x1, y1) = click(4);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = x1;
                let __w606_input_1 = y1;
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
            let (x2, y2) = click(7);
            let _ = dispatch(&scope, &view, &{
                let __w606_input_0 = x2;
                let __w606_input_1 = y2;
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
            view.selection_signal().get()
        })
    });
    assert_eq!(
        sel.rects().len(),
        1,
        "a second row-header click REPLACES: exactly one rect, got {:?}",
        sel.rects()
    );
    assert_eq!(
        sel.rects()[0].r0,
        7,
        "the surviving rect is the last-clicked row"
    );
}
