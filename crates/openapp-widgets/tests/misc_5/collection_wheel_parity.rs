//! **Card A (collection-parity) — WHEEL / TRACKPAD SCROLL PARITY across the
//! self-viewport-bounded collection widgets, via a SINGLE shared SSOT.**
//!
//! Before this card only `ListView` handled `UiEvent::Scroll`; `TableView` and
//! a standalone-bounded `VirtualList` silently did nothing on a mouse wheel /
//! trackpad swipe. Since w5-14a every self-bounded sibling DECLARES its
//! viewport at mount (`MountCtx::scroll_viewport`, `EdgePolicy::Chain`) and the
//! runtime's one wheel step drives it. This witness pins that parity
//! behaviorally: each widget is MOUNTED, a real wheel is dispatched through the
//! runtime, and the bound controller `offset` plus the returned `EventResult`
//! are asserted — never a source string.
//!
//! ## What each arm pins
//!
//! - **TableView** — a wheel over the committed bounds advances `offset.y`;
//!   saturates at the clamp (`max_y = content − viewport`); is `Ignored` at the
//!   bottom edge (so it BUBBLES to an enclosing scroller); is `Ignored` when the
//!   pointer is outside the table; is `Ignored` on a non-overflowing table.
//!   Dropping the TableView's declaration re-REDs the advance / saturate arms.
//! - **VirtualList standalone** (`parent_offset_windowing = false`) — a wheel
//!   advances its OWN scroll offset. Dropping its declaration (or its
//!   paint-time metric commit) re-REDs the advance arm.
//! - **VirtualList windowed** (`parent_offset_windowing = true`) — a wheel is
//!   `Ignored` (it BUBBLES to the wrapping `ScrollArea` that owns the shared
//!   offset), EVEN when the clamp window is live. Declaring a windowed list's
//!   viewport re-REDs this arm.
//! - **ListView regression** — the same step keeps the wheel byte-identical
//!   (advance + outside-bounds bubble).

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_model::{
    ColumnSpec, ColumnWidth, ListChange, ListModel, Notifier, TableChange, TableModel,
};
use openapp_widget::{EventResult, PaintCtx, Renderable, Widget};
use openapp_widgets::{list_view, table_view, virtual_list, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 20.0;
/// `TableView`'s baked header band height (`table_view.rs` `HEADER_HEIGHT`).
/// The TableView sticky header band: the Small label's R15 line box + 15, never
/// under 28 (`table_view.rs` `table_header_height`; public reader `TableView::header_height`).
fn header_h() -> f32 {
    28.0_f32.max(crate::common::line_box(openapp_style::Theme::light().type_scale.small) + 15.0)
}
/// Rows that overflow: `30 * 20 = 600` of content.
const ROWS: usize = 30;

// ─────────────────────────────────────────────────────────────────────────
// Shared leaf helpers
// ─────────────────────────────────────────────────────────────────────────

/// A trivial leaf row/cell widget (paints nothing — the parity witness is about
/// the controller offset, not the ink).
struct Plain;
impl Renderable for Plain {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Plain {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// The window the fixtures mount in (the widget sits in its top-left corner).
const WIN: Size = Size {
    width: 600.0,
    height: 600.0,
};

/// Mount `build` at `bounds` through the real runtime (w5-14a: the wheel is
/// the runtime's declared-viewport step, not `Widget::handle`).
fn mounted<W: Widget + 'static>(
    bounds: Rect,
    build: impl FnOnce() -> W + 'static,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    openapp_widgets_testkit::mount_at(WIN, bounds.size, build)
}

/// One bare wheel notch at `pos` through the real dispatcher.
fn wheel(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    pos: Point,
    delta_y: f32,
) -> EventResult {
    openapp_widgets_testkit::wheel(h, pos, 0.0, delta_y)
}

// ─────────────────────────────────────────────────────────────────────────
// A test-local `ListModel` (fixed vec, real `ListSubstrate` channel).
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct VecList {
    items: Rc<Vec<u32>>,
    notifier: Notifier<ListChange>,
}
impl VecList {
    fn new(n: usize) -> Self {
        Self {
            items: Rc::new((0..n as u32).collect()),
            notifier: Notifier::<ListChange>::new(),
        }
    }
}
impl ListModel for VecList {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.items.len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.items.get(index).copied()
    }
}

impl openapp_model::ModelPublisher for VecList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// A test-local `TableModel` (fixed row count, single column).
// ─────────────────────────────────────────────────────────────────────────

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

#[derive(Clone)]
struct TableRows {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl TableRows {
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
impl TableModel for TableRows {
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

impl openapp_model::ModelPublisher for TableRows {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// A widget rect at the origin, `width` wide and `height` tall.
fn rect(width: f32, height: f32) -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size { width, height },
    }
}

// ═════════════════════════════════════════════════════════════════════════
// TableView
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn table_view_wheel_advances_offset() {
    // 30 rows * 20 = 600 content; body viewport = 200 → max_y = 400.
    let bounds = rect(200.0, header_h() + 200.0);
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            table_view(TableRows::new(ROWS))
                .row_height(ROW_H)
                .scroll(c)
                .cell_template(|_row, _col, _item: &usize| Plain)
        });

        let result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Handled,
        "a wheel over a scrollable TableView is Handled"
    );
    assert_eq!(
        offset_y, 50.0,
        "the wheel delta must advance the TableView controller's offset.y by 50 \
         (the runtime's declared-viewport step). A TableView that declares no \
         viewport leaves this at 0 and re-REDs here."
    );
}

