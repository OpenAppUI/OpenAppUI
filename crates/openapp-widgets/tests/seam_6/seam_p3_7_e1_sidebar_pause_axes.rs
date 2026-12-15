//! P3.7.17 — Sidebar (`Animated<f32>`) per-consumer pause-discipline
//! mechanism witnesses. Closes Matrix-3 cells:
//!   Sidebar × {occluded-pause, power-pause, symmetric-resume}.
//!
//! Plus a per-consumer re-assertion that reduce-motion overrides
//! pause discipline at the Sidebar level (Pitfall 5 in the spec).
//!
//! # What this pins
//!
//! The Sidebar internally owns an `Animated<f32>` for `current_width`
//! (`crates/openapp-widgets/src/sidebar.rs:361`). When `visible` flips
//! collapsed → expanded the production code calls
//! `Animated::animate_to(target_width)` and the runtime's animation
//! registry ticks the wrapped signal on every frame until elapsed >=
//! duration. The generic runtime path was tested in
//! `seam_animated_value_lifecycle.rs::seam_animation_does_not_advance_while_occluded`
//! and `seam_p4_1b_power_notification_pause_regardless_of_occluded.rs` —
//! but NO test booted the actual Sidebar widget, started an expand
//! animation, occluded the window mid-frame, and asserted the
//! `current_rendered_width()` does not advance. This file is the
//! load-bearing per-consumer witness for Matrix 3 row 1.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert the occluded short-circuit at
//!   `crates/openapp-widget/src/runtime.rs::advance_animations` (the
//!   `if self.occluded.get() { return false; }` head) → all 3 occluded
//!   axes here flip RED (the Sidebar's `Animated<f32>` would tick to
//!   target during the occluded window).
//! - Revert the power-pause short-circuit (`if self.power_paused.get()
//!   { return false; }`) → both power axes here flip RED.
//! - Revert the symmetric-resume composition (a future refactor that
//!   resumes on EITHER one clearing instead of BOTH) → symmetric-
//!   resume axes flip RED — the Sidebar's `Animated<f32>` would tick
//!   through to target after releasing only one source.
//!
//! # Maker honesty — wall-clock dependency
//!
//! Sidebar's `Animated<f32>` ticks against the `delta` supplied to
//! `Runtime::advance_animations` — this is a MOCKED-DELTA path (not
//! `Instant::now`), so the tests here drive synthetic ticks like the
//! sibling `seam_animated_value_lifecycle.rs` baseline. No real
//! wall-clock dependency in this file. (Caret-blink siblings use
//! `set_wall_clock_for_test` per their own file's preamble.)

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_platform_services::{MockPowerService, PowerState};
use openapp_signals::Signal;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Runtime;
use openapp_widgets::{sidebar, Sidebar};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Minimal-content leaf (mirrors sidebar_reduce_motion.rs) ───────────

struct EmptyLeaf;

impl openapp_widget::Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(
            openapp_geo::Size::default(),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Helpers ─────────────────────────────────────────────────────────

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1) // never zero
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

fn make_sidebar(visible: Signal<bool>, width: Signal<f32>) -> Sidebar<EmptyLeaf> {
    sidebar(EmptyLeaf)
        .visible(visible)
        .resizable_width(width)
        .resizable_width_range(0.0..=f32::INFINITY)
}

/// Boot a fresh runtime + Sidebar in collapsed (visible=false) state,
/// then flip visible=true to trigger the expand animation. Returns the
/// runtime + Sidebar so the test can drive `advance_animations` ticks.
///
/// The closure-runs-inside-scope pattern mirrors
/// `sidebar_reduce_motion.rs::seam_sidebar_animated_expand_reduce_motion_off_emits_multiple_frames`
/// so the inner `Animated<f32>` registers with THIS runtime's
/// animation list (Pitfall 6 in the spec).
fn boot_sidebar_expanding(runtime: &Runtime) -> Sidebar<EmptyLeaf> {
    runtime.scope_run(|| {
        let visible = Signal::<bool>::new(false);
        let width = Signal::<f32>::new(240.0);
        let sb = make_sidebar(visible.clone(), width);
        // Lazy-init the Animated<f32> by reading current width
        // (Pitfall 4 — Sidebar `Animated<f32>` lazy-init on first
        // layout/width read).
        let initial = sb.__p3_11_current_width();
        assert!(
            (initial - 0.0).abs() < 1e-3,
            "with visible=false, initial rendered width is 0; got {initial}"
        );
        // Trigger animate_to(target) by flipping visible.
        visible.set(true);
        sb.__p3_11_drive_animation_to_target();
        sb
    })
}

