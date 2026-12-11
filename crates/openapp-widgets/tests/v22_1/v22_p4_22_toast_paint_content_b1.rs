//! **P4.9.1 pg-2 (B1) — real paint-content witness for the bare `toast` cell.**
//!
//! The `v22_p4_22_toast_pseudo_states` golden suite carries ZERO behavioral
//! assertion beyond its (now P4.9.1-enforced) golden — `grep
//! "assert_ap15_differential|d > 0|region_contrast|assert_ne"` returns 0.
//! This file adds the independent content witness that `ToastQueue::paint`
//! emitted the widget's OWN content (the toast pill rrect + the accent strip,
//! plus the message glyph), captured through MockPainter vector capture — NOT
//! a `read_pixels().ok()` smoke (the false-green pg-2 names).
//!
//! ## Why a dedicated test binary
//!
//! `ToastQueue::paint` reads `active.slide_in.value()` — an `Animated<f32>`
//! slide-in whose position is gated by the *process-global*
//! `AccessibilityPreferences.reduce_motion` pref and advanced by
//! `Runtime::advance_animations`. Co-locating this witness with the golden
//! suite in one test binary lets the two tests perturb each other's shared
//! animation/pref state across the `on_main` worker (observed: the order
//! flips which test sees the slid-in vs slid-out pill). Isolating B1 in its
//! own binary makes both deterministic with zero cross-test contamination —
//! the same isolation rationale the P4.4.6 empty-capture test documents.
//!
//! ## AP#18 revert-replay
//!
//! Revert `paint_one_toast` (or `ToastQueue::paint`) to a no-op (skip the
//! pill `fill_rrect` + strip `fill_rect`) → the MockPainter records no
//! visible primitive → `painted_any_visible_primitive` is `false` → this
//! witness goes RED.

#![forbid(unsafe_code)]

use crate::toast_fixture::ToastFixture;
use openapp_geo::{Point, Rect, Size};
use openapp_signals::SignalScope;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, painted_any_visible_primitive, MockPainter};

const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 120.0;

// SEAM-TEST-TAXONOMY: mechanism-witness
#[test]
fn widget_paints_own_content_toast() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let queue = openapp_widgets::ToastQueue::new();
            queue.push(openapp_widgets::Toast::info("Hello"));

            // The toast paints into the FULL viewport from the overlay pass.
            let viewport = Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            let mut painter = MockPainter::new();
            // This is a content witness, not an offscreen-animation witness:
            // mount the same pill visibly; ordinary rendering culls offscreen nodes.
            queue.set_viewport_size(viewport.size);
            queue.pin_slide_coordinate_for_test(0, 0.0);
            let mut mounted = ToastFixture::new(queue, viewport, &openapp_style::Theme::light());
            mounted.draw(&mut painter);
            assert!(
                painted_any_visible_primitive(&painter),
                "P4.9.1 B1 — ToastQueue::paint must emit its own content (the \
                 toast pill rrect + accent strip, plus the `Hello` glyph), \
                 captured via MockPainter. (Position-agnostic: the toast's x \
                 is driven by the slide-in animation, so B1 pins that the \
                 pill/strip were painted, not where.) Recorded {} call(s). If \
                 empty, the toast paint was reverted to a no-op (AP#18).",
                painter.calls.len()
            );
        });
    });
}
