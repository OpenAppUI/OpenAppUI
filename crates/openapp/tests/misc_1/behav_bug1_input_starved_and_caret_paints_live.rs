//! **Bug #1 — the MECHANISM anchors: input is STARVED during an animation, yet
//! the caret's `Soon`-based blink IS served live.** Together these two tests pin
//! that the fix must be SURGICAL: it must serve the `At`-wake that a
//! continuously-animating window folds to (so input owed a paint is not starved)
//! WITHOUT regressing the `Soon`-driven blink that already paints today.
//!
//! The whole class blind spot (see `behav_bug1_continuous_animation_frozen_live.rs`
//! and `behav_bug1_oneshot_tween_frozen_live.rs`) is that the live winit handler's
//! sole `request_redraw` fan-out fires ONLY on [`NextWake::Soon`]
//! (`should_request_redraw` = `matches!(wake, Soon) && needs`). A window that is
//! animating folds `about_to_wait` to [`NextWake::At`] (the `any_animating`
//! carve-out), so it never gets a redraw requested — even for a genuine user
//! interaction that owes a paint. Meanwhile a caret blink fires through the
//! interval `Soon` arm, so it IS served. These two facts are the FIX SHAPE.
//!
//! Both tests drive [`HeadlessHarness::advance_live`], which paints ONLY IF the
//! SSOT platform gate ([`crate::app::should_request_redraw`], the SAME oracle the
//! winit handler uses) says the live loop would — so they observe the REAL live
//! behavior, not the force-paint every `advance`/`tick` does.
//!
//! ── (A) `input_during_animation_is_starved_live` — RED at HEAD ──────────────
//! Mount a bare-root `ProgressSpinner` (animates continuously). While it animates,
//! dispatch a real `MouseDown` over it (a pseudo-state press that OWES a paint).
//! One `advance_live`: the window is animating, so its wake is `At(_)` and the
//! `Soon`-only gate STARVES the interaction — `painted == false` at HEAD. This
//! test asserts the FIXED behavior (`painted == true`: the interaction's frame is
//! served), so it is RED at HEAD for the right reason and GREENs only when the fix
//! also fans `request_redraw` to `At`-wakes that need paint. The `wake == At(_)`
//! anchor proves the animation (not something else) is the starving cause. The run
//! is kept under one lap so the window stays animating throughout.
//!
//! ── (B) `pseudo_state_press_paints_live_NON_VACUITY_anchor` — GREEN now/after ─
//! The NON-VACUITY proof for the whole witness family. Mount a `Button`, dispatch
//! a real `MouseDown` PRESS over it — a pseudo-state (`:active`) transition that
//! marks the process-global `pending_paint`. That makes `about_to_wait` return
//! `Soon` (the `has_pending()` arm) with `window_needs_redraw(MAIN) == true`, so
//! `should_request_redraw(Soon, true)` is `true` and `advance_live` PAINTS the
//! frame. It demonstrates two things at once:
//!   (1) `advance_live` returns `painted == true` when the live loop genuinely
//!       paints, so the family's RED witnesses (spinner / bar / cross-fade / the
//!       (A) input-starve above) are NON-VACUOUS — the harness is not a broken
//!       always-false gate; and
//!   (2) the eventual `At`-serving fix must NOT regress the `Soon` pseudo-state
//!       fan-out that already paints today (a must-not-regress).
//!
//! Anchor choice — WHY a button PRESS and not a caret blink. The task's primary
//! suggestion was a focused-`TextField` caret blink. Under this headless seam a
//! freshly-focused single-line field's blink stays SOLID: the focusing click sets
//! `caret_activity_pending`, and the pause-on-type arm of `on_blink_tick` forces
//! the caret solid on every fire (verified: the caret never toggles and the wake
//! stays `At` even under the force-painting `advance` reference drive), so it does
//! NOT reliably produce a `Soon`-served frame in this fixture. The task explicitly
//! blesses a SIMPLER anchor — "any scenario where advance_live legitimately
//! returns painted=true via the Soon path (e.g. a button hover press)". The button
//! PRESS is exactly that, and is strictly more robust: the pseudo-state transition
//! is deterministic and rides the SAME `Soon`/`pending_paint` fan-out the RED
//! siblings depend on being real. Held on a branch with the RED sibling until the
//! fix lands.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{button, column, container, ProgressSpinner, WidgetApp};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{Modifiers, MouseButton, Point, WindowId};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Sizable;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine;
//    copied verbatim from the sibling Bug #1 witnesses). ─────────────────────

