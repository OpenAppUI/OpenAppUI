//! **Bug #1 — the NumberField out-of-range clamp SHAKE freezes its TWEEN
//! frames in the live loop.**
//!
//! WIDGETS.md §34 L1376: "Out-of-range values clamp on commit with a brief
//! shake animation." That shake is a lazily-minted `Animated<f32>` PROGRESS
//! track (0 → 1 over a ~300ms `Linear` duration, `number/mod.rs`
//! `SHAKE_DURATION`), launched by `trigger_shake` on a clamp-MOVED commit and
//! mapped to a damped-sinusoid horizontal displacement by `shake_offset_curve`.
//! The leaf-path paint body reads the track with a SUBSCRIBING `.get()` so every
//! animation tick marks the field paint-dirty — a per-frame paint-dirty
//! ONE-SHOT, the same live-freeze class as the CrossFade tween
//! (`behav_bug1_oneshot_tween_frozen_live.rs`).
//!
//! The commit that fires the shake sets the bound value (a `Soon`-dirty frame),
//! so the FIRST post-commit frame paints via the `Soon` arm and mints + arms the
//! shake track. But from the SECOND frame on, the armed track folds
//! `about_to_wait` to `NextWake::At(_)`, and the platform's `Soon`-only
//! `request_redraw` fan-out means the **shake tween frames never paint**. The
//! user sees the field snap at the clamped value with NO shake — the reject
//! animation is invisible.
//!
//! This witness mounts a `number_field` on the LEAF path (no text-model
//! registry installed → the pre-substrate leaf render path, where the shake is
//! the paint-body x offset), focuses it, and triggers the shake with a real
//! Enter `KeyDown` through the runtime dispatch chain (the leaf Enter arm's
//! `commit()` → clamp-moved → `trigger_shake`). It then drives
//! [`HeadlessHarness::advance_live`] (which paints only when the real platform
//! gate would) over the shake tween window:
//!
//! - the MINT frame paints (the commit's `Soon`) — force-painted via `tick_n(1)`
//!   to arm the track (a bare test signal-set is not owner-scope-attributed, so
//!   `window_needs_redraw` would miss it on the mint; the force-paint sidesteps
//!   that harness-fidelity detail — after the mint the track itself arms the
//!   window), and
//! - the TWEEN frames DO NOT paint at HEAD (`painted == false`, `wake == At(_)`)
//!   while the shake advances invisibly in the registry — so the assertion that
//!   they SHOULD paint is **RED at HEAD for the right reason**, GREEN only when
//!   Bug #1 is fixed (the fan-out also serves At-wakes that need paint).

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp::{column, number_field, Signal, WidgetApp};
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Key, Modifiers, MouseButton, Point, WindowId};
use openapp_widget::animation::set_reduce_motion_for_test;

// ── Singleton-worker thread pin (signals runtime is main-thread-affine). ──────

use openapp_test_worker::on_main;

// The shake is ~300ms; keep N*STEP comfortably under it so the track is still
// animating for the whole sampled tween window (the `At`-anchor holds every
// frame). 6 * 30 = 180ms < 300ms.
const STEP_MS: u64 = 30;
const TWEEN_FRAMES: usize = 6;

// A point inside the field's text region, clear of the 18px stepper strip on
// the right edge (the field is the sole `column` child at the window top-left,
// so its bounds are (0,0,120,28)).
const FIELD_POINT: Point = Point::new(40.0, 14.0);

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug1-live-paint-witness; mechanism=a NumberField out-of-range clamp shake (Animated<f32> §34) paints its mint frame (Soon) but its TWEEN frames fold to At and never paint live under advance_live; RED at HEAD (tween painted=false, shake frozen) until Bug #1 is fixed
#[test]
fn numberfield_shake_tween_frames_paint_live() {
    on_main(|| {
        // Reduce-motion OFF — `animate_to` schedules a REAL eased shake (a
        // reduce-motion snap would settle immediately with no tween frames).
        set_reduce_motion_for_test(false);

        // Bound value 50.0 with [0, 10]: Enter commits, the clamp MOVES 50 → 10,
        // and `trigger_shake` launches the §34 shake. No text-model registry is
        // installed, so the field stays on the LEAF render path (the shake is
        // the paint-body x offset read with a subscribing `.get()`).
        let value: Signal<Option<f32>> = Signal::new(Some(50.0));
        let field = number_field(value.clone()).min(0.0).max(10.0).step(1.0);
        let body = || WidgetApp::root(column().child(field));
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
        }; // steady state at the (unclamped) painted value.
        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // Focus the field (leaf mode is_focusable == true), then fire Enter
        // through the real dispatch chain: the leaf `KeyDown(Enter)` arm runs
        // `commit()`, which re-clamps the out-of-range bound value (50 → 10) and
        // — because the clamp MOVED it — calls `trigger_shake`, minting + arming
        // the shake track. `tick_n(1)` force-paints the MINT frame (in the real
        // app this paints via the commit's owner-scoped `Soon`; the headless
        // force-paint is the faithful stand-in — a bare set is not
        // owner-attributed, a harness-fidelity detail, not the bug under test).
        // AFTER the mint the shake is ARMED, so `window_needs_redraw` is true via
        // the animation itself.
        {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = FIELD_POINT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert_eq!(
            value.peek().unwrap(),
            10.0,
            "fixture guard: the Enter commit must clamp the out-of-range 50.0 to \
             max 10.0 (the clamp-moved commit is what launches the shake)"
        );
        assert!(
            harness.app().window_needs_redraw(WindowId::MAIN),
            "fixture guard: after the clamp-moved commit's mint frame the shake \
             must be armed (window_needs_redraw(MAIN)==true via the active shake \
             track)"
        );

        // TWEEN frames: the shake track is now armed → about_to_wait folds to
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

        // Anchor (green now AND after the fix): during the shake the window
        // animates, so its wake is the At deadline. Also confirms the fixture
        // armed a REAL (non-instant) shake — a reduce-motion snap would settle
        // immediately and leave no animating tween frames.
        assert!(
            tween_at >= 1,
            "fixture/anchor: at least one tween frame must be an At-wake (the \
             shake is animating); got {tween_at} of {TWEEN_FRAMES}"
        );

        // Bug #1 (RED at HEAD): the shake tween frames never paint — the shake
        // advances invisibly in the registry and the user sees the field snap at
        // the clamped value with NO reject animation. GREEN when the fix fans
        // request_redraw to At-wakes that need paint.
        assert!(
            tween_painted >= 1,
            "BUG #1: NONE of the {TWEEN_FRAMES} NumberField SHAKE tween frames \
             paint live (all painted=false; the shake is frozen) — the field \
             snaps at the clamped value with no reject shake. GREEN when the fix \
             serves At-wakes that need paint."
        );
    });
}
