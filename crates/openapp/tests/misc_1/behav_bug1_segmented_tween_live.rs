//! **Bug #1 — a `SegmentedControl` indicator SLIDE freezes its TWEEN frames in
//! the live loop.**
//!
//! `SegmentedControl` is a one-shot-animation sibling of `CrossFade` (see
//! `behav_bug1_oneshot_tween_frozen_live.rs`): changing the bound `selected`
//! signal makes the next `paint` diff `selected` against `last_selected` and
//! ARM `animate_to` on the indicator pill's `Animated<Rect>` track
//! (`segmented_control/mod.rs:634`). The FIRST post-trigger frame is
//! `has_pending()`-dirty and paints via the `Soon` arm — that paint mints/arms
//! the track. But from the SECOND frame on, the armed track folds
//! `about_to_wait` to `NextWake::At(_)`, and the platform's `Soon`-only redraw
//! fan-out means the **tween frames never paint**. The user sees the pill SNAP
//! from the old segment to the new one (settling only on some later incidental
//! `Soon`) instead of a smooth 150ms `EaseOut` slide.
//!
//! This witness drives [`HeadlessHarness::advance_live`] (which paints only when
//! the real platform gate would) over a `selected.set(2)` change:
//!
//! - the MINT frame paints (force-painted via `tick_n(1)`, standing in for the
//!   trigger's owner-scoped `Soon` — a bare test signal-set is not
//!   owner-attributed, so this is a harness-fidelity detail, not the bug), and
//! - the TWEEN frames DO NOT paint at HEAD (`painted == false`, `wake == At(_)`)
//!   while the pill's `Animated<Rect>` eases invisibly in the registry — so the
//!   assertion that they SHOULD paint is **RED at HEAD for the right reason**,
//!   GREEN only when Bug #1 is fixed (the fan-out also serves At-wakes that need
//!   paint).
//!
//! Held on a branch until the fix lands.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{segmented_control, Signal, WidgetApp};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine). ──────

use openapp_test_worker::on_main;

// `INDICATOR_DURATION` is a fixed 150ms `EaseOut` slide. Keep the advance-live
// run WELL under one duration so the pill is still easing every frame (the
// `wake == At(_)` anchor holds and no settle intervenes): 6 * 15 = 90ms < 150ms.
const STEP_MS: u64 = 15;
const TWEEN_FRAMES: usize = 6;

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug1-live-paint-witness; mechanism=a SegmentedControl selected.set arms the indicator Animated<Rect> slide — its mint frame paints (Soon) but its TWEEN frames fold to At and never paint live under advance_live; RED at HEAD (tween painted=false) until Bug #1 is fixed
#[test]
fn segmented_indicator_tween_frames_paint_live() {
    on_main(|| {
        // Reduce-motion OFF — a real (non-instant) `EaseOut` slide is scheduled;
        // a snap would leave no tween frames to observe.
        set_reduce_motion_for_test(false);

        let selected: Signal<u8> = Signal::new(0);
        let body = || {
            WidgetApp::root(
                segmented_control(selected.clone())
                    .segment(0u8, "One")
                    .segment(1u8, "Two")
                    .segment(2u8, "Three"),
            )
        };
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // steady state on segment 0 (indicator snapped/at rest).
        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // THE TRIGGER — change the selection. The `set` alone only enqueues a
        // PaintOnly dirty; the next `paint` diffs `selected` against
        // `last_selected` and arms `animate_to`. `tick_n(1)` force-paints that
        // MINT frame (standing in for the trigger's owner-scoped `Soon` — a bare
        // test `set` is not owner-attributed, so `window_needs_redraw` would miss
        // it on the mint frame; a harness-fidelity detail, not the bug). AFTER
        // the mint the slide is ARMED, so from here `window_needs_redraw` is true
        // via the animation itself and no attribution is needed.
        selected.set(2u8);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: after the trigger's mint frame the indicator slide must \
             be armed (window_needs_redraw(MAIN)==true via the active Animated<Rect> \
             track)"
        );

        // TWEEN frames: the indicator track is now armed → about_to_wait folds to
        // At → the Soon-only fan-out skips them. Collect the gate outcome.
        let mut tween_painted = 0usize;
        let mut tween_at = 0usize;
        for _ in 0..TWEEN_FRAMES {
            let f = harness.advance_live(Duration::from_millis(STEP_MS));
            if f.painted {
                tween_painted += 1;
            }
            if matches!(f.wake, NextWake::At(_)) {
                tween_at += 1;
            }
        }

        // Anchor (green now AND after the fix): during the slide the window
        // animates, so its wake is the At deadline. Also confirms the fixture
        // armed a real (non-instant) slide — a reduce-motion snap would settle
        // immediately and leave no animating tween frames.
        assert!(
            tween_at >= 1,
            "fixture/anchor: at least one tween frame must be an At-wake (the \
             indicator is sliding); got {tween_at} of {TWEEN_FRAMES}"
        );

        // Bug #1 (RED at HEAD): the tween frames never paint — the pill eases
        // invisibly in the registry and the user sees a snap, not a slide.
        // GREEN when the fix fans request_redraw to At-wakes that need paint.
        assert!(
            tween_painted >= 1,
            "BUG #1: NONE of the {TWEEN_FRAMES} SegmentedControl indicator TWEEN \
             frames paint live (all painted=false; the pill is frozen mid-slide) — \
             the selection snaps instead of sliding. GREEN when the fix serves \
             At-wakes that need paint."
        );
    });
}
