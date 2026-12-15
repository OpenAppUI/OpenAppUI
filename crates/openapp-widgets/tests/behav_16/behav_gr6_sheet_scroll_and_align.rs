//! ══════════════════════════════════════════════════════════════════════════
//! SheetView WHEEL SCROLL + NUMERIC RIGHT-ALIGN (owner branch addendum,
//! 2026-08-02) — behavioral witness, authored RED-FIRST on `sheetview-v02`.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Two owner-reported live gaps:
//!   1. **Wheel/trackpad scroll did nothing** — `SheetView::handle` had no
//!      `UiEvent::Scroll` arm, so the only scroll drivers were the keyboard
//!      cursor's scroll-follow and a programmatic `controller().offset` write.
//!      Contract: a Scroll delta translates the shared offset per the event's
//!      documented axes (positive `delta_y` = down ⇒ offset.y grows), clamped
//!      at the 0 origin, marking paint-dirty.
//!   2. **Numeric cells left-aligned** — spreadsheet convention is numbers
//!      right-aligned, text left-aligned. Contract: `Int`/`Float` cell text
//!      right-aligns to `cell right − CELL_TEXT_PADDING` (measured via the
//!      paragraph's own intrinsic width — the same shaping the paint uses);
//!      `Text` cells keep the left `CELL_TEXT_PADDING` origin.

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::{PaintCacheKey, Paragraph};
use openapp_platform::EventResult;
use openapp_signals::SignalScope;
use openapp_style::ComputedStyle;
use openapp_text::LaidOutParagraph;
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
const CELL_TEXT_PADDING: f32 = 4.0;
const CELL_FONT_SIZE: f32 = 13.0;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.75
}

fn bounds(w: f32, h: f32) -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Mount `build` at 500 × 300 (the window's top-left) through the real
/// runtime (w5-14a: the grid is a declared scroll viewport the runtime drives)
/// and hand back its controller.
fn mounted_sheet(
    build: impl FnOnce() -> SheetView + 'static,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    openapp_widgets::ScrollController,
) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    let h = common::mount_at(
        Size {
            width: 600.0,
            height: 400.0,
        },
        Size {
            width: 500.0,
            height: 300.0,
        },
        move || {
            let view = build();
            *sink.borrow_mut() = Some(view.controller().clone());
            view
        },
    );
    let scroll = slot.borrow_mut().take().expect("the sheet was built");
    (h, scroll)
}

// ════════════════════════════════════════════════════════════════════════════
// WHEEL SCROLL
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn wheel_scroll_translates_the_offset_both_axes() {
    on_main(|| {
        // w5-14a: the grid's wheel is the runtime's declared-viewport step —
        // the sheet is mounted and the wheel dispatched.
        let (mut h, scroll) = mounted_sheet(|| SheetView::new(SparseGridModel::new()));
        assert_eq!(
            common::wheel(&mut h, Point::new(200.0, 150.0), 30.0, 100.0),
            EventResult::Handled,
            "a Scroll over the sheet must be Handled (there was no arm at all)"
        );
        let off = scroll.offset_signal().get();
        assert!(
            approx(off.x, 30.0) && approx(off.y, 100.0),
            "positive deltas translate the offset (right/down); got {off:?}"
        );

        // A second delta accumulates.
        let _ = common::wheel(&mut h, Point::new(200.0, 150.0), 0.0, 60.0);
        let off = scroll.offset_signal().get();
        assert!(approx(off.y, 160.0), "deltas accumulate; got {off:?}");
    });
}

#[test]
fn wheel_scroll_clamps_at_the_origin() {
    on_main(|| {
        let (mut h, scroll) = mounted_sheet(|| SheetView::new(SparseGridModel::new()));
        let _ = common::wheel(&mut h, Point::new(200.0, 150.0), 10.0, 10.0);
        let _ = common::wheel(&mut h, Point::new(200.0, 150.0), -500.0, -500.0);
        let off = scroll.offset_signal().get();
        assert!(
            approx(off.x, 0.0) && approx(off.y, 0.0),
            "scrolling past the origin clamps to (0,0); got {off:?}"
        );
    });
}

