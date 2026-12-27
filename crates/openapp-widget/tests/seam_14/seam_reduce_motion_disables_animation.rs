//! PLAN §8.4 #9 — `AccessibilityPreferences::reduce_motion = true`
//! causes `Animated<T>::animate_to(target)` to snap-to-target on the
//! same frame AND report `is_animating() == false` immediately
//! (BINDING).
//!
//! # Cross-card pin (P3.2 → P3.5)
//!
//! P3.2 ships the producer side (the `reduce_motion` field on
//! [`AccessibilityPreferences`] + the contract documented in its
//! rustdoc). P3.5 ships the consumer side (the
//! `openapp_widget::Animated<T>` type with the snap-to-target
//! behavior). At P3.2's commit time `Animated<T>` does not yet
//! exist; the test body could not be implemented without it. The test
//! file shipped in P3.2's commit with the body present as a
//! `#[ignore]`'d skeleton + this rustdoc explaining the cross-card
//! pin.
//!
//! # SA75 atomic closure (P3.5-fix1)
//!
//! P3.5-fix1 un-ignores this test atomically with the swap of P3.5's
//! placeholder `pub struct AccessibilityPreferences;` for P3.2's real
//! fielded type. The producer/consumer wiring now reads:
//!
//! ```text
//!   tests/seam_reduce_motion_disables_animation.rs (this file)
//!     │  install fixed `AccessibilityBackend` w/ reduce_motion=true
//!     ▼
//!   openapp_style::AccessibilityPreferences::signal()
//!     │  peek().reduce_motion  ── via openapp_style::__install_backend
//!     ▼
//!   openapp_widget::animation::current_reduce_motion()
//!     │  short-circuit branch in Animated::animate_to
//!     ▼
//!   Animated::snap_to(target)  // ← reduce_motion=true path
//! ```
//!
//! # Mutation resistance (AP#9)
//!
//! Reverting the `if current_reduce_motion() { self.snap_to(target);
//! return; }` short-circuit at the top of `Animated::animate_to`
//! makes this test RED: with `reduce_motion=true`, the call schedules
//! an interpolation (current=initial, target=V_TARGET, elapsed=0) so
//! `is_animating()` returns `true` and `value().peek()` is still
//! V_INITIAL on the same frame — both `assert!(!a.is_animating())`
//! and `assert!((a.value().peek() - V_TARGET).abs() < EPS)` fail.
//!
//! # Why ship the skeleton in P3.2 (not P3.5)
//!
//! The seam-test discipline (AP#9 BINDING) requires the boundary
//! test to ship with the seam itself. The `reduce_motion` boundary
//! is the producer/consumer seam between `AccessibilityPreferences`
//! and `Animated<T>`. The producer ships in P3.2; the test
//! scaffolding ships alongside the producer so the consumer's maker
//! (P3.5) has a ready-made un-ignore target. This is the canonical
//! Wave-A cross-card scaffolding pattern.

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences,
};
use openapp_widget::animation::{animated, Easing};
use openapp_widget::Runtime;
// P4-theme-fix5: shares the `theme_system_signal` serial group because
// this file's `on_main` singleton-worker shim is the same pattern that
// underlies the load-bearing seam_theme_system_signal_macos_appearance_kvo
// deadlock.
use serial_test::serial;

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (mirrors P3.5's animation integration tests).
//
// `openapp_signals::SignalRuntime` is `thread_local!` so every Signal
// touch (peek / set / signal() cache lookup) must run on the
// same main thread. Each `#[test]` in this file pins its work to a
// shared singleton worker so the SignalRuntime thread-affinity
// assertion passes regardless of cargo-test's per-test thread
// dispatch policy.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// Fixed `AccessibilityBackend` test double.
//
// One-shot snapshot backend whose `current()` returns a fixed
// `AccessibilityPreferences` value. Mirrors the production
// `SnapshotAccessibilityBackend` pattern in `openapp_widget::app` so
// the test exercises the same wiring path as
// the `WidgetApp` constructors' OS-following default (just with a synthetic
// value instead of an OS-read snapshot).
// ---------------------------------------------------------------------------

struct FixedBackend(AccessibilityPreferences);

impl AccessibilityBackend for FixedBackend {
    fn current(&self) -> AccessibilityPreferences {
        self.0
    }

    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {
        // The fixed backend never fires; tests installing one toggle
        // by re-installing a new fixed backend rather than firing a
        // live change callback. PLAN §8.4 #9 binds the snap-to-target
        // behavior on the value-at-call-time, not on a live signal
        // transition.
    }
}

fn install_reduce_motion(value: bool) {
    let mut prefs = AccessibilityPreferences::default();
    prefs.reduce_motion = value;
    // Reset clears the cached `Signal<AccessibilityPreferences>` cell
    // — required because the prior test's `Runtime` dropped its
    // `SignalScope`, which GC'd the signal from the slotmap; the
    // stale `SignalKey` in the cache would panic on `peek`.
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    __test_support_install_backend(Box::new(FixedBackend(prefs)));
}

// ---------------------------------------------------------------------------
// PLAN §8.4 #9 binding test — un-ignored by P3.5-fix1 / SA75.
// ---------------------------------------------------------------------------

const V_INITIAL: f32 = 0.0;
const V_TARGET: f32 = 1.0;
const DURATION: Duration = Duration::from_millis(300);
const EPS: f32 = 1e-6;

/// PLAN §8.4 #9 — `reduce_motion=true` makes `Animated::animate_to`
/// snap to the target on the same frame and report
/// `is_animating() == false`. PLAN §8.4 #9.
///
/// Mutation witness: removing the `if current_reduce_motion()`
/// short-circuit in `Animated::animate_to` turns this assertion RED.
#[test]
#[serial(theme_system_signal)]
fn seam_reduce_motion_disables_animated_transitions() {
    on_main(|| {
        // Install a backend that reports reduce_motion=true. The
        // openapp-widget consumer reads from
        // `AccessibilityPreferences::signal().peek().reduce_motion`
        // inside `Animated::animate_to` — see the
        // `current_reduce_motion()` seam in
        // `crates/openapp-widget/src/animation.rs`.
        install_reduce_motion(true);

        // Construct a Runtime so an animation scope is active for
        // `animated()` to register the new `Animated<f32>` against.
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

        runtime.scope_run(|| {
            let a = animated::<f32>(V_INITIAL, DURATION, Easing::Linear);

            // Pre-condition: no animation in flight yet (post-builder
            // baseline; PLAN §8.4 #9 doesn't pin this but the test
            // setup expects it).
            assert!(
                !a.is_animating(),
                "post-builder baseline: Animated<f32> is_animating must be false \
                 before any animate_to call; got true"
            );
            assert!(
                (a.value_signal().peek() - V_INITIAL).abs() < EPS,
                "post-builder baseline: value should be V_INITIAL ({}), got {}",
                V_INITIAL,
                a.value_signal().peek()
            );

            // Drive the animation under reduce_motion=true. PLAN §8.4
            // #9 binds: the call snaps to target on the same frame
            // (no `advance_animations` tick required) AND reports
            // `is_animating() == false`.
            a.animate_to(V_TARGET);

            assert!(
                !a.is_animating(),
                "PLAN §8.4 #9: reduce_motion=true forces is_animating()=false \
                 on the same frame as animate_to; got is_animating()=true \
                 (mutation witness — removing the short-circuit in \
                 Animated::animate_to turns this assertion RED)"
            );
            let observed = a.value_signal().peek();
            assert!(
                (observed - V_TARGET).abs() < EPS,
                "PLAN §8.4 #9: reduce_motion=true snaps Animated::value_signal() to \
                 V_TARGET ({}) on the same frame as animate_to; got {} (mutation \
                 witness — removing the short-circuit makes the value sit at \
                 V_INITIAL=0.0 instead of snapping to V_TARGET=1.0)",
                V_TARGET,
                observed
            );

            // Flushing the signal runtime here is a no-op for the
            // assertion (peek reads cell-state, not flush-applied
            // state) but confirms no deferred subscriber fire is
            // pending that would alter the result.
            SignalRuntime::flush();
            assert!(
                !a.is_animating(),
                "post-flush: PLAN §8.4 #9 stability — is_animating() stays false"
            );
        });
    });
}

/// Contrapositive — with `reduce_motion=false` an `animate_to` call
/// schedules a real interpolation: `is_animating()` reports true and
/// the mid-tick value is strictly between V_INITIAL and V_TARGET.
///
/// This is the AP#9 mutation-resistance complement: if the
/// `current_reduce_motion()` seam *always* returned true (i.e., the
/// snap path always fires), this test turns RED.
#[test]
#[serial(theme_system_signal)]
fn seam_reduce_motion_false_animates_normally() {
    on_main(|| {
        install_reduce_motion(false);

        // The owned `Animated<f32>` outlives the scope_run so its
        // value() handle stays valid for the post-tick read; the
        // runtime is mut so we can call advance_animations after
        // animate_to.
        let observed_during = Rc::new(Cell::new(0.0_f32));
        let observed_active = Rc::new(Cell::new(false));
        let observed_active_clone = Rc::clone(&observed_active);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));

        let animated_handle = runtime.scope_run(|| {
            let a = animated::<f32>(V_INITIAL, DURATION, Easing::Linear);
            a.animate_to(V_TARGET);
            observed_active_clone.set(a.is_animating());
            a
        });

        // Advance roughly half the animation. Linear easing means the
        // value at t=0.5 is the midpoint between V_INITIAL and
        // V_TARGET.
        runtime.advance_animations(DURATION / 2);
        observed_during.set(animated_handle.value_signal().peek());

        assert!(
            observed_active.get(),
            "reduce_motion=false: animate_to schedules real interpolation; \
             is_animating() must be true right after animate_to (got false). \
             Mutation witness — wiring current_reduce_motion() to always \
             return true turns this RED."
        );
        let mid = observed_during.get();
        assert!(
            mid > V_INITIAL + EPS && mid < V_TARGET - EPS,
            "reduce_motion=false: after a ~half-duration tick, value should be \
             strictly between V_INITIAL ({}) and V_TARGET ({}); got {} \
             (linear easing midpoint expected ≈ 0.5)",
            V_INITIAL,
            V_TARGET,
            mid
        );
    });
}
