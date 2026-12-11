//! **Bug #1 — a DisclosureGroup expand freezes its TWEEN frames in the live
//! loop.**
//!
//! DisclosureGroup is a one-shot animator (body-height ease on
//! `expanded.set(...)`; `animate_to` at `disclosure_group.rs` ~500). Like the
//! CrossFade one-shot (`behav_bug1_oneshot_tween_frozen_live.rs`), its trigger
//! sets a signal, so the FIRST post-trigger frame is `has_pending()`-dirty and
//! paints via the `Soon` arm — the body-height `Animated<f32>` track is minted
//! + armed during that paint. But from the SECOND frame on, the armed track
//! makes `about_to_wait` fold to `NextWake::At(_)`, and the platform's
//! `Soon`-only redraw fan-out means the **tween frames never paint**. The user
//! sees the section SNAP open (or jump on a later incidental `Soon`) instead of
//! easing its body height smoothly.
//!
//! This witness drives [`HeadlessHarness::advance_live`] (which paints only when
//! the real platform gate `should_request_redraw` would) over an expand toggle:
//!
//! - the MINT frame is force-painted via `tick_n(1)` to arm the body-height
//!   track (the faithful stand-in for the real app's owner-scoped `Soon`; a bare
//!   test `expanded.set` is not owner-attributed so `window_needs_redraw` would
//!   miss the mint — a harness fidelity detail, not the bug under test), and
//! - the TWEEN frames DO NOT paint at HEAD (`painted == false`, `wake == At(_)`)
//!   while the body-height ease advances invisibly in the registry — so the
//!   assertion that they SHOULD paint is **RED at HEAD for the right reason**,
//!   GREEN only when Bug #1 is fixed (the fan-out also serves At-wakes that need
//!   paint).
//!
//! DisclosureGroup is an identical-pattern sibling of the CrossFade one-shot
//! (its tween frames freeze the same way). Held on a branch until the fix lands.

#![forbid(unsafe_code)]

use openapp::Styled;
use std::time::Duration;

use openapp::{
    column, container, Color, Dimension, DisclosureGroup, Paint, Signal, Sizable, WidgetApp,
};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine). ──────

use openapp_test_worker::on_main;

/// A vivid, tall solid body — construction mirrors
/// `behav_disclosure_group_expand_animates.rs` `build_body`: a solid-fill
/// container wrapping a FIXED-size child so the connected natural-measure pass
/// commits a definite body height (the tween's target). A tall body makes the
/// body-height ease many pixels deep, so the eased track animates for a wide,
/// flake-proof window across the advance_live run.
const BODY_H: f32 = 180.0;
const BODY_W: f32 = 240.0;
const BODY_COLOR: Color = Color::rgb(0x10, 0x60, 0xE0);

/// Slow (4s) duration so the body-height tween is still easing across every one
/// of the advance_live tween frames below — the armed track keeps
/// `window_needs_redraw`/`At` true for the whole run.
const SLOW_DURATION: Duration = Duration::from_millis(4000);

const STEP_MS: u64 = 20; // ~fps cadence; the harness clamps oversized per-tick deltas.
const TWEEN_FRAMES: usize = 8; // sampled well within the 4s easing window.

fn build_body() -> impl openapp_widget::Widget + 'static {
    container().background(Paint::Solid(BODY_COLOR)).body(
        container()
            .width(Dimension::Px(BODY_W))
            .height(Dimension::Px(BODY_H)),
    )
}

// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=bug1-live-paint-witness; mechanism=a DisclosureGroup expand toggle paints its mint frame (Soon, force-painted) but its body-height TWEEN frames fold to At and never paint live under advance_live; RED at HEAD (tween painted=false) until Bug #1 is fixed
#[test]
fn disclosure_expand_tween_frames_paint_live() {
    on_main(|| {
        // Reduce-motion OFF — a real (non-instant) body-height ease is scheduled
        // (a snap would settle immediately and leave no animating tween frames).
        set_reduce_motion_for_test(false);

        let expanded: Signal<bool> = Signal::new(false);
        let root = || {
            let dg = DisclosureGroup::new("Section", expanded.clone()).body(build_body());
            WidgetApp::root(column().child(dg))
        };
        let app = WidgetApp::new_once(root).theme(Signal::new(slow_motion_theme()));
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
        }; // steady state, collapsed.
        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // THE TOGGLE — enqueues the reactive rebuild that mints + arms the
        // body-height track. `tick_n(1)` force-paints the MINT frame (as the
        // existing disclosure pixel witness does) to arm the track. In the real
        // app this mint frame paints via the trigger's owner-scoped `Soon`; the
        // headless force-paint is the faithful stand-in (a bare test
        // `expanded.set` is not owner-attributed, so `window_needs_redraw` would
        // miss it on the mint — a harness fidelity detail, not the bug under
        // test). AFTER the mint the tween is ARMED, so from here
        // `window_needs_redraw` is true via the animation itself.
        expanded.set(true);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: after the expand's mint frame the body-height tween \
             must be armed (window_needs_redraw(MAIN)==true via the active track)"
        );

        // TWEEN frames: the body-height track is now armed → about_to_wait folds
        // to At → the Soon-only fan-out skips them. Collect the gate outcome.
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

        // Anchor (green now AND after the fix): during the ease the window
        // animates, so its wake is the At deadline. Also confirms the fixture
        // actually armed a real (non-instant) tween — a reduce-motion snap would
        // settle immediately and leave no animating tween frames.
        assert!(
            tween_at >= 1,
            "fixture/anchor: at least one tween frame must be an At-wake (the \
             body-height ease is animating); got {tween_at} of {TWEEN_FRAMES}"
        );

        // Bug #1 (RED at HEAD): the tween frames never paint — the body-height
        // ease advances invisibly in the registry and the user sees a snap, not
        // an easing expand. GREEN when the fix fans request_redraw to At-wakes
        // that need paint.
        assert!(
            tween_painted >= 1,
            "BUG #1: NONE of the {TWEEN_FRAMES} DisclosureGroup body-height TWEEN \
             frames paint live (all painted=false; the ease is frozen mid-expand) \
             — the section snaps open instead of easing. GREEN when the fix serves \
             At-wakes that need paint."
        );
    });
}

/// Card `w3-25`: the ease's length is the theme's `ExpandCollapse` motion
/// role, so the slow ease is the app theme's `standard` step stretched to
/// [`SLOW_DURATION`].
fn slow_motion_theme() -> openapp::Theme {
    let mut theme = openapp::Theme::system();
    theme.motion.standard = SLOW_DURATION;
    theme
}
