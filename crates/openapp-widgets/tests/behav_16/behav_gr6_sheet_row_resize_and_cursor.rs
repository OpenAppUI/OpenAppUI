//! SheetView ROW RESIZE + RESIZE-AFFORDANCE CURSORS (V02-D, owner live-play round
//! 2) — behavioral witness.
//!
//! The row-axis MIRROR of the col-resize story, plus the resize-affordance cursor
//! that made both drags discoverable:
//!
//!  • **Cursor affordance (ruling 3 + 4c).** `SheetView::cursor_icon` advertises
//!    `EwResize` over a COLUMN-header divider hot-zone and `NsResize` over a
//!    ROW-header divider hot-zone; `None` over a plain cell. Reuses the SAME
//!    `divider_col_at`/`divider_row_at` the drag-engage arm reads (the TableView
//!    #21 cursor↔hit↔paint contract).
//!  • **Row-resize routing (ruling 4a–c).** A row-header-divider drag routes into
//!    GR1's `set_row_height` metadata write, mirrored into the shared row axis so
//!    the resize becomes VISIBLE geometry: cells, horizontal gridlines, AND
//!    row-number labels move TOGETHER (they all read the one mirrored axis).
//!  • **Frozen-aware hit translation.** A row-divider press past the pinned prefix
//!    resolves the SCROLL-TRANSLATED absolute row, not the on-screen slot.
//!
//! Every observable is REAL model state (`row_height`) or REAL paint geometry
//! (gridline / label records off a `MockPainter`) — never a return value proxy.
//!
//! AP#18: reverting the `set_row_height` route (drag no longer writes), the axis
//! mirror (`set_extent` — geometry no longer tracks), or the cursor_icon impl
//! (cursor falls back to `None`) re-REDs the matching arm.

#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_grid::engine::Frozen;
use openapp_model::SparseGridModel;
use openapp_paint::test_support::mock::ParagraphRecord;
use openapp_paint::{PaintCacheKey, Paragraph};
use openapp_platform::{CursorIcon, EventResult, Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_style::ComputedStyle;
use openapp_text::LaidOutParagraph;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::SheetView;

#[allow(unused_imports)]
use crate::common;
use common::{
    on_main, paint_into_mock, prepare_widget_geometry, refresh_widget_geometry, MockPainter,
};

// ── Constants — MUST mirror sheet_view.rs (the witness pins the exact geometry).
const CELL_W: f32 = 80.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn cell_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const COL_HEADER_H: f32 = 22.0;
const ROW_HEADER_W: f32 = 44.0;
const HEADER_LABEL_FONT_SIZE: f32 = 11.0;
const GRIDLINE_THICKNESS: f32 = 1.0;
/// The stock sheet row (the cells' content size — the stock Small value — × the
/// density).
fn default_row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// A model resize override equal to `b` (card `w3-24`: the model answers the
/// override only; an un-resized row has no model height).
fn override_is(a: Option<f32>, b: f32) -> bool {
    a.is_some_and(|a| approx(a, b))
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

/// Body cell HORIZONTAL gridlines: `height ≈ GRIDLINE_THICKNESS`, `width ≈
/// CELL_W`. Returns each line's boundary y = bottom edge.
fn body_hline_boundaries(m: &MockPainter) -> Vec<f32> {
    m.calls
        .iter()
        .filter_map(|c| c.rect())
        .filter(|r| approx(r.size.height, GRIDLINE_THICKNESS) && approx(r.size.width, CELL_W))
        .map(|r| r.origin.y + r.size.height)
        .collect()
}

fn label_key(text: &str) -> Option<PaintCacheKey> {
    let color = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
    LaidOutParagraph::from_simple_string(
        text,
        HEADER_LABEL_FONT_SIZE,
        color,
        openapp_geo::LayoutDirection::Ltr,
    )
    .cache_key()
}

/// Row-header label records — `origin.x` inside the left strip and below the
/// column-header band.
fn row_header_labels(m: &MockPainter) -> Vec<ParagraphRecord> {
    m.paragraph_records()
        .iter()
        .filter(|r| r.origin.x >= 0.0 && r.origin.x < ROW_HEADER_W && r.origin.y >= COL_HEADER_H)
        .cloned()
        .collect()
}

fn find_label<'a>(labels: &'a [ParagraphRecord], text: &str) -> Option<&'a ParagraphRecord> {
    let key = label_key(text);
    assert!(
        key.is_some(),
        "reference label `{text}` must stamp a cache_key"
    );
    labels.iter().find(|r| r.cache_key == key)
}

