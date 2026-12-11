//! **Phase 5.8 follow-up — `HeadlessHarness::advance(delta)` drives the REAL
//! animation driver by an EXPLICIT delta.**
//!
//! # What this pins (band-aid-immune, REAL observable)
//!
//! `HeadlessHarness::tick()` runs `App::about_to_wait`, which in the framework
//! `WidgetApp` computes a WALL-CLOCK animation delta (`Instant::now()` minus the
//! previous tick, clamped) and feeds it to the per-window
//! `Runtime::advance_animations`. In a fast headless loop that wall-clock delta
//! is ~0, so an `Animated<f32>`-backed widget never progresses between bare
//! ticks — which is exactly why every prior `behav_p58_crossfade_*` witness
//! drives the fade through the per-widget `__set_track_values_for_test` /
//! `__snap_*_for_test` hooks instead of the production driver.
//!
//! The new `HeadlessHarness::advance(delta)` seam calls
//! `App::advance_animations(delta)` (the `WidgetApp` override runs the SAME
//! per-window `runtime.advance_animations(delta)` loop `about_to_wait`'s
//! animation arm uses, but with the EXPLICIT delta) and then `tick()`s. This
//! test mounts a REAL `CrossFade` (a genuine `Animated<f32>`-backed reactive
//! node), drives a real key-change swap so the node seeds its two 300ms fade
//! tracks, then `advance`s by HALF the duration and asserts BOTH live track
//! VALUES landed at the deterministic mid-point (~0.5) — read straight off each
//! track's wrapped `Signal<f32>` via `CrossFade::__track_values_for_test`
//! (`Animated::value_signal().get()`), the SAME value the per-subtree
//! `child_group_opacity` composite paints. This is the REAL interpolated value,
//! not a test-poked signal.
//!
//! # Why the real driver can now reach the swap-minted tracks
//!
//! `CrossFade::rebuild` mints its fade tracks via `crate::animated(...)`, which
//! registers a track with `current_animation_registry()` — `None` UNLESS the
//! rebuild body runs inside an animation scope. The reactive-rebuild drain
//! (`Runtime::dispatch_rebuild`) now wraps the rebuild body in
//! `with_animation_scope(&self.animations, ...)` (the same RAII wrap
//! `dispatch_event` uses, P4.12-fix1), so the swap-minted tracks register
//! against THIS window's registry and `advance_animations` ticks them. Before
//! that fix the tracks were orphaned and `advance` left them pinned at start.
//!
//! # AP#18 — the revert-replay that re-REDs this witness
//!
//! Revert the body of `WidgetApp::advance_animations`
//! (`crates/openapp-widget/src/app.rs`) to a no-op (drop the
//! `self.advance_all_window_animations(delta)` call), and `advance(half)` no
//! longer ticks the registry: the tracks stay at their seeded start values
//! (outgoing 1.0, incoming 0.0), so the mid-fade assertion (~0.5) fails RED.
//! Equivalently, reverting the `dispatch_rebuild` animation-scope wrap
//! (`crates/openapp-widget/src/runtime.rs`) re-orphans the tracks so the
//! registry has nothing to tick — same RED. The assertion is on the REAL
//! `Animated<f32>` interpolation, not a hook or a return value, so neither
//! revert can be masked.
//!
//! Run (single named target; the crate's dev-deps activate `__test-support` so
//! the `__*_for_test` accessors + `reactive_rebuild_queue_clone_for_test` are
//! available to this integration test):
//! ```text
//! cargo test -p openapp-widget --test harness_advance_drives_real_animation
//! ```

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{crossfade_from, CrossFade, WidgetApp};
use openapp_widgets::{column, container};

// ── Singleton-worker thread pin (the runtime is main-thread-affine; mirrors
//    debug_bounds_overlay_hotkey.rs). ─────────────────────────────────────────

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 120.0,
};

/// The `CrossFade` track duration (`reactive.rs`: `Duration::from_millis(300)`).
const TRACK_DURATION: Duration = Duration::from_millis(300);
/// Half the track duration — a single `advance(HALF)` lands a Linear-eased
/// track at its deterministic mid-point.
const HALF: Duration = Duration::from_millis(150);

/// Read the live `(outgoing, incoming)` fade-track values off the `CrossFade`
/// node — the REAL `Animated<f32>` interpolated values.
fn track_values(rt: &openapp_widget::Runtime, node_id: WidgetId) -> (Option<f32>, Option<f32>) {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn std::any::Any)
        .downcast_ref::<CrossFade<usize>>()
        .expect("node is CrossFade<usize>");
    node.__track_values_for_test()
}

fn is_animating(rt: &openapp_widget::Runtime, node_id: WidgetId) -> bool {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn std::any::Any)
        .downcast_ref::<CrossFade<usize>>()
        .expect("node is CrossFade<usize>");
    node.__is_animating_for_test()
}

