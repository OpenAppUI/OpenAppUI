//! **hunt712 C4 — a STANDALONE bounded `ListView` must actually scroll.**
//!
//! At pre-fix HEAD `ListView::new` mints its own [`ScrollController`] but
//! NOTHING ever commits `viewport_size` / `content_size` to it, so
//! `clamp_offset` (`scroll.rs`) clamps every offset to `[0, 0]`:
//! `scroll_to_index` and the arrow-key scroll-follow are permanent no-ops and
//! rows past the viewport are unreachable. `ListView::handle` also has no
//! `UiEvent::Scroll` arm — no wheel scrolling at all.
//!
//! These witnesses drive the REAL production path with **NO manual controller
//! priming** (unlike the manually-primed `behav_p5_3_list_view.rs` fixtures at
//! pre-fix HEAD): a `list_view(model, tpl)` over 100 rows, painted into a
//! height-constrained viewport, reading the clamped offset off the controller
//! `ListView` itself minted (`lv.controller()`).
//!
//! - **C4-1 (paint commits metrics):** after ≥1 real paint the controller's
//!   `viewport_size` == painted bounds size and `content_size.height` ==
//!   `rows * row_height`. (At HEAD both stay 0.)
//! - **C4-2 (scroll_to_index):** `scroll_to_index(99)` → offset > 0 and
//!   exactly the clamped max (`content - viewport`). (At HEAD stays 0.)
//! - **C4-3 (arrow-key scroll-follow):** ArrowDown past the visible window →
//!   the selected row's content rect is inside `[oy, oy + viewport_h]`.
//! - **C4-4 (wheel):** a `UiEvent::Scroll` inside the painted bounds moves the
//!   offset by the delta (clamped). (At HEAD: `Ignored`, offset stays 0.)
//! - **C4-5 (clamp edges):** a wheel far past the end pins the offset to
//!   `content - viewport` exactly; a wheel up at the top stays 0 (and is
//!   NOT consumed, so an enclosing scroller could act).
//!
//! ## AP#18 revert-replay
//!
//! Reverting the paint metrics-commit leaves the clamp window empty (sizes 0)
//! → re-RED C4-1/2/3/5. Reverting the `UiEvent::Scroll` arm → re-RED C4-4/5.
//! Do NOT weaken, ignore, invert, or delete any witness to pass.

#![forbid(unsafe_code)]

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_model::RangeModel;
use openapp_platform::{EventResult, Key};
use openapp_widget::{Renderable, Widget};
use openapp_widgets::{list_view, ListView};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 24.0;
const ROWS: usize = 100;
const VISIBLE_ROWS: usize = 10;

// A plain leaf row for the item_template.
struct PlainRow;
impl Renderable for PlainRow {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlainRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn viewport_bounds() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: 200.0,
            height: VISIBLE_ROWS as f32 * ROW_H,
        },
    }
}

// Build the standalone list — NO with_controller, NO manual metric priming:
// the controller under test is the one `ListView::new` minted itself.
fn make_list() -> ListView<RangeModel, PlainRow> {
    list_view(RangeModel::new(0..ROWS), |_v: &usize, _| PlainRow).row_height(ROW_H)
}

/// Mount the standalone list at `bounds` through the real runtime (w5-14a: the
/// wheel is the runtime's declared-viewport step) and hand back its controller.
fn mounted_list(
    bounds: Rect,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    openapp_widgets::ScrollController,
) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    let h = openapp_widgets_testkit::mount_at(
        Size {
            width: 600.0,
            height: 800.0,
        },
        bounds.size,
        move || {
            let lv = make_list();
            *sink.borrow_mut() = Some(lv.controller().clone());
            lv
        },
    );
    let controller = slot.borrow_mut().take().expect("the list was built");
    (h, controller)
}

/// Run `f` on the mounted list (an app call into the live widget).
fn with_mounted_list(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&ListView<RangeModel, PlainRow>),
) {
    let rt = openapp_widgets_testkit::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    f(rt.find(
        openapp_platform::query::Query::of::<ListView<RangeModel, PlainRow>>().in_subtree(root),
    )
    .first()
    .and_then(|id| arena.get(*id))
    .and_then(|widget| {
        (widget as &dyn std::any::Any).downcast_ref::<ListView<RangeModel, PlainRow>>()
    })
    .expect("the list is mounted"));
}