/// w5-14a — the wheel stops at the grid's END exactly where the drag
/// autoscroll stops: `total extent − the scroll viewport` per axis — the body
/// (the bounds less the row / column headers) less, on the vertical axis, the
/// band the overflowing columns' Interactive strip reserves (w5-115). Before
/// the one mechanism the wheel had no far clamp (it scrolled past the last
/// row and column into nothing) while the autoscroll clamped; since w5-115 the
/// autoscroll steps through the same `clamp_scroll_offset` over the
/// controller's extents (conf_6
/// `no_banded_viewport_clamps_its_offset_with_its_own_bounds_math`).
#[test]
fn wheel_stops_at_the_grid_end_where_autoscroll_stops() {
    on_main(|| {
        let (mut h, scroll) = mounted_sheet(|| {
            SheetView::new(SparseGridModel::new())
                .row_axis(openapp_grid::engine::AxisMetrics::new(40, cell_h()))
                .col_axis(openapp_grid::engine::AxisMetrics::new(10, CELL_W))
        });
        let _ = common::wheel(&mut h, Point::new(200.0, 150.0), 1.0e6, 1.0e6);
        let off = scroll.offset_signal().get();
        // The one clamp's bound: 10 × 80 − (500 − 44), and 40 × 20 − (300 − 22
        // − the band) — the 800 px of columns overflow the 456 px body.
        let band = scroll.horizontal_bar_band();
        let (max_x, max_y) = (
            10.0 * CELL_W - (500.0 - ROW_HEADER_W),
            40.0 * cell_h() - (300.0 - COL_HEADER_H - band),
        );
        assert!(
            band > 0.0 && approx(off.x, max_x) && approx(off.y, max_y),
            "a wheel past the end stops at the one clamp's bound ({max_x}, {max_y}) — the band {band} is the \
             overflowing columns' strip's; got {off:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
// NUMERIC RIGHT-ALIGN
// ════════════════════════════════════════════════════════════════════════════

/// The paragraph-record origin for the cell text whose exact string is `text`.
fn text_origin(m: &MockPainter, text: &str) -> Option<Point<openapp_geo::space::Committed>> {
    let color = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
    // A cell value is CONTENT (card `w5-74`): its key carries the kind.
    let key: Option<PaintCacheKey> = LaidOutParagraph::from_simple_string(
        text,
        CELL_FONT_SIZE,
        color,
        openapp_geo::LayoutDirection::Ltr,
    )
    .with_text_kind(openapp_paint::TextKind::Content)
    .cache_key();
    m.paragraph_records()
        .iter()
        .find(|r| r.cache_key == key)
        .map(|r| r.origin)
}

/// Intrinsic width of the shaped cell text — the same measurement paint uses.
fn text_width(text: &str) -> f32 {
    let color = ComputedStyle::root_default().ink(&openapp_style::Theme::light());
    LaidOutParagraph::from_simple_string(
        text,
        CELL_FONT_SIZE,
        color,
        openapp_geo::LayoutDirection::Ltr,
    )
    .intrinsic_size()
    .width
}

#[test]
fn numbers_right_align_text_left_aligns() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(742)));
            model.set_cell(
                CellAddr::new(1, 0),
                CellContent::Value(CellValue::Float(3.5)),
            );
            model.set_cell(
                CellAddr::new(2, 0),
                CellContent::Value(CellValue::Text("ab".to_string())),
            );
            let mut view = SheetView::new(model);
            let _ = scope; // silence if unused
            let _geometry_view = common::prepare_widget_geometry(&mut view, bounds(500.0, 300.0));
            let m = paint_into_mock(&view, bounds(500.0, 300.0));

            let header_width = view.header_bands_for_test().0;
            let cell_right = header_width + CELL_W - CELL_TEXT_PADDING;

            let int_origin = text_origin(&m, "742").expect("Int cell text painted");
            assert!(
                approx(int_origin.x + text_width("742"), cell_right),
                "an Int cell right-aligns: text right edge at cell right − padding \
                 (origin {int_origin:?}, width {}, want right edge {cell_right})",
                text_width("742")
            );

            let float_origin = text_origin(&m, "3.5").expect("Float cell text painted");
            assert!(
                approx(float_origin.x + text_width("3.5"), cell_right),
                "a Float cell right-aligns (origin {float_origin:?})"
            );

            let text_origin_ab = text_origin(&m, "ab").expect("Text cell text painted");
            assert!(
                approx(text_origin_ab.x, header_width + CELL_TEXT_PADDING),
                "a Text cell keeps the left padding origin (origin {text_origin_ab:?})"
            );

            // Row sanity: each landed in its own row band.
            assert!(int_origin.y < COL_HEADER_H + cell_h());
            assert!(float_origin.y >= COL_HEADER_H + cell_h());
        });
    });
}
