//! **Bug #1 — a Sidebar `visible` toggle freezes its width-ease TWEEN frames
//! in the live loop.**
//!
//! The Sidebar is a one-shot-tween sibling of the CrossFade witness
//! (`behav_bug1_oneshot_tween_frozen_live.rs`): toggling the `visible`
//! signal arms an `Animated<f32>` (sidebar.rs `structural_placement` →
//! `animate_to(target)`, the 2026-07-07 connected-path re-home) that eases the
//! sidebar width from open → 0 over the animation duration. The FIRST
//! post-toggle frame is `has_pending()`-dirty and paints via the `Soon` arm —
//! the width track is armed during that solve. But from the SECOND frame on,
//! the armed track folds `about_to_wait` to `NextWake::At(_)`, and the
//! platform's `Soon`-only redraw fan-out means the **tween frames never paint**.
//! The user sees the sidebar SNAP to its start state and then jump to collapsed
//! on some later incidental `Soon`, instead of easing shut.
//!
//! This witness drives [`HeadlessHarness::advance_live`] (which paints only when
//! the real platform gate would) over a `visible.set(false)` collapse:
//!
//! - the MINT frame is force-painted (`tick_n(1)`) to arm the width track — the
//!   faithful stand-in for the real app's owner-scoped `Soon` trigger frame
//!   (a bare test `visible.set` is not owner-attributed, so `window_needs_redraw`
//!   would miss it on the mint — a harness fidelity detail, not the bug), and
//! - the TWEEN frames DO NOT paint at HEAD (`painted == false`, `wake == At(_)`)
//!   while the width eases invisibly in the registry — so the assertion that
//!   they SHOULD paint is **RED at HEAD for the right reason**, GREEN only when
//!   Bug #1 is fixed (the fan-out also serves At-wakes that need paint).

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{row, sidebar, spacer, Signal, WidgetApp};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine). ──────

use openapp_test_worker::on_main;

/// Sidebar target width (matches the sibling `behav_sidebar_toggle_animates`).
const SIDEBAR_WIDTH: f32 = 200.0;

/// ≈1.67 s — the theme's `ExpandCollapse` step for this witness (card
/// `w3-25`; was `animation_speed(0.01)` → `1/0.01/60`), wide enough that the sampled tween window
/// lands robustly inside the easing window on a loaded machine.
const SLOW_DURATION: Duration = Duration::from_millis(1667);

const STEP_MS: u64 = 45; // ~ real frame cadence; the harness clamps oversized deltas.
const TWEEN_FRAMES: usize = 8; // sampled well within the ~1.67s ease window.

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug1-live-paint-witness; mechanism=a Sidebar visible-toggle arms the connected-path Animated<f32> width ease — the mint frame paints (Soon) but the width-tween frames fold to At and never paint live under advance_live; RED at HEAD (tween painted=false) until Bug #1 is fixed
#[test]
fn sidebar_toggle_tween_frames_paint_live() {
    on_main(|| {
        // Reduce-motion OFF — a real (non-instant) width ease is scheduled
        // (a snap would settle immediately and leave no tween frames).
        set_reduce_motion_for_test(false);

        let visible: Signal<bool> = Signal::new(true);
        let width: Signal<f32> = Signal::new(SIDEBAR_WIDTH);

        // Construction cribbed verbatim from behav_sidebar_toggle_animates.rs
        // (the GREEN force-paint witness) — only the drive loop differs.
        let body = || {
            WidgetApp::root(
                row()
                    .child(
                        sidebar(spacer())
                            .visible(visible.clone())
                            .resizable_width(width.clone())
                            .resizable(true),
                    )
                    .child(spacer()),
            )
        };
        let app = WidgetApp::new_once(body).theme(Signal::new(slow_motion_theme()));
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
        }; // steady state, sidebar open.
        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // THE TOGGLE — enqueues the reactive re-solve that arms the width track
        // (`structural_placement` → `animate_to(0.0)`). `tick_n(1)` force-paints
        // the MINT frame (as the sibling force-paint witness does) to arm the
        // track. In the real app this frame paints via the trigger's
        // owner-scoped `Soon`; the headless force-paint is the faithful
        // stand-in (a bare test `visible.set` is not owner-attributed, so
        // `window_needs_redraw` would miss it — a harness fidelity detail, not
        // the bug under test). AFTER the mint the width ease is ARMED, so from
        // here `window_needs_redraw` is true via the animation itself.
        visible.set(false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: after the toggle's mint frame the width ease must be armed \
             (window_needs_redraw(MAIN)==true via the active width track)"
        );

        // TWEEN frames: the width track is now armed → about_to_wait folds to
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

        // Anchor (green now AND after the fix): during the ease the window
        // animates, so its wake is the At deadline. Also confirms the fixture
        // actually armed a real (non-instant) ease — a reduce-motion snap would
        // settle immediately and leave no animating tween frames.
        assert!(
            tween_at >= 1,
            "fixture/anchor: at least one tween frame must be an At-wake (the width \
             ease is animating); got {tween_at} of {TWEEN_FRAMES}"
        );

        // Bug #1 (RED at HEAD): the tween frames never paint — the width eases
        // invisibly in the registry and the user sees a snap, not a slide-shut.
        // GREEN when the fix fans request_redraw to At-wakes that need paint.
        assert!(
            tween_painted >= 1,
            "BUG #1: NONE of the {TWEEN_FRAMES} Sidebar width-ease TWEEN frames paint \
             live (all painted=false; the ease is frozen mid-collapse) — the toggle \
             snaps instead of sliding. GREEN when the fix serves At-wakes that need \
             paint."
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
