//! RED witness — post-scroll click in a generic ScrollArea resolves to the
//! WRONG child because the spatial hit-test ignores `scroll_offset`.
//!
//! **House RED-witness idiom (AP#15).** This file lands UN-`#[ignore]`'d and
//! FAILS on current `main`. It greens only when the spatial hit-test subtracts
//! the scroll offset for detached scroll-content subtrees. It touches NO
//! production code — it proves the bug, nothing more.
//!
//! # The bug
//!
//! A generic [`scroll_area`] (the arena/content one — NOT the virtualized
//! `ListView`/`Tree`, which self-compensate their own offset in hit-testing)
//! paints its scroll-content children shifted by `translate(−scroll_offset)`:
//!
//!   - **Paint** (`crates/openapp-widget/src/runtime.rs:9583-9604`,
//!     specifically the `ctx.painter.translate(-off.x, -off.y)` at
//!     `runtime.rs:9603`): on `Some(off)` from `widget.mapping().resolve(openapp_geo::LayoutDirection::Ltr, openapp_geo::Rect::default()).scroll`, the
//!     whole content subtree is clipped to the viewport and translated up by
//!     the scroll offset, so a child whose committed bounds sit BELOW the fold
//!     is painted UP into the visible band.
//!
//!   - **Bounds commit** (`crates/openapp-widget/src/shadow.rs::absolute_rects`,
//!     the detached scroll-content-root walk at `shadow.rs:2076-2119`): the
//!     content subtree is anchored OFFSET-FREE at the viewport's top-left. The
//!     `(−offset)` is a *paint-time-only* concern; the committed
//!     [`WidgetBounds`] never see it.
//!
//!   - **Hit-test** (`crates/openapp-widget/src/hit_test.rs::hit_test`, the
//!     `fn hit_test` at `hit_test.rs:228`): has ZERO scroll/offset awareness
//!     (a `grep 'scroll|offset'` over `hit_test.rs` returns nothing). It
//!     resolves a click against the raw, offset-free committed bounds using the
//!     raw pointer position.
//!
//! NET: once `scroll_offset.y > 0`, a click at a screen position resolves to
//! whatever child sits at the UN-scrolled coordinate (off by exactly the scroll
//! offset), NOT the child VISUALLY painted there. Scrolled content in the
//! framework's primary scroll container is unclickable-correctly.
//!
//! # Why this was unwitnessed
//!
//! The only existing scroll-dispatch test
//! (`crates/openapp-widget/tests/seam_input_scroll_inside_container.rs`) asserts
//! `controller.offset.get().y > 0.0` after a `Scroll` event and STOPS — it never
//! dispatches a click after scrolling, so the wrong-child resolution is
//! completely uncovered.
//!
//! # What this witness drives (behavioral, through the production path)
//!
//! 1. Build a [`scroll_area`] whose content is a [`column`] of two DISTINCT
//!    interactive children — `RecorderWidget` "A" (top) and "B" (below) — each
//!    300px tall (content 600px) inside a 200px-tall viewport, so the content
//!    overflows and scrolling is real. Each records its name on `MouseDown` and
//!    captures its own `WidgetId` at insert time (via `widget_id_sink`) so the
//!    test reads its committed offset-free bounds from the same `WidgetBounds`
//!    sidecar the hit-test consults. These are ordinary widgets → the GENERIC
//!    ScrollArea path, not a virtualized list.
//! 2. [`WidgetApp::draw`] lays out + paints (commits each child's offset-free
//!    bounds + the scroll-content root).
//! 3. Dispatch `UiEvent::Scroll` to advance the offset by ~one child-height so
//!    B is painted UP into the screen band A originally occupied. ASSERT
//!    `controller.offset.get().y > 0` FIRST so a later RED can't be blamed on
//!    "scroll didn't advance". Re-`draw`.
//! 4. Dispatch `UiEvent::MouseDown` at the SCREEN position where B is now
//!    visually painted (= inside A's ORIGINAL screen band, which is still inside
//!    A's offset-free committed bounds — asserted, so the geometry is valid).
//! 5. ASSERT the click fired B (the widget visually there). At HEAD this FAILS:
//!    it fires A, whose offset-free bounds still contain the raw point, because
//!    the hit-test ignores the scroll offset.
//!
//! GREENS when the spatial hit-test subtracts `scroll_offset` for detached
//! scroll-content subtrees (so the raw pointer is mapped into content space
//! before the offset-free bounds are consulted).

#![forbid(unsafe_code)]
#![allow(clippy::cast_precision_loss)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{App, EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{column, scroll_area};

// ── Singleton-worker harness ────────────────────────────────────────
//
// The `openapp_signals` per-process runtime is thread-affinity-bound;
// routing every test body through one dedicated worker thread prevents
// `assert_main_thread` from firing when `cargo test` parallelizes.
// Mirrors `seam_input_scroll_inside_container.rs`.