// ── event dispatch helpers ───────────────────────────────────────────────────
fn dispatch<W: Widget + ?Sized>(
    scope: &SignalScope,
    w: &W,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

// ════════════════════════════════════════════════════════════════════════════
// RULING 3 + 4c — the resize-affordance cursor.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cursor_is_ew_resize_over_a_column_divider() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 300.0));
            let _ = paint_into_mock(&view, bounds(600.0, 300.0));
            // Column 2's trailing edge in the column-header strip.
            let x = view.header_bands_for_test().0 + 3.0 * CELL_W; // 284
            let y = COL_HEADER_H * 0.5; // 11 — inside the col header strip
            assert_eq!(
                view.cursor_icon(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    x, y
                )),
                Some(CursorIcon::EwResize),
                "the cursor over a column-header divider must be EwResize"
            );
        });
    });
}

#[test]
fn cursor_is_ns_resize_over_a_row_divider() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 300.0));
            let _ = paint_into_mock(&view, bounds(600.0, 300.0));
            // Row 2's trailing (bottom) edge in the row-header strip.
            let x = ROW_HEADER_W * 0.5; // 22 — inside the row header strip
            let y = COL_HEADER_H + 3.0 * cell_h(); // 82
            assert_eq!(
                view.cursor_icon(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    x, y
                )),
                Some(CursorIcon::NsResize),
                "the cursor over a row-header divider must be NsResize"
            );
        });
    });
}

#[test]
fn cursor_is_none_over_a_plain_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 300.0));
            let _ = paint_into_mock(&view, bounds(600.0, 300.0));
            // Deep inside a body cell — not a header strip, not a divider band.
            assert_eq!(
                view.cursor_icon(openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    120.0, 130.0
                )),
                None,
                "the cursor over a plain body cell must be None (no resize affordance)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// RULING 4 — row-resize routing + visible geometry.
// ════════════════════════════════════════════════════════════════════════════

/// Drive a row-header-divider drag on row `row` by `+delta` px through the
/// widget's pointer path. The press lands on `row`'s trailing (bottom) edge in the
/// row-header strip.
fn drag_row_divider(scope: &SignalScope, view: &SheetView, row: u32, delta: f32) {
    let press_x = ROW_HEADER_W * 0.5;
    let press_y = COL_HEADER_H + (row + 1) as f32 * cell_h();
    assert_eq!(
        dispatch(scope, view, &{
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
        EventResult::Handled,
        "the row-divider press must engage the resize drag"
    );
    let _ = dispatch(scope, view, &{
        let __w606_input_0 = press_x;
        let __w606_input_1 = press_y + delta;
        let x: f32 = __w606_input_0;
        let y: f32 = __w606_input_1;
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(x, y),
            modifiers: Modifiers::default(),
        }
        .build()
    });
    let _ = dispatch(scope, view, &{
        let __w606_input_0 = press_x;
        let __w606_input_1 = press_y + delta;
        let x: f32 = __w606_input_0;
        let y: f32 = __w606_input_1;
        openapp_platform::input_recipe::MouseUp {
            pos: openapp_geo::space::Point::new(x, y),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
}

#[test]
fn row_divider_drag_writes_row_height_metadata_only_for_that_row() {
    const R: u32 = 2;
    const DELTA: f32 = 30.0;
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 300.0));
            let _ = paint_into_mock(&view, bounds(600.0, 300.0));
            // An un-resized row has no model height; its view sizes it — the
            // drag starts from the height the row SHOWS.
            assert_eq!(view.model().row_height(R), None);
            let h0 = default_row_height();

            drag_row_divider(&scope, &view, R, DELTA);
            refresh_widget_geometry(&view, bounds(600.0, 300.0));

            assert!(
                override_is(view.model().row_height(R), h0 + DELTA),
                "the drag must write row {R}'s new height ({}) into GR1 metadata; got {:?}",
                h0 + DELTA,
                view.model().row_height(R)
            );
            // No OTHER row moved (no override written).
            assert_eq!(
                view.model().row_height(1),
                None,
                "row 1 must be untouched by a resize of row {R}"
            );
            assert_eq!(
                view.model().row_height(3),
                None,
                "row 3 must be untouched by a resize of row {R}"
            );
        });
    });
}