use openapp_test_worker::on_main;

// ─────────────────────────────────────────────────────────────────────────
// (A) INPUT STARVED DURING AN ANIMATION — RED at HEAD.
// ─────────────────────────────────────────────────────────────────────────
// The spinner animates continuously; during that animation the window's wake
// folds to `At`, and the `Soon`-only redraw gate never serves a frame — so a
// real interaction dispatched over the spinner is starved (its paint is never
// requested). This proves it is INPUT, not just the animation itself, that the
// live loop drops. Kept UNDER one 1200ms lap so the spinner keeps animating for
// the whole run (the lap re-arm runs only inside `paint()`, which never runs on
// the never-painting `advance_live` path).
//
// SEAM-TEST-TAXONOMY: cell=D9×L8; kind=bug1-live-paint-witness; mechanism=a MouseDown pseudo-state press over a live-animating ProgressSpinner owes a paint, but the animating window's At-wake makes the Soon-only gate STARVE the interaction (advance_live painted=false); RED at HEAD until Bug #1 is fixed
#[test]
fn input_during_animation_is_starved_live() {
    on_main(|| {
        // Reduce-motion OFF — the spinner runs a REAL continuous rotation (so the
        // window genuinely animates and its wake folds to `At`).
        set_reduce_motion_for_test(false);

        let app = WidgetApp::new(|| WidgetApp::root(ProgressSpinner::new().size(200.0)));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Warm up (force-paint) so the rotation track is minted + armed and the
        // first frame's pixels exist as the frozen baseline.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );
        // Fixture guard: the spinner IS animating (armed rotation track), so the
        // window genuinely needs paint. If this is false the test proves nothing.
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: a freshly-mounted continuous ProgressSpinner must \
             report window_needs_redraw(MAIN)==true (it is animating)"
        );

        // THE INTERACTION — a real MouseDown pseudo-state press over the spinner
        // (centered in the 200x200 spinner mounted at the viewport origin). A
        // press owes a paint (pseudo-state). Dispatch it while the spinner
        // animates.
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(100.0, 100.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // ONE live frame after the interaction. Small delta so the spinner stays
        // well under its 1200ms lap → it keeps animating → wake stays `At`.
        let frame = harness.advance_live(Duration::from_millis(30));

        // Anchor (green now AND after the fix): the window is animating, so its
        // wake is the `At` animation deadline — THIS is what starves the input at
        // HEAD (the `Soon`-only gate skips `At`). The fix ADDS a fan-out for `At`
        // that needs paint; it does NOT flip an animating window to `Soon`.
        assert!(
            matches!(frame.wake, NextWake::At(_)),
            "anchor: while the ProgressSpinner animates the window's wake must be \
             At(_) (the animation deadline) — that is the reason the interaction \
             is starved at HEAD"
        );

        // Bug #1 (RED at HEAD): the live gate never requests a paint for the
        // `At`-wake, so the interaction's owed frame is dropped — input is
        // starved during an animation. GREEN when the fix serves `At`-wakes that
        // need paint.
        assert!(
            frame.painted,
            "BUG #1: a real interaction (MouseDown) dispatched during a live \
             ProgressSpinner animation is STARVED — the animating window's wake is \
             At(_), so the Soon-only redraw gate drops the frame the press owes \
             (advance_live painted=false). This proves INPUT, not just the \
             animation, is frozen. GREEN when the fix fans request_redraw to \
             At-wakes that need paint."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (B) PSEUDO-STATE PRESS PAINTS LIVE — the NON-VACUITY anchor. GREEN now AND
//     after. The precise DUAL of test (A): a `Soon`-driven paint-need IS served.
// ─────────────────────────────────────────────────────────────────────────
// A MouseDown PRESS over a Button is a pseudo-state (`:active`) transition that
// marks the process-global `pending_paint`, so `about_to_wait` returns `Soon`
// (the `has_pending()` arm) with `window_needs_redraw(MAIN) == true` — and the
// live gate DOES serve it (`should_request_redraw(Soon, true)` is true). This is
// the SAME `Soon` fan-out the RED siblings assume is real; observing it paint
// here proves `advance_live` is not a broken always-false gate, and pins the
// must-not-regress: the `At`-serving fix must keep the `Soon` path painting.
//
// SEAM-TEST-TAXONOMY: cell=D9×L8; kind=bug1-live-paint-nonvacuity-anchor; mechanism=a MouseDown pseudo-state press over a Button marks pending_paint so about_to_wait→Soon with window_needs_redraw true, and advance_live SERVES it (painted=true) via the Soon fan-out; GREEN today and a must-not-regress after the fix
#[test]
fn pseudo_state_press_paints_live_non_vacuity_anchor() {
    on_main(|| {
        // Parity with the RED siblings (the press paint rides `pending_paint`,
        // not a tween, but keep the fixture consistent).
        set_reduce_motion_for_test(false);

        // A Button in a sized well so the press lands on a real hit-testable
        // target. (A bare leaf-root skips Renderable::layout; nest under a
        // container/column — the house idiom.)
        let root = || {
            let btn = button("Press me");
            let well = container().width(200.0).height(60.0).body(btn);
            WidgetApp::root(column().child(well))
        };
        let app = WidgetApp::new(root);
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
        };

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this anchor adjudicates the ENGAGED partial-repaint path"
        );
        // Fixture guard: BEFORE the press, a settled button owes no paint — so a
        // painted=true below is caused by the press, not a pre-existing dirty
        // state (this makes the non-vacuity proof specific to the Soon path).
        assert!(
            !harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: a settled Button must owe NO paint before the press \
             (window_needs_redraw(MAIN)==false) so the served frame below is \
             attributable to the press's pseudo-state transition"
        );

        // THE PRESS — a real MouseDown over the button's center (the 200x60 well
        // is mounted at the viewport origin). This drives the `:active`
        // pseudo-state transition, which marks the global `pending_paint`.
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(100.0, 30.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        // Fixture guard: the press made the window owe a paint (pending_paint).
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: after the press the window must owe a paint \
             (window_needs_redraw(MAIN)==true via the pseudo-state pending_paint)"
        );

        // Drive live frames; the FIRST is the `Soon`-served press frame. Collect
        // whether the gate ever served a paint AND ever via a `Soon` wake.
        const STEP_MS: u64 = 16;
        const FRAMES: usize = 4;
        let mut painted_frames = 0usize;
        let mut soon_frames = 0usize;
        for _ in 0..FRAMES {
            let f = harness.advance_live(Duration::from_millis(STEP_MS));
            if f.painted {
                painted_frames += 1;
            }
            if matches!(f.wake, NextWake::Soon) {
                soon_frames += 1;
            }
        }

        // Anchor (green now AND after the fix): the press paint rides the `Soon`
        // path — at least one live frame's wake is `Soon`. This confirms the
        // served paint below is the `Soon`/`pending_paint` fan-out the fix must
        // preserve (NOT an incidental `At`).
        assert!(
            soon_frames >= 1,
            "anchor: the pseudo-state press must produce at least one Soon-wake \
             frame (pending_paint folds about_to_wait to Soon); got {soon_frames} \
             of {FRAMES}. If zero, the press never marked pending_paint — the \
             anchor would be vacuous."
        );

        // THE NON-VACUITY PROOF (GREEN today, must-not-regress): at least one
        // `advance_live` frame reports painted=true. Because the press drives a
        // `Soon` wake AND `window_needs_redraw(MAIN)` is true,
        // `should_request_redraw(Soon, true)` is true and the live gate serves the
        // frame. This is the SAME `Soon` fan-out the RED siblings rely on being
        // real, and the fix must keep it painting.
        assert!(
            painted_frames >= 1,
            "NON-VACUITY: the pseudo-state press must be SERVED live — at least \
             one advance_live frame must report painted=true (the Soon-driven \
             press IS painted via the live gate). Got {painted_frames} of \
             {FRAMES}. If zero, either advance_live is a broken always-false gate \
             (which would make every RED Bug #1 witness vacuous) or the Soon \
             pseudo-state painting regressed."
        );
    });
}
