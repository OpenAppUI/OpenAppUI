//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — a toast pushed BEFORE the first viewport capture
//! ════════════════════════════════════════════════════════════════════════
//!
//! `ToastQueue::push` computes the toast's slide-in endpoints from
//! `viewport_size`, which is `0 × 0` until the app's per-frame hook calls
//! `set_viewport_size`. So the "seed a toast at startup" ordering —
//!
//! ```ignore
//! let queue = ToastQueue::new();
//! queue.push(Toast::error("Disk full"));          // no window yet
//! WidgetApp::new(root).with_overlay(queue);       // …now the app starts
//! ```
//!
//! — computed `slide_endpoints` from `vw = 0`, which for the default
//! `BottomTrailing` anchor is `start = 0`, `target = -TOAST_WIDTH -
//! TOAST_MARGIN = -336`: a slide that ends FULLY OFF-SCREEN. The toast is
//! pushed, is "visible" to the queue, and is never seen by the user.
//!
//! **Why nobody noticed.** That bug was MASKED by a second one. A `push` made
//! with no animation scope on the thread left the slide-in `Animated<f32>`
//! silently unregistered (`current_animation_registry().map(..)` → `None`), so
//! it never ticked and the pill sat at `start = 0` — accidentally on-screen.
//! The animation queue-and-arm card removed that silent no-op: a pre-registry
//! `animated()` is now QUEUED and armed by the first `with_animation_scope`,
//! so the slide actually runs — straight off the left edge. This witness pins
//! the root fix: the FIRST real `set_viewport_size` re-anchors already-visible
//! toasts onto endpoints computed from that viewport.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The observables
//! ────────────────────────────────────────────────────────────────────────
//!
//! 1. **Pre-viewport push settles ON-SCREEN.** Push with no viewport, capture
//!    the viewport, drain + settle the animation through a real `Runtime`:
//!    the settled slide coordinate is the resting `vw - TOAST_WIDTH -
//!    TOAST_MARGIN`, and the pill's span lies inside `[0, vw]`. Without the
//!    re-anchor it settles at `-336` (fully off-screen); without the animation
//!    queue-and-arm either, it never moves off `0.0`. Both failure modes fail
//!    this assertion.
//! 2. **The re-anchor is visible immediately at capture.** The first
//!    `set_viewport_size` snaps the slide back to the fresh off-screen START
//!    (`vw`), so the toast genuinely slides IN rather than teleporting.
//! 3. **The normal ordering is byte-identical.** Viewport captured first, then
//!    push: same endpoints, same settle, and a LATER resize does NOT re-anchor
//!    a mid-slide toast (a visible toast keeps the endpoints it was pushed
//!    with — the documented `ToastQueue::position` behavior).
//!
//! Deterministic: `Runtime::advance_animations(delta)` — no sleep.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::{Duration, Instant};

use openapp_geo::Size;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widgets::{Toast, ToastQueue};
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use toast_fixture::ToastFixture;

const VIEWPORT: Size = Size {
    width: 520.0,
    height: 220.0,
};

/// Resting left-edge X for the default `BottomTrailing` anchor.
fn resting_x(vw: f32) -> f32 {
    vw - ToastQueue::TOAST_WIDTH
        - openapp_style::defaults::toast_margin(&openapp_style::SpacingScale::baseline())
}