#[test]
fn row_resize_moves_gridlines_and_labels_together() {
    const R: u32 = 2;
    const DELTA: f32 = 30.0;
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut view = SheetView::new(SparseGridModel::new());
            let b = bounds(600.0, 400.0);
            let _geometry = prepare_widget_geometry(&mut view, b);
            let _ = paint_into_mock(&view, b);
            drag_row_divider(&scope, &view, R, DELTA);
            refresh_widget_geometry(&view, bounds(600.0, 300.0));

            refresh_widget_geometry(&view, b);
            let m = paint_into_mock(&view, b);

            // (cells + gridlines) — row R's bottom boundary shifted down by DELTA;
            // rows below shift too, and the OLD boundary is gone.
            // Pre-resize row-2 bottom boundary = 22 + 3*20 = 82 → now 112.
            let hys = body_hline_boundaries(&m);
            let want_r = COL_HEADER_H + (R + 1) as f32 * cell_h() + DELTA; // 112
            let want_next = want_r + cell_h(); // 132
            let old_r = COL_HEADER_H + (R + 1) as f32 * cell_h(); // 82
            assert!(
                hys.iter().any(|y| approx(*y, want_r)),
                "after a +{DELTA} resize of row {R}, its trailing gridline must move to \
                 y={want_r}; got {hys:?}"
            );
            assert!(
                hys.iter().any(|y| approx(*y, want_next)),
                "the row after the resized one must track to y={want_next}; got {hys:?}"
            );
            assert!(
                !hys.iter().any(|y| approx(*y, old_r)),
                "the pre-resize boundary y={old_r} must NOT survive the resize; got {hys:?}"
            );

            // (labels) — the row-number label for row 3 (1-based "4"), BELOW the
            // resized row, moved DOWN by DELTA (labels track the same axis).
            let labels = row_header_labels(&m);
            let lbl = find_label(&labels, "4")
                .unwrap_or_else(|| panic!("row-header band must paint `4`; got {labels:?}"));
            // Pre-resize row-3 band top = 22 + 3*20 = 82; after resize +DELTA.
            let want_top = COL_HEADER_H + 3.0 * cell_h() + DELTA; // 112
            assert!(
                lbl.origin.y >= want_top - 0.5 && lbl.origin.y < want_top + cell_h(),
                "the `4` label must move DOWN with the resize to row-3's new band \
                 (top {want_top}); got y={}",
                lbl.origin.y
            );
        });
    });
}