// ─── Tests ────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Sidebar Animated<f32> width interpolation does NOT advance while Runtime::set_occluded(true); width stays at start value across multiple frame ticks; per-consumer composition of [A11] axis at Sidebar level
#[test]
fn sidebar_animated_width_does_not_advance_while_occluded() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();
        let sb = boot_sidebar_expanding(&runtime);

        // Confirm the animation is in flight at start.
        assert!(
            sb.__p3_11_is_animating(),
            "pre-occlusion: Sidebar Animated<f32> must be active after \
             visible.set(true) + drive_animation_to_target"
        );
        let start_width = sb.__p3_11_current_width();
        assert!(
            (start_width - 0.0).abs() < 1e-3,
            "pre-occlusion: width must still be at start (0.0); got {start_width}"
        );

        // Occlude the window BEFORE any tick. Drive what would
        // otherwise complete the animation (the `ExpandCollapse` role,
        // 200ms ≈ 13 frames at 60Hz — card `w3-25`, was ~116ms; 500ms is
        // well past).
        runtime.set_occluded(true);
        for _ in 0..32 {
            let active = runtime.advance_animations(Duration::from_millis(16));
            // Per `runtime.rs:880` the occluded short-circuit returns
            // false BEFORE iterating the registry, so the rendered
            // width is held at the pre-occlusion baseline.
            assert!(
                !active,
                "occluded runtime: advance_animations must return false \
                 (short-circuit at top of advance_animations)"
            );
        }
        let post_width = sb.__p3_11_current_width();
        assert!(
            (post_width - start_width).abs() < 1e-3,
            "occluded: Sidebar width must NOT advance past start \
             ({start_width}); got {post_width}. Mechanism: \
             Runtime::advance_animations short-circuits on \
             self.occluded.get() per runtime.rs:880, so the registered \
             Animated<f32> tickable for the sidebar never ticks."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Sidebar Animated<f32> width resumes interpolating after Runtime::set_occluded(false); width advances from where it paused; per-consumer composition of [A11] resume axis at Sidebar level
#[test]
fn sidebar_animated_width_resumes_after_unocclusion() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();
        let sb = boot_sidebar_expanding(&runtime);

        // Tick a couple of frames pre-occlusion so the width is
        // strictly between 0 and target.
        runtime.advance_animations(Duration::from_millis(16));
        runtime.advance_animations(Duration::from_millis(16));
        let pre = sb.__p3_11_current_width();
        assert!(
            pre > 0.0 && pre < 240.0,
            "pre-occlusion: Sidebar width must be strict-intermediate; got {pre}"
        );

        // Occlude — drive many frames; width stays at `pre`.
        runtime.set_occluded(true);
        for _ in 0..30 {
            runtime.advance_animations(Duration::from_millis(16));
        }
        let during = sb.__p3_11_current_width();
        assert!(
            (during - pre).abs() < 1e-3,
            "during occlusion: width frozen at {pre}; got {during}"
        );

        // Unocclude — the next ticks must advance the width.
        runtime.set_occluded(false);
        for _ in 0..40 {
            if !sb.__p3_11_is_animating() {
                break;
            }
            runtime.advance_animations(Duration::from_millis(16));
        }
        let post = sb.__p3_11_current_width();
        assert!(
            post > pre + 1.0,
            "post-unocclusion: width must advance past pre-occlusion \
             value {pre}; got {post}. Mechanism: Runtime::set_occluded(false) \
             clears the occluded flag and (since power is not paused) \
             publishes the baseline shift so subsequent ticks resume \
             interpolation."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Sidebar Animated<f32> width does NOT advance while MockPowerService triggered WillSleep; per-consumer composition of [A12] axis at Sidebar level
#[test]
fn sidebar_animated_width_does_not_advance_while_power_will_sleep() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();
        let sb = boot_sidebar_expanding(&runtime);

        // Wire MockPowerService BEFORE WillSleep so the runtime's
        // reactive effect (`install_power_service`) is armed.
        let power = MockPowerService::new();
        runtime.install_power_service(&power);

        // Confirm pre-condition: NOT occluded — isolates power axis.
        assert!(
            !runtime.is_occluded(),
            "pre-condition: runtime not occluded, isolates power-pause axis"
        );

        // Emit WillSleep — flush the effect so the runtime's
        // power_paused flag is set BEFORE the first advance tick.
        // Per `runtime.rs::install_power_service`, the effect reads
        // `state_signal.get()` via the signal-runtime dep-set; the
        // write becomes observable after `SignalRuntime::flush`.
        power.trigger(PowerState::WillSleep);
        openapp_signals::SignalRuntime::flush();
        assert!(
            runtime.is_power_paused(),
            "post-WillSleep+flush: runtime.is_power_paused() must be true"
        );

        let start_width = sb.__p3_11_current_width();
        for _ in 0..32 {
            let active = runtime.advance_animations(Duration::from_millis(16));
            assert!(
                !active,
                "power-paused runtime: advance_animations must return false \
                 (short-circuit at runtime.rs:885)"
            );
        }
        let post_width = sb.__p3_11_current_width();
        assert!(
            (post_width - start_width).abs() < 1e-3,
            "power-paused: Sidebar width must NOT advance past start \
             ({start_width}); got {post_width}. Mechanism: \
             Runtime::advance_animations short-circuits on \
             self.power_paused.get() (runtime.rs:885), independent of \
             the occluded axis per INDEX D2 BINDING."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Sidebar Animated<f32> width resumes interpolating after MockPowerService triggered DidWake; per-consumer composition of [A12] resume axis at Sidebar level
#[test]
fn sidebar_animated_width_resumes_after_power_did_wake() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();
        let sb = boot_sidebar_expanding(&runtime);

        let power = MockPowerService::new();
        runtime.install_power_service(&power);

        // Tick a couple of pre-sleep frames so width is strict-intermediate.
        runtime.advance_animations(Duration::from_millis(16));
        runtime.advance_animations(Duration::from_millis(16));
        let pre = sb.__p3_11_current_width();
        assert!(
            pre > 0.0 && pre < 240.0,
            "pre-sleep: Sidebar width must be strict-intermediate; got {pre}"
        );

        // Sleep — drive many frames; width stays at `pre`.
        power.trigger(PowerState::WillSleep);
        openapp_signals::SignalRuntime::flush();
        for _ in 0..30 {
            runtime.advance_animations(Duration::from_millis(16));
        }
        let during = sb.__p3_11_current_width();
        assert!(
            (during - pre).abs() < 1e-3,
            "during sleep: width frozen at {pre}; got {during}"
        );

        // Wake — subsequent ticks advance the width.
        power.trigger(PowerState::DidWake);
        openapp_signals::SignalRuntime::flush();
        assert!(
            !runtime.is_power_paused(),
            "post-DidWake+flush: runtime.is_power_paused() must be false"
        );
        for _ in 0..40 {
            if !sb.__p3_11_is_animating() {
                break;
            }
            runtime.advance_animations(Duration::from_millis(16));
        }
        let post = sb.__p3_11_current_width();
        assert!(
            post > pre + 1.0,
            "post-DidWake: width must advance past pre-sleep value {pre}; \
             got {post}. Mechanism: Runtime's install_power_service effect \
             flips power_paused=false on DidWake (runtime.rs:1043-1045), \
             unblocking the short-circuit at runtime.rs:885."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Sidebar Animated<f32> symmetric-resume cross-condition: occluded=true + WillSleep → release occluded first (occluded=false but still power-paused) → width does NOT advance; then release DidWake → width advances; closes audit [A13] cross-condition gap at per-consumer level
#[test]
fn sidebar_animated_width_symmetric_resume_requires_both_clear() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();
        let sb = boot_sidebar_expanding(&runtime);

        let power = MockPowerService::new();
        runtime.install_power_service(&power);

        // Set BOTH pause sources active.
        runtime.set_occluded(true);
        power.trigger(PowerState::WillSleep);
        openapp_signals::SignalRuntime::flush();
        assert!(runtime.is_occluded());
        assert!(runtime.is_power_paused());

        let start_width = sb.__p3_11_current_width();
        // Drive a chunk of frames — both sources block.
        for _ in 0..16 {
            runtime.advance_animations(Duration::from_millis(16));
        }
        let after_both_paused = sb.__p3_11_current_width();
        assert!(
            (after_both_paused - start_width).abs() < 1e-3,
            "BOTH paused: width frozen at {start_width}; got {after_both_paused}"
        );

        // Release ONE — the occluded axis. Power still paused → no advance.
        runtime.set_occluded(false);
        assert!(!runtime.is_occluded());
        assert!(
            runtime.is_power_paused(),
            "after releasing occluded only, power_paused must remain true \
             (D2 BINDING — axes are independent)"
        );
        for _ in 0..16 {
            let active = runtime.advance_animations(Duration::from_millis(16));
            assert!(
                !active,
                "occluded cleared but power still paused: \
                 advance_animations must STILL return false (the power \
                 short-circuit at runtime.rs:885 fires)"
            );
        }
        let after_release_one = sb.__p3_11_current_width();
        assert!(
            (after_release_one - start_width).abs() < 1e-3,
            "after releasing ONLY occluded (power still paused): width \
             frozen at {start_width}; got {after_release_one}. Mechanism: \
             the two pause sources are independent — clearing only one \
             does NOT resume the animation tick."
        );

        // Release the OTHER — both cleared. Width must advance.
        power.trigger(PowerState::DidWake);
        openapp_signals::SignalRuntime::flush();
        assert!(!runtime.is_power_paused());
        for _ in 0..40 {
            if !sb.__p3_11_is_animating() {
                break;
            }
            runtime.advance_animations(Duration::from_millis(16));
        }
        let after_release_both = sb.__p3_11_current_width();
        assert!(
            after_release_both > start_width + 1.0,
            "BOTH cleared: width must advance past start {start_width}; \
             got {after_release_both}. Mechanism: with both occluded=false \
             AND power_paused=false the short-circuits in \
             advance_animations are bypassed and the Animated<f32> ticks \
             normally."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Sidebar Animated<f32> symmetric-resume cross-condition: opposite release order — release power first, then occluded; same invariant (BOTH must clear before advance resumes)
#[test]
fn sidebar_animated_width_symmetric_resume_release_power_first() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();
        let sb = boot_sidebar_expanding(&runtime);

        let power = MockPowerService::new();
        runtime.install_power_service(&power);

        runtime.set_occluded(true);
        power.trigger(PowerState::WillSleep);
        openapp_signals::SignalRuntime::flush();

        let start_width = sb.__p3_11_current_width();
        // Hold both — no advance.
        for _ in 0..16 {
            runtime.advance_animations(Duration::from_millis(16));
        }
        assert!((sb.__p3_11_current_width() - start_width).abs() < 1e-3);

        // Release POWER first; still occluded → no advance.
        power.trigger(PowerState::DidWake);
        openapp_signals::SignalRuntime::flush();
        assert!(!runtime.is_power_paused());
        assert!(
            runtime.is_occluded(),
            "after releasing power, occluded must remain true (asymmetric \
             release; opposite order from the sibling test)"
        );
        for _ in 0..16 {
            let active = runtime.advance_animations(Duration::from_millis(16));
            assert!(
                !active,
                "power cleared but occluded still set: advance_animations \
                 must STILL return false (occluded short-circuit at \
                 runtime.rs:880 fires)"
            );
        }
        let after_release_one = sb.__p3_11_current_width();
        assert!(
            (after_release_one - start_width).abs() < 1e-3,
            "after releasing ONLY power (occluded still set): width frozen \
             at {start_width}; got {after_release_one}. Asymmetric release \
             order produces the same invariant — BOTH must clear."
        );

        // Release occluded — both cleared, width advances.
        runtime.set_occluded(false);
        for _ in 0..40 {
            if !sb.__p3_11_is_animating() {
                break;
            }
            runtime.advance_animations(Duration::from_millis(16));
        }
        let after_release_both = sb.__p3_11_current_width();
        assert!(
            after_release_both > start_width + 1.0,
            "BOTH cleared (power→occluded order): width must advance past \
             start {start_width}; got {after_release_both}."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Sidebar Animated<f32> reduce-motion-on path snaps to target on same frame (per-consumer re-assertion of [A3] at Sidebar level under composed pause conditions; reduce-motion path overrides pause discipline)
#[test]
fn sidebar_animated_width_reduce_motion_on_snaps_immediately_even_with_pause_pending() {
    on_main(|| {
        // Order matters per Pitfall 5: set reduce_motion=true BEFORE
        // any pause source, then arm pause sources, then trigger the
        // visible-toggle. The synchronous reduce-motion short-circuit
        // in `Animated::animate_to` snaps to target BEFORE the tick
        // path runs, so the pause sources never get a chance to
        // intercept.
        set_reduce_motion_for_test(true);

        // Capture-and-restore so subsequent tests in this binary
        // observe the canonical reduce_motion=false baseline.
        let restore = scopeguard_for_reduce_motion();

        let runtime = fresh_runtime();
        runtime.set_occluded(true);
        // We don't bother installing a power service here — the
        // contract is "reduce-motion bypasses ALL tick-driven paths,"
        // and the occluded axis alone proves that path can be set
        // without affecting the snap-to outcome. Adding power would
        // be redundant for the mechanism witness (the
        // `Animated::animate_to` early-return is observed BEFORE any
        // tick runs).

        let sb = runtime.scope_run(|| {
            let visible = Signal::<bool>::new(false);
            let width = Signal::<f32>::new(240.0);
            let sb = make_sidebar(visible.clone(), width);
            let _ = sb.__p3_11_current_width(); // lazy-init
            visible.set(true);
            sb.__p3_11_drive_animation_to_target();
            sb
        });

        // reduce_motion=true: animation is complete IMMEDIATELY (no
        // tick needed), regardless of the occluded flag.
        assert!(
            !sb.__p3_11_is_animating(),
            "reduce_motion=true: animation must be complete after \
             animate_to even with pause sources pending"
        );
        let w = sb.__p3_11_current_width();
        assert!(
            (w - 240.0).abs() < 1e-3,
            "reduce_motion=true: width snaps to target 240 on same \
             frame, BEFORE pause discipline applies. Got {w}. \
             Mechanism: animation.rs reduce-motion arm in \
             Animated::animate_to short-circuits synchronously, \
             setting the wrapped signal to target without any tick \
             registration."
        );
        drop(restore);
    });
}

/// Capture-and-restore guard for the process-global `reduce_motion`
/// test flag. Returns a `Cell`-backed guard that restores
/// `set_reduce_motion_for_test(false)` on Drop, so reordering of test
/// fns across cargo's per-binary runner doesn't leak the override.
fn scopeguard_for_reduce_motion() -> impl Drop {
    struct Guard {
        _phantom: Cell<()>,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            set_reduce_motion_for_test(false);
        }
    }
    Guard {
        _phantom: Cell::new(()),
    }
}