use openapp_widgets_testkit::on_main;

// ── RecorderWidget ──────────────────────────────────────────────────
//
// A distinct interactive child. On `MouseDown` it pushes its `name` onto
// the shared click-log (the observable that proves WHICH child the runtime
// resolved the click to). It captures its own `WidgetId` at insert time via
// the first-class `widget_id_sink()` accessor, so the test can read its
// COMMITTED offset-free bounds from the runtime's `WidgetBounds` sidecar —
// the exact rect the hit-test consults — without relying on the child's
// paint body running (an off-screen scroll-content child may have its paint
// body damage-skipped, but its bounds are still committed by
// `shadow.rs::absolute_rects`).

struct RecorderWidget {
    name: &'static str,
    height: f32,
    /// Captured at insert time via `widget_id_sink()`. An `Rc<Cell<...>>`
    /// shared with the test harness (the docstring on `widget_id_sink`
    /// explicitly blesses an `Rc`-shared cell — `Rc` derefs to `&Cell`), so
    /// the test reads the canonical id back AFTER the widget is moved into
    /// the arena.
    id: openapp_widget::IdPublication,
    /// Pushed-to on MouseDown — names the child the runtime dispatched to.
    click_log: Rc<RefCell<Vec<&'static str>>>,
}

impl Renderable for RecorderWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RecorderWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 400.0,
            height: self.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            self.click_log.borrow_mut().push(self.name);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }
}

// ── Null painter (drives layout-bounds commit; no pixels inspected) ──