#[test]
fn table_view_wheel_saturates_at_the_bottom_clamp() {
    let bounds = rect(200.0, header_h() + 200.0); // max_y = 400
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            table_view(TableRows::new(ROWS))
                .row_height(ROW_H)
                .scroll(c)
                .cell_template(|_row, _col, _item: &usize| Plain)
        });

        // A huge delta must saturate at max_y, not overshoot.
        let result = wheel(&mut h, Point::new(10.0, 100.0), 100_000.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(result, EventResult::Handled);
    assert_eq!(
        offset_y, 400.0,
        "an over-large wheel delta must clamp at max_y = content(600) − viewport(200) = 400"
    );
}

#[test]
fn table_view_wheel_at_bottom_edge_is_ignored() {
    let bounds = rect(200.0, header_h() + 200.0); // max_y = 400
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            table_view(TableRows::new(ROWS))
                .row_height(ROW_H)
                .scroll(c)
                .cell_template(|_row, _col, _item: &usize| Plain)
        });

        // Park at the very bottom (offset.y = max_y = 400).
        controller.scroll_to_bottom();

        let result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "a wheel that cannot move the clamped offset (already at the bottom edge) \
         must be Ignored so it BUBBLES to an enclosing scroller"
    );
    assert_eq!(
        offset_y, 400.0,
        "the offset must be unchanged at the bottom edge"
    );
}

#[test]
fn table_view_wheel_outside_bounds_is_ignored() {
    let bounds = rect(200.0, header_h() + 200.0);
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            table_view(TableRows::new(ROWS))
                .row_height(ROW_H)
                .scroll(c)
                .cell_template(|_row, _col, _item: &usize| Plain)
        });

        // y = 500 is well past the widget's 228px height.
        let result = wheel(&mut h, Point::new(10.0, 500.0), 50.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "a wheel whose pointer is outside the table must be Ignored"
    );
    assert_eq!(
        offset_y, 0.0,
        "an outside-bounds wheel must not move the offset"
    );
}

#[test]
fn table_view_wheel_on_non_overflowing_table_is_ignored() {
    // 2 rows * 20 = 40 content < 200 viewport → max_y = 0 (no scroll range).
    let bounds = rect(200.0, header_h() + 200.0);
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            table_view(TableRows::new(2))
                .row_height(ROW_H)
                .scroll(c)
                .cell_template(|_row, _col, _item: &usize| Plain)
        });

        let result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "a wheel on a table whose content fits the viewport must be Ignored (bubbles)"
    );
    assert_eq!(offset_y, 0.0, "a non-overflowing table's offset stays at 0");
}

// ═════════════════════════════════════════════════════════════════════════
// VirtualList
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn virtual_list_standalone_wheel_advances_offset() {
    // 30 rows * 20 = 600 content; viewport = 200 → max_y = 400.
    let bounds = rect(200.0, 200.0);
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(c)
        });

        let result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Handled,
        "a wheel over a standalone bounded VirtualList is Handled"
    );
    assert_eq!(
        offset_y, 50.0,
        "the wheel delta must advance the standalone VirtualList's own offset.y by 50. \
         A VirtualList with no `handle` (trait-default Ignored) leaves this at 0 and \
         re-REDs here."
    );
}

#[test]
fn virtual_list_windowed_wheel_is_ignored_and_bubbles() {
    // parent_offset_windowing = true → the wrapping ScrollArea owns the offset +
    // the wheel. Even with a LIVE clamp window (metrics set below), the wheel
    // must be Ignored so it bubbles to the ScrollArea.
    let bounds = rect(200.0, 200.0);
    let (result, offset_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            virtual_list(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(c)
                .parent_offset_windowing(true)
        });

        // Force a live clamp window so the ONLY reason the wheel is refused
        // is the windowing gate (not missing metrics): max_y would be 400.
        controller.set_viewport_size_for_test(Size {
            width: 200.0,
            height: 200.0,
        });
        controller.set_content_size_for_test(Size {
            width: 200.0,
            height: 600.0,
        });

        let result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        (result, controller.offset_signal().get().y)
    });
    assert_eq!(
        result,
        EventResult::Ignored,
        "a windowed VirtualList (parent_offset_windowing=true) must Ignore the wheel so \
         it BUBBLES to the wrapping ScrollArea that owns the shared offset — even with a \
         live clamp window. Dropping the `!parent_offset_windowing` gate re-REDs here."
    );
    assert_eq!(
        offset_y, 0.0,
        "a windowed VirtualList must not touch the shared offset on a wheel"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// ListView regression — the refactor to the shared SSOT stays byte-identical
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn list_view_wheel_advances_offset_regression() {
    let bounds = rect(200.0, 200.0); // 30*20=600 content, 200 viewport → max_y=400
    let (advance_result, advance_y, outside_result, outside_y) = on_main(move || {
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = mounted(bounds, move || {
            list_view(VecList::new(ROWS), |_v: &u32, _| Plain)
                .row_height(ROW_H)
                .scroll(c)
        });

        let advance_result = wheel(&mut h, Point::new(10.0, 100.0), 50.0);
        let advance_y = controller.offset_signal().get().y;

        // Outside-bounds control (must bubble, offset unchanged).
        let outside_result = wheel(&mut h, Point::new(10.0, 500.0), 50.0);
        let outside_y = controller.offset_signal().get().y;

        (advance_result, advance_y, outside_result, outside_y)
    });
    assert_eq!(advance_result, EventResult::Handled);
    assert_eq!(
        advance_y, 50.0,
        "regression: ListView's wheel must still advance offset.y by 50 after the \
         move to the runtime's declared-viewport step"
    );
    assert_eq!(outside_result, EventResult::Ignored);
    assert_eq!(
        outside_y, 50.0,
        "regression: an outside-bounds wheel must not move the ListView offset"
    );
}