#[test]
fn row_divider_hit_is_frozen_and_scroll_aware() {
    const DELTA: f32 = 25.0;
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 2 frozen rows pinned; body scrolled DOWN by 3 rows.
            let mut view = SheetView::new(SparseGridModel::new()).frozen(Frozen::new(2, 0));
            view.controller()
                .offset_for_test_set(openapp_geo::space::Point::new(
                    // w7-15c R2 test door: detached sheet: no engine commit, so no extents for a clamp
                    0.0,
                    3.0 * cell_h(),
                ));
            let _geometry = prepare_widget_geometry(&mut view, bounds(600.0, 400.0));
            let _ = paint_into_mock(&view, bounds(600.0, 400.0));

            // The first BODY row shown past the 2-row pinned prefix (screen y just
            // below the pinned band, offset.y = 60) is absolute row 5; its trailing
            // divider sits at screen y = COL_HEADER_H + pinned(40) + `cell_h()` = 82.
            let press_x = ROW_HEADER_W * 0.5;
            let press_y = COL_HEADER_H + 2.0 * cell_h() + cell_h(); // 82

            drag_row_divider_at(&scope, &view, press_x, press_y, DELTA);
            refresh_widget_geometry(&view, bounds(600.0, 400.0));

            // The SCROLL-TRANSLATED absolute row 5 was resized — NOT the naive
            // on-screen slot (row 3, which a non-frozen-aware impl would target).
            assert!(
                override_is(view.model().row_height(5), default_row_height() + DELTA),
                "the frozen-aware hit must resize the scroll-translated absolute row 5; \
                 got row_height(5)={:?}",
                view.model().row_height(5)
            );
            assert!(
                view.model().row_height(3).is_none(),
                "the naive on-screen slot (row 3) must NOT be the resize target — a \
                 non-frozen-aware hit would wrongly resize it"
            );
        });
    });
}

/// Drive a row-divider drag from an explicit press point (frozen/scroll cases).
fn drag_row_divider_at(scope: &SignalScope, view: &SheetView, x: f32, y: f32, delta: f32) {
    assert_eq!(
        dispatch(scope, view, &{
            let __w606_input_0 = x;
            let __w606_input_1 = y;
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
        "the row-divider press must engage the resize drag"
    );
    let _ = dispatch(scope, view, &{
        let __w606_input_0 = x;
        let __w606_input_1 = y + delta;
        let x: f32 = __w606_input_0;
        let y: f32 = __w606_input_1;
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(x, y),
            modifiers: Modifiers::default(),
        }
        .build()
    });
    let _ = dispatch(scope, view, &{
        let __w606_input_0 = x;
        let __w606_input_1 = y + delta;
        let x: f32 = __w606_input_0;
        let y: f32 = __w606_input_1;
        openapp_platform::input_recipe::MouseUp {
            pos: openapp_geo::space::Point::new(x, y),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build()
    });
}

#[test]
fn geometry_before_paint_row_resize_and_paint_independence() {
    on_main(|| {
        let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let view = rt.scope_run(|| SheetView::new(SparseGridModel::new()));
        let (root, _) = rt.insert_dyn_scoped(Box::new(view));
        rt.set_root(root);
        rt.layout(Size {
            width: 600.0,
            height: 300.0,
        });
        // The stock sheet row (content size × density).
        let y0 = COL_HEADER_H + 3.0 * cell_h();
        let y1 = y0 + 30.0;
        rt.dispatch_event(&{
            let __w606_input_0 = 22.0;
            let __w606_input_1 = y0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::default(),
            }
            .build()
        });
        assert_eq!(rt.last_resolved_cursor(), CursorIcon::NsResize);
        rt.dispatch_event(&{
            let __w606_input_0 = 22.0;
            let __w606_input_1 = y0;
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
        rt.dispatch_event(&{
            let __w606_input_0 = 22.0;
            let __w606_input_1 = y1;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::default(),
            }
            .build()
        });
        rt.dispatch_event(&{
            let __w606_input_0 = 22.0;
            let __w606_input_1 = y1;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        rt.dispatch_event(&{
            let __w606_input_0 = 22.0;
            let __w606_input_1 = y1;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::default(),
            }
            .build()
        });
        assert_eq!(rt.last_resolved_cursor(), CursorIcon::NsResize);
        rt.dispatch_event(&{
            let __w606_input_0 = 22.0;
            let __w606_input_1 = y0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::default(),
            }
            .build()
        });
        assert_eq!(
            rt.last_resolved_cursor(),
            CursorIcon::Default,
            "old boundary is inside resized row"
        );
        rt.paint(&mut MockPainter::new());
        rt.dispatch_event(&{
            let __w606_input_0 = 22.0;
            let __w606_input_1 = y0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(x, y),
                modifiers: Modifiers::default(),
            }
            .build()
        });
        assert_eq!(
            rt.last_resolved_cursor(),
            CursorIcon::Default,
            "paint cannot change regional classification"
        );
    });
}