#[test]
fn advance_drives_real_crossfade_track_to_midpoint() {
    on_main(|| {
        // ── Mount a real CrossFade keyed on a `Signal<usize>` under a Column
        //    root, exactly the demo's shape. Each key builds a colored
        //    Container subtree. ─────────────────────────────────────────────
        let key = Signal::new(0usize);
        let panel = crossfade_from(key.clone(), |k: &usize| {
            // A trivially distinct container per key — the swap mints a fresh
            // incoming subtree (so the fade actually seeds).
            let _ = *k;
            container()
        });
        let body = || WidgetApp::root(column().child(panel));
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // ── Install the CrossFade trigger via the production runtime accessor.
        //    (There is no production auto-finalize yet — the framework note in
        //    MEMORY tracks "forecast-panel consumer adoption" as deferred — so
        //    the test wires the trigger the way the witnesses do.) ──────────
        let node_id = {
            let rt = harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime present");
            let root = rt.root().expect("root mounted");
            let node_id = {
                (rt).find(openapp_platform::query::Query::of::<CrossFade<usize>>().in_subtree(root))
                    .first()
                    .copied()
            }
            .expect("CrossFade node mounted");
            let queue = rt.reactive_rebuild_queue_clone_for_test();
            let arena_ref = rt.arena();
            let w = arena_ref.get(node_id).expect("node resident");
            let node = (w as &dyn std::any::Any)
                .downcast_ref::<CrossFade<usize>>()
                .expect("node is CrossFade<usize>");
            node.finalize(queue);
            node_id
        };

        // Settle the initial build + layout + clocks.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Steady state: only the incoming track exists, fully faded IN (1.0),
        // no outgoing track, NOT animating.
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            assert!(
                !is_animating(rt, node_id),
                "steady state: no swap yet ⇒ the node must not be animating"
            );
            let (out0, in0) = track_values(rt, node_id);
            assert_eq!(out0, None, "no outgoing track before the first swap");
            assert_eq!(
                in0,
                Some(1.0),
                "the steady-state incoming track is fully faded IN (1.0)"
            );
        }

        // ── THE SWAP — a genuine `PartialEq` key change (0 -> 1). The trigger
        //    effect fires inside `flush()`, enqueues the rebuild; the next
        //    `tick`'s Step-5 drain runs `CrossFade::rebuild`, which (now inside
        //    the animation scope) seeds + REGISTERS the two fade tracks
        //    (outgoing 1.0, incoming 0.0) and starts them animating. ─────────
        key.set(1);
        openapp_signals::SignalRuntime::flush();
        harness.tick(); // drains the rebuild → tracks minted + registered + animating

        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            assert!(
                is_animating(rt, node_id),
                "after the swap the cross-fade must be in flight (both tracks seeded)"
            );
            let (out_seeded, in_seeded) = track_values(rt, node_id);
            // The tracks are seeded at their start values; `tick`'s OWN
            // wall-clock delta is ~0 so they have barely (if at all) moved.
            assert!(
                out_seeded.expect("outgoing track seeded") > 0.9,
                "right after the swap the outgoing track is still ~1.0 (a bare \
                 tick's wall-clock delta is ~0); got {out_seeded:?}"
            );
            assert!(
                in_seeded.expect("incoming track seeded") < 0.1,
                "right after the swap the incoming track is still ~0.0; got {in_seeded:?}"
            );
        }

        // ── DRIVE THE REAL FADE by an EXPLICIT half-duration delta. This is
        //    the load-bearing call: `advance(HALF)` runs the production
        //    `runtime.advance_animations(HALF)` over the REGISTERED tracks, so
        //    a Linear-eased 300ms track lands at t = 0.5. ───────────────────
        let _ = harness.advance(HALF);

        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            let (out_mid, in_mid) = track_values(rt, node_id);
            let out_mid = out_mid.expect("outgoing track present mid-fade");
            let in_mid = in_mid.expect("incoming track present mid-fade");

            // The expected mid-point. `tick`'s own residual wall-clock delta is
            // tiny but nonzero, so use a tolerance band rather than equality.
            // outgoing: 1.0 -> 0.0, so at t≈0.5 it is ≈0.5; incoming: 0.0 ->
            // 1.0, so ≈0.5. The explicit HALF step is what moved them off the
            // seeded extremes — the proof the real driver ran.
            let half = HALF.as_secs_f32() / TRACK_DURATION.as_secs_f32(); // 0.5
            let lo = half - 0.15;
            let hi = half + 0.15;
            assert!(
                out_mid > lo && out_mid < hi,
                "REAL DRIVER: advance(HALF) must tick the OUTGOING track from \
                 ~1.0 toward 0.0 to its ~{half} mid-point. Got {out_mid}. If \
                 this is still ~1.0 the explicit-delta driver did not run \
                 (WidgetApp::advance_animations reverted to a no-op, OR the \
                 swap-minted track is orphaned because the rebuild body lost \
                 its animation scope)."
            );
            assert!(
                in_mid > lo && in_mid < hi,
                "REAL DRIVER: advance(HALF) must tick the INCOMING track from \
                 ~0.0 toward 1.0 to its ~{half} mid-point. Got {in_mid}."
            );
            // The two tracks cross at the mid-point — sanity that they moved in
            // opposite directions, not in lockstep.
            assert!(
                (out_mid - in_mid).abs() < 0.2,
                "at the half-way point the outgoing (1->0) and incoming (0->1) \
                 tracks must be near each other (both ~0.5). Got out={out_mid}, \
                 in={in_mid}."
            );
            assert!(
                is_animating(rt, node_id),
                "at the half-way point the fade is still in flight (not yet complete)"
            );
        }

        // ── DRIVE TO COMPLETION — a second explicit step past the remaining
        //    duration finishes the fade. The outgoing track reaches 0.0 and
        //    `is_animating()` flips false (the completion poll then drops the
        //    outgoing subtree). ─────────────────────────────────────────────
        let _ = harness.advance(TRACK_DURATION);
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            assert!(
                !is_animating(rt, node_id),
                "after advancing past the full duration the fade must be complete"
            );
            let (_out_done, in_done) = track_values(rt, node_id);
            assert_eq!(
                in_done,
                Some(1.0),
                "the incoming track has fully faded IN (1.0) at completion"
            );
        }
    });
}