/// Observable 1 + 2 — a toast pushed before any viewport existed slides in
/// from the real right edge and settles ON-SCREEN.
#[test]
fn toast_pushed_before_first_viewport_settles_onscreen() {
    common::on_main(|| {
        set_reduce_motion_for_test(false);

        // ── The startup ordering: no window, no viewport, no animation scope. ──
        let q = ToastQueue::new();
        q.push_at(Toast::error("Disk full"), Instant::now());
        assert_eq!(q.visible_count(), 1, "precondition: the toast is visible");
        assert_eq!(
            q.slide_in_value(0).expect("visible"),
            0.0,
            "[toast-preview] precondition: pushed against a 0-width viewport, the \
             slide starts at vw = 0"
        );

        // ── The app comes up: a runtime (whose scope drains the queued
        //    animation) and the first real viewport capture. ──
        let mut mounted = ToastFixture::new(
            q.clone(),
            openapp_geo::Rect {
                origin: openapp_geo::Point::ZERO,
                size: VIEWPORT,
            },
            &openapp_style::Theme::light(),
        );
        let runtime = mounted.runtime_mut();

        // Observable 2 — the re-anchor put the slide back at the REAL
        // off-screen start, so the toast slides in rather than teleporting.
        assert_eq!(
            q.slide_in_value(0).expect("visible"),
            VIEWPORT.width,
            "[toast-preview] the first real viewport capture must re-anchor the \
             pre-viewport toast onto that viewport's off-screen START"
        );

        // Observable 1 — settle the 250ms slide and land on the resting X.
        let _ = runtime.advance_animations(Duration::from_millis(400));
        let settled = q.slide_in_value(0).expect("visible");
        let expected = resting_x(VIEWPORT.width);
        assert!(
            (settled - expected).abs() < 1e-3,
            "[toast-preview] a toast pushed before the first viewport must settle \
             at the resting X ({expected}), got {settled} — without the re-anchor \
             it settles at {} (FULLY OFF-SCREEN); without the animation \
             queue-and-arm it never leaves 0.0",
            resting_x(0.0)
        );
        // The pill's whole span is inside the viewport — the user-visible
        // invariant, independent of the exact easing.
        assert!(
            settled >= 0.0 && settled + ToastQueue::TOAST_WIDTH <= VIEWPORT.width,
            "[toast-preview] the settled pill must lie entirely inside [0, {}], \
             got [{settled}, {}]",
            VIEWPORT.width,
            settled + ToastQueue::TOAST_WIDTH
        );
    })
}

/// Observable 3 — the normal ordering is untouched, and a LATER resize does
/// not re-anchor an already-visible toast.
#[test]
fn viewport_first_push_is_unchanged_and_resize_does_not_reanchor() {
    common::on_main(|| {
        set_reduce_motion_for_test(false);
        let q = {
            let q = ToastQueue::new();
            q.set_viewport_size(VIEWPORT);
            q.push_at(Toast::info("hello"), Instant::now());
            q
        };
        let mut mounted = ToastFixture::new(
            q.clone(),
            openapp_geo::Rect {
                origin: openapp_geo::Point::ZERO,
                size: VIEWPORT,
            },
            &openapp_style::Theme::light(),
        );
        let runtime = mounted.runtime_mut();
        assert_eq!(
            q.slide_in_value(0).expect("visible"),
            VIEWPORT.width,
            "[toast-preview] the normal ordering still starts off the right edge"
        );

        // Mid-slide.
        let _ = runtime.advance_animations(Duration::from_millis(100));
        let mid = q.slide_in_value(0).expect("visible");
        assert!(
            mid < VIEWPORT.width && mid > resting_x(VIEWPORT.width),
            "[toast-preview] precondition: mid-slide, got {mid}"
        );

        // A RESIZE — not the first capture. The visible toast keeps the
        // endpoints it was pushed with: no snap back to the new off-screen
        // start, no restart.
        let wider = Size {
            width: 900.0,
            height: 220.0,
        };
        q.set_viewport_size(wider);
        assert_eq!(
            q.slide_in_value(0).expect("visible"),
            mid,
            "[toast-preview] a resize must NOT re-anchor an already-visible toast \
             — only the FIRST real viewport capture does"
        );

        let _ = runtime.advance_animations(Duration::from_millis(400));
        let settled = q.slide_in_value(0).expect("visible");
        assert!(
            (settled - resting_x(VIEWPORT.width)).abs() < 1e-3,
            "[toast-preview] it settles on the endpoints it was PUSHED with \
             ({}), got {settled}",
            resting_x(VIEWPORT.width)
        );
    })
}