use openapp_paint::test_support::mock::MockPainter;
/// **RED witness.** After scrolling a generic ScrollArea so child B is
/// painted up into the band child A originally occupied, a click in that
/// band must resolve to **B** (the widget visually there). At HEAD it
/// resolves to **A** — the spatial hit-test (`hit_test.rs:228`) ignores the
/// `scroll_offset` applied at paint (`runtime.rs:9603`) and the offset-free
/// bounds committed by `shadow.rs::absolute_rects`.
///
/// Driven entirely through the production dispatch path:
/// `WidgetApp::draw` (layout + paint + bounds commit) and
/// `WidgetApp::on_event` → `Runtime::dispatch_event` for both the
/// `UiEvent::Scroll` and the `UiEvent::MouseDown`. No direct `hit_test()`
/// poke; the resolution is read out by which interactive child fired.
#[test]
fn seam_input_scroll_then_click_resolves_to_visible_child() {
    on_main(|| {
        let click_log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
        let a_id: openapp_widget::IdPublication = openapp_widget::IdPublication::new();
        let b_id: openapp_widget::IdPublication = openapp_widget::IdPublication::new();

        let child_h = 300.0_f32;

        let child_a = RecorderWidget {
            name: "A",
            height: child_h,
            id: a_id.clone(),
            click_log: Rc::clone(&click_log),
        };
        let child_b = RecorderWidget {
            name: "B",
            height: child_h,
            id: b_id.clone(),
            click_log: Rc::clone(&click_log),
        };

        // Generic ScrollArea over a two-child column (content 600px tall).
        let area = openapp_widget::build_arena::paint_build(|| {
            let content = column().child(child_a).child(child_b);
            scroll_area(content)
        });
        let controller = area.controller().clone();

        let body = || WidgetApp::root(area);
        let mut app = WidgetApp::new_once(body);

        // Short viewport so the 600px content overflows and scroll is real.
        let viewport = Size {
            width: 400.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        // PRE: offset is 0 before any scroll.
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "PRE: offset is 0.0 before any wheel events"
        );

        // Warmup paint — lays out + paints; commits each child's offset-free
        // bounds + the scroll-content root into the WidgetBounds sidecar.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Resolve each child's canonical WidgetId (written into the shared
        // id cell at insert time via `widget_id_sink`).
        let a_widget_id = a_id
            .read_only()
            .peek()
            .expect("child A must have a WidgetId after insert");
        let b_widget_id = b_id
            .read_only()
            .peek()
            .expect("child B must have a WidgetId after insert");

        // Read the OFFSET-FREE committed bounds from the same `WidgetBounds`
        // sidecar the hit-test consults. These are committed for ALL
        // scroll-content children regardless of whether their paint body ran
        // (an off-screen child is damage-skipped at paint but still bound).
        let (a_rect, b_rect) = {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let bounds = runtime.bounds_for_test_support();
            let a_rect = bounds
                .get(a_widget_id)
                .expect("child A must have committed bounds after warmup paint");
            let b_rect = bounds
                .get(b_widget_id)
                .expect("child B must have committed bounds after warmup paint");
            (a_rect, b_rect)
        };

        // Geometry sanity: A is anchored at the top (offset-free), B sits
        // directly below it. (Proves the column laid the two children out
        // stacked and offset-free — not collapsed/overlapping.)
        assert!(
            a_rect.origin.y < b_rect.origin.y && a_rect.size.height > 0.0,
            "GEOMETRY: child A (y={}, h={}) must sit above child B (y={}) in \
             the offset-free committed bounds. Got A={:?}, B={:?}.",
            a_rect.origin.y,
            a_rect.size.height,
            b_rect.origin.y,
            a_rect,
            b_rect
        );

        // ── Scroll down by ~one child-height so B is painted UP into A's
        //    original band. Positive delta_y = content scrolls down /
        //    offset goes up (scroll.rs). 300px advances ~one child. ──
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: openapp_geo::space::Point::new(200.0, 100.0),
                delta_x: 0.0,
                delta_y: child_h,
                modifiers: Modifiers::NONE,
            },
        );

        // FIRST assert the scroll advanced — so a later RED is unambiguously
        // the hit-test, never "the scroll didn't move".
        let off_y = controller.offset_signal().get().y;
        assert!(
            off_y > 0.0,
            "PRE-CLICK: the Scroll event must advance the offset before we \
             test the click (otherwise a RED below could be blamed on a dead \
             scroll, not the hit-test). Got offset.y = {off_y}."
        );

        // Re-draw so the post-scroll paint state is committed.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── Screen geometry after scrolling ──
        //
        // B is painted at screen_y = b_rect.origin.y − off_y. Pick a click
        // point comfortably INSIDE B's painted band:
        let b_painted_top = b_rect.origin.y - off_y;
        let click_y = b_painted_top + 20.0; // 20px into B's visible band
        let click_pos = openapp_geo::space::Point::<openapp_geo::space::Window>::new(
            b_rect.origin.x + b_rect.size.width * 0.5,
            click_y,
        );

        // VALIDITY GUARD #1 — the click is on-screen, inside the viewport's
        // vertical band, and inside B's PAINTED band. If it weren't, a RED
        // would be an artifact of a bad click point, not the bug.
        assert!(
            click_y >= 0.0 && click_y < viewport.height,
            "VALIDITY: click_y={click_y} must be on-screen within the \
             {viewport_h}px viewport (B is painted at screen-top \
             {b_painted_top}). off_y={off_y}.",
            viewport_h = viewport.height,
        );
        let b_painted_bottom = b_painted_top + b_rect.size.height;
        assert!(
            click_y >= b_painted_top && click_y < b_painted_bottom,
            "VALIDITY: click_y={click_y} must land inside child B's PAINTED \
             band [{b_painted_top}, {b_painted_bottom}) (B is the widget \
             VISUALLY under the cursor after the scroll)."
        );

        // VALIDITY GUARD #2 — the AMBIGUITY that makes this a real bug: the
        // SAME raw screen point still lies inside child A's OFFSET-FREE
        // committed bounds (the rect the hit-test consults). This is exactly
        // why the offset-blind hit-test mis-resolves the click to A.
        // Deliberately compare the RAW native probe against the WRONG unscrolled
        // committed AABB. Mapping this point would destroy this negative control.
        let raw_point_in_a = click_pos.x >= a_rect.origin.x
            && click_pos.x < a_rect.origin.x + a_rect.size.width
            && click_pos.y >= a_rect.origin.y
            && click_pos.y < a_rect.origin.y + a_rect.size.height;
        assert!(
            raw_point_in_a,
            "VALIDITY: the raw click point {click_pos:?} must fall inside \
             child A's OFFSET-FREE bounds {a_rect:?} — that overlap is the \
             precise condition under which the offset-blind hit-test \
             mis-resolves the click. If this fails the geometry is wrong, \
             not the hit-test."
        );

        // ── Dispatch the click through the real production path. ──
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // Flush any post-event paint.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── The teeth: exactly child B (visually under the cursor) must
        //    have fired. At HEAD child A fires instead. ──
        let fired = click_log.borrow().clone();
        assert_eq!(
            fired,
            vec!["B"],
            "POST-SCROLL CLICK MIS-RESOLUTION (THE BUG): a click at screen \
             {click_pos:?} — visually inside child B's painted band \
             [{b_painted_top}, {b_painted_bottom}) after scrolling by \
             offset.y={off_y} — must dispatch to child B (the widget painted \
             there). Instead the runtime fired {fired:?}: the spatial \
             hit-test (hit_test.rs:228) ignores the scroll_offset applied at \
             paint (runtime.rs:9603) and resolves the RAW point against \
             child A's OFFSET-FREE committed bounds (shadow.rs::\
             absolute_rects), which still contain {click_pos:?} (A={a_rect:?}). \
             GREENS when the hit-test subtracts scroll_offset for detached \
             scroll-content subtrees."
        );
    });
}
