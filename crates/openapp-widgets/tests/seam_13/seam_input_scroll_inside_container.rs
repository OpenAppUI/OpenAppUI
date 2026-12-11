//! Real-input-path seam #12 (ARCH §3.10 row 13) — scroll inside
//! Container.
//!
//! **Producer:** the post-`event_translate::translate(...)` shape from
//! `crates/openapp-platform/src/event_translate.rs:280-301` —
//! a `UiEvent::Scroll { pos, delta_x, delta_y }` (winit's
//! `MouseWheel` / trackpad notch translates to logical-pixel deltas
//! with the canonical 16 pixels-per-line factor).
//!
//! **Consumer:** [`openapp_widget::Runtime::dispatch_event`] (entered
//! via [`openapp_widget::WidgetApp::on_event`]) → the runtime's hit-
//! test resolves the scroll position to the ScrollArea → ScrollArea's
//! wheel handler clamps the offset-advance call against
//! `controller.content_size`. Post-P4.15.13 (the connected-tree swap),
//! `content_size` is committed by the connected scroll-content-root
//! solve via the change-guarded `commit_scroll_content_size` method
//! (ADR §(f)) — the successor to the P1.9.2-era SA32 pre-measure
//! (`Container::__lay_out_children` + `record_pre_measure`, the trait
//! seam P4.15.14-a retires). If the commit never runs, `content_size`
//! stays `Size::default()` and the offset clamp returns 0 (the
//! SA32-era silent-skip bug class this seam still fences).
//!
//! **Post-condition observable:** `controller.offset.get().y > 0.0`
//! after one synthetic wheel notch.
//!
//! # The defect this seam guards against (SA46 / Class E #9)
//!
//! Pre-P1.9.2 main shipped a `Container` placement override that
//! returned `[Rect{0, 0, parent_size}]` without pre-measuring its
//! child. The old runtime's SA32 pre-measure-vs-trust optimization
//! (both retired at P4.15.14-a) skipped `widget.layout()`. ScrollArea's
//! content-size write — then the only producer — never ran. Wheel
//! events scrolled to 0 forever. Phase 1.8's
//! `p1_8_2_scroll_area_100_items_constructs_and_paints` ship-gate
//! asserted `paints == 6` and `events_dispatched == 5` but never
//! asserted `controller.offset.get().y > 0.0` — a "constructs and
//! paints" gate, not a "behaves" gate. Existing scroll unit tests
//! manually pre-set `controller.{viewport_size, content_size,
//! last_bounds}` before calling `area.handle(...)`, bypassing the
//! production layout seam entirely. P1.8.7's seam catalog covered
//! intra-runtime boundaries; the platform→runtime seam where this
//! defect lived had ZERO coverage.
//!
//! # No-shortcut discipline (BINDING per P1.9.4 card AC #10)
//!
//! This test starts from a clean `WidgetApp` + body and drives ONLY
//! synthesized post-translate `UiEvent`s. There is no
//! controller-state pre-set call (no offset / content-size /
//! viewport-size / last-bounds programmatic install); the production
//! layout walk
//! is the ONLY way `content_size` gets populated.
//!
//! # Mutation-resistance witness (P1.9.4 card AC #11 Mutation B)
//!
//! Breaking the content-size producer (today: the connected
//! scroll-content-root solve's `commit_scroll_content_size` commit)
//! turns this test RED — `content_size` stays `Size::default()`,
//! the wheel-handler's offset clamp returns 0, `controller.offset.get().y`
//! stays 0.0 under wheel input.

#![forbid(unsafe_code)]
#![allow(clippy::cast_precision_loss)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, MouseButton, UiEvent, WindowId};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, container, scroll_area, text};

// ── Singleton-worker harness ────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Null painter (populates layout bounds; no pixels inspected). ───

use openapp_paint::test_support::mock::MockPainter;
// Suppress unused-import warning under feature combos that strip
// MouseButton from the active code paths.
#[allow(dead_code)]
fn _silence_unused_button() -> MouseButton {
    MouseButton::Left
}

/// **Real-input-path seam #12 (ARCH §3.10 row 13).** A ScrollArea
/// nested inside a Container responds to a synthesized wheel notch by
/// advancing the controller's offset.
///
/// The seam: `WidgetApp::draw` → runtime's layout walk →
/// the connected scroll-content-root solve (post-P4.15.13) → the
/// `commit_scroll_content_size` commit runs → controller's
/// `content_size` populated → `WidgetApp::on_event(Scroll { ... })` →
/// runtime hit-test → ScrollArea wheel handler → its offset-advance
/// clamp lets offset advance.
#[test]
fn seam_input_scroll_inside_container_advances_offset() {
    on_main(|| {
        // 100-item list inside a ScrollArea inside a Container — the
        // canonical SA32 silent-skip regression target. Column +
        // ScrollArea alone would NOT reproduce; the bug surfaces only
        // when a container placement override returned a rect for a
        // child it didn't pre-measure (Container is the offending
        // parent — Column's pre-measure path via
        // `compute_child_layouts_from_arena` honors the contract).
        let list = openapp_widget::build_arena::paint_build(|| {
            let mut list = column().gap(2.0);
            for i in 1..=100_i32 {
                list = list.child(text(format!("item {i}")));
            }
            list
        });

        // Bind the controller via `ScrollArea::controller()`
        // (the P1.9.2 staff-amendment 2 accessor).
        let area = openapp_widget::build_arena::paint_build(|| scroll_area(list));
        let controller = area.controller().clone();

        let body = || WidgetApp::root(column().child(container().body(area)));
        let mut app = WidgetApp::new_once(body);

        // Pre-condition: offset is 0 before any scroll events sent.
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "PRE: offset is 0.0 before any wheel events"
        );

        // Warmup paint to populate layout bounds. Crucial: this is the
        // step where the content-size producer measures the
        // ScrollArea (post-P1.9.2). Without P1.9.2, the pre-measure
        // never happens and `content_size` stays `Size::default()`.
        let viewport = Size {
            width: 800.0,
            height: 600.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Synthesize one wheel notch at the viewport centroid (deep
        // inside the ScrollArea). Per `event_translate.rs:280-301` the
        // post-translate shape uses logical-pixel deltas; per
        // `scroll.rs:596-600` ("Positive delta_y = 'content scrolls
        // down'; offset goes up by delta_y"), positive delta_y drives
        // a downward scroll past the offset=0 floor.
        //
        // We send a +200px delta — comfortably larger than any
        // reasonable per-frame clamp boundary, which keeps the test
        // robust against future tweaks to the scroll-rate-limiter.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: Point::new(400.0, 300.0),
                delta_x: 0.0,
                delta_y: 200.0,
                modifiers: Default::default(),
            },
        );

        // Drive a paint pass so any post-event signal flush completes
        // before the read-back assertion.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert!(
            controller.offset_signal().get().y > 0.0,
            "Real-input-path seam #12 (ARCH §3.10 row 13): post-Scroll, \
             ScrollArea offset must advance. Container pre-measure \
             (P1.9.2) → ScrollArea layout runs → content_size > \
             viewport → clamp lets offset advance. Pre-P1.9.2 main: \
             offset stays 0.0 because content_size is Size::default(). \
             Got offset.y = {}.",
            controller.offset_signal().get().y
        );
    });
}