fn max_offset_y() -> f32 {
    (ROWS - VISIBLE_ROWS) as f32 * ROW_H
}

// ─────────────────────────────────────────────────────────────────────────
// C4-1 — the PRODUCTION paint commits viewport_size + content_size.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn c4_1_paint_commits_viewport_and_content_size_to_own_controller() {
    let bounds = viewport_bounds();
    // w5-14b: the list is MOUNTED — its declared viewport's extents are the
    // runtime's commit (the widget writes none).
    let (vp, cs) = on_main(move || {
        let (_h, controller) = mounted_list(bounds);
        (
            controller.viewport_size_signal().get(),
            controller.content_size_signal().get(),
        )
    });

    assert!(
        (vp.height - bounds.size.height).abs() <= 0.5
            && (vp.width - bounds.size.width).abs() <= 0.5,
        "C4-1: the mounted list's declared viewport must commit its bounds size ({} x {}) \
         to controller.viewport_size, got {} x {}. When nothing sets it (stays 0) \
         clamp_offset pins every offset to 0.",
        bounds.size.width,
        bounds.size.height,
        vp.width,
        vp.height
    );
    let expected_content_h = ROWS as f32 * ROW_H;
    assert!(
        (cs.height - expected_content_h).abs() <= 0.5,
        "C4-1: the mounted list's declared viewport must commit the full content height \
         (rows * row_height = {expected_content_h}) to controller.content_size, got {}. \
         When nothing commits it, it stays 0.",
        cs.height
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C4-2 — scroll_to_index(last) yields a positive, correctly-clamped offset.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn c4_2_scroll_to_last_index_clamps_offset_to_content_minus_viewport() {
    let bounds = viewport_bounds();
    let offset_y = on_main(move || {
        // w7-15b — `scroll_to_index` reveals through the runtime
        // (`MountedNode::reveal_content`), so the list is mounted and the
        // reveal lands at the next frame.
        let (mut h, controller) = mounted_list(bounds);
        with_mounted_list(&h, |lv| lv.scroll_to_index(ROWS - 1));
        h.tick_until_idle();
        controller.offset_signal().get().y
    });

    // Row 99's rect is [99*ROW_H, 100*ROW_H); ensure_visible pushes the offset
    // to row_bottom - viewport_h == content_h - viewport_h == the clamp max.
    let expected = max_offset_y();
    assert!(
        offset_y > 0.0,
        "C4-2: scroll_to_index({}) on a standalone ListView must move the offset \
         (> 0), got {offset_y}. At pre-fix HEAD the empty clamp window pins it to 0 \
         and the last rows are unreachable.",
        ROWS - 1
    );
    assert!(
        (offset_y - expected).abs() <= 0.5,
        "C4-2: scroll_to_index({}) must clamp the offset to content - viewport = \
         {expected}, got {offset_y}.",
        ROWS - 1
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C4-3 — arrow-key past the visible window: the scroll-follow keeps the
//        selected row's rect inside the viewport.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn c4_3_arrow_down_past_window_keeps_selected_row_in_viewport() {
    let bounds = viewport_bounds();
    let viewport_h = bounds.size.height;
    const TARGET: usize = 15; // 5 rows past the 10-row window

    let (offset_y, selected_ok) = on_main(move || {
        // w7-15b — the list is mounted and focused, the keys dispatched (the
        // follow is the runtime's).
        let selection = openapp_signals::Signal::new(openapp_model::Selection::default());
        let sel = selection.clone();
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let sink = std::rc::Rc::clone(&slot);
        let mut h = openapp_widgets_testkit::mount_at(
            Size {
                width: 600.0,
                height: 800.0,
            },
            bounds.size,
            move || {
                let lv = make_list().selection(sel, |v: &usize| *v);
                *sink.borrow_mut() = Some(lv.controller().clone());
                lv
            },
        );
        let controller = slot.borrow_mut().take().expect("the list was built");
        let window = h.window_id();
        let runtime = h.app_mut().runtime_mut(window).expect("the runtime");
        let id = runtime.find(openapp_platform::query::Query::type_name("ListView"))[0];
        runtime
            .focus_mut()
            .focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
        h.tick_until_idle();
        // w6-05a re-point (SETUP): the selection anchor is SEEDED on row 0.
        selection.update(|s| s.select_only(0));
        h.tick_until_idle();
        for _ in 0..TARGET {
            let r = h.press_key(Key::ArrowDown);
            assert_eq!(r, EventResult::Handled, "C4-3: ArrowDown is Handled");
        }
        h.tick_until_idle();
        let selected_ok = selection.get().contains(&TARGET);
        (controller.offset_signal().get().y, selected_ok)
    });

    assert!(
        selected_ok,
        "C4-3: {TARGET} ArrowDowns from row 0 select row {TARGET}"
    );
    assert!(
        offset_y > 0.0,
        "C4-3: arrowing {TARGET} rows into a {VISIBLE_ROWS}-row viewport must advance \
         the offset (> 0), got {offset_y}. At pre-fix HEAD the scroll-follow is a \
         permanent no-op."
    );
    let row_top = TARGET as f32 * ROW_H;
    let row_bottom = row_top + ROW_H;
    assert!(
        offset_y <= row_top + 0.5 && row_bottom <= offset_y + viewport_h + 0.5,
        "C4-3: the selected row {TARGET}'s content rect [{row_top}, {row_bottom}) must \
         be fully inside the viewport [{offset_y}, {}).",
        offset_y + viewport_h
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C4-4 — a wheel Scroll event inside the painted bounds moves the offset.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn c4_4_wheel_scroll_event_moves_offset() {
    let bounds = viewport_bounds();
    let (result, offset_y) = on_main(move || {
        let (mut h, controller) = mounted_list(bounds);
        let r = openapp_widgets_testkit::wheel(&mut h, Point::new(50.0, 50.0), 0.0, 3.0 * ROW_H);
        (r, controller.offset_signal().get().y)
    });

    assert_eq!(
        result,
        EventResult::Handled,
        "C4-4: a wheel Scroll over the ListView must be Handled (w5-14a: the \
         runtime drives its declared scroll viewport)."
    );
    assert!(
        (offset_y - 3.0 * ROW_H).abs() <= 0.5,
        "C4-4: a wheel delta of 3 rows ({}) must advance the offset to exactly that \
         (clamp max is far away), got {offset_y}.",
        3.0 * ROW_H
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C4-5 — clamp edges: far-past-the-end pins to max; wheel-up at top stays 0
//        (and does not pretend to consume the event).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn c4_5_wheel_clamps_at_bottom_and_top() {
    let bounds = viewport_bounds();
    let (bottom_offset, top_result, top_offset, outside_result) = on_main(move || {
        let (mut h, controller) = mounted_list(bounds);
        let inside = Point::new(50.0, 50.0);
        let wheel = |h: &mut _, pos, dy| openapp_widgets_testkit::wheel(h, pos, 0.0, dy);

        // Wheel FAR past the end → clamp to content - viewport exactly.
        let _ = wheel(&mut h, inside, 1_000_000.0);
        let bottom_offset = controller.offset_signal().get().y;

        // Back to the top…
        let _ = wheel(&mut h, inside, -1_000_000.0);
        // …then wheel up AT the top: offset must stay 0 and the event is
        // NOT consumed (an enclosing scroller may act on it).
        let top_result = wheel(&mut h, inside, -ROW_H);
        let top_offset = controller.offset_signal().get().y;

        // A wheel OUTSIDE the list bubbles (Ignored).
        let outside_result = wheel(&mut h, Point::new(50.0, bounds.size.height + 100.0), ROW_H);

        (bottom_offset, top_result, top_offset, outside_result)
    });

    let expected_max = max_offset_y();
    assert!(
        (bottom_offset - expected_max).abs() <= 0.5,
        "C4-5: a wheel far past the end must clamp the offset to content - viewport = \
         {expected_max}, got {bottom_offset}. At pre-fix HEAD it stays 0."
    );
    assert!(
        top_offset.abs() <= 0.5,
        "C4-5: a wheel up at the top must leave the offset at 0, got {top_offset}."
    );
    assert_eq!(
        top_result,
        EventResult::Ignored,
        "C4-5: a wheel that cannot move the clamped offset must be Ignored (bubbles to \
         an enclosing scroller), not swallowed."
    );
    assert_eq!(
        outside_result,
        EventResult::Ignored,
        "C4-5: a wheel outside the painted bounds must be Ignored."
    );
}
