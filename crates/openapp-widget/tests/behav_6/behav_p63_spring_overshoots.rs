//! Phase 6.3 (phase6.3-PickersVisualControls) p63-14 (spring-easing) —
//! BEHAVIORAL overshoot/settle gate for the physics-spring animation primitive.
//!
//! This is the band-aid-immune downstream observable the card OWNS (the
//! companion to the source-presence guard
//! `seam_spring_easing_overshoots_then_settles.rs` and the compile-as-assertion
//! `crates/openapp/tests/misc_5/seam_umbrella_reachability_spring.rs`). It drives the
//! REAL production `Runtime::advance_animations` tick — the same self-managed
//! mount path the prod animation loop uses (NO `finalize()`, NO reactive node)
//! — and reads the REAL signal value sequence through `value().peek()` (never a
//! return value, never `apply()`'s output, never a trace).
//!
//! ## Config choice (physics honesty)
//!
//! The overshoot/settle asserts use an UNDERDAMPED config (the react-spring
//! "wobbly" preset `{ stiffness: 180, damping: 12 }`). The PLAN-pinned
//! `SpringConfig::default()` `{ 170, 26, 0 }` is — by the textbook damping ratio
//! `ζ = c / (2√k) = 26 / (2√170) ≈ 0.997` — essentially CRITICALLY damped, so it
//! settles WITHOUT a perceptible overshoot. (react-spring's bounce comes from
//! its lower-friction presets, not the smooth `default`.) Pinning the headline
//! overshoot behavior to a genuinely-underdamped config is the honest gate; a
//! separate arm proves the `default` still SETTLES on target. Both arms drive
//! the identical production integrator — only the config differs.
//!
//! The three load-bearing asserts — none satisfiable by a monotone
//! duration-easing alias:
//!   (a) OVERSHOOT: at least one recorded sample EXCEEDS the target
//!       (`> 100.0 + margin`). Impossible for `Linear`/`EaseIn`/`EaseOut`/
//!       `EaseInOut` — `start.lerp(&target, apply(t))` over a monotone `apply`
//!       in `[0,1]` never crosses `target`. A `Spring` aliased to `EaseInOut`,
//!       or one that snaps straight to the target, FAILS this.
//!   (b) SETTLE: the sequence later converges back BELOW the overshoot and
//!       settles within epsilon of `100.0`. A stub that overshoots but never
//!       returns FAILS this.
//!   (c) DONE: `is_animating()` reports `false` after settle. A stub with no
//!       settle-epsilon completion (keyed on `elapsed >= duration`) FAILS this.
//!
//! AP#18 revert-replay (proven by the exec maker via scratch revert + rerun,
//! then restored):
//!   - delete `velocity: f32` from `AnimatedInner` / alias `Spring` to a
//!     monotone curve → the overshoot assert (a) re-REDs (no momentum to carry
//!     past the target);
//!   - clamp the spring `tick` progress to `p.min(1.0)` → the overshoot assert
//!     (a) re-REDs (the unclamped extrapolation past `target` is suppressed);
//!   - drop the settle-epsilon completion (key on `elapsed >= duration`) → the
//!     `is_animating() == false` assert (c) re-REDs (the spring never settles).
//!
//! Harness mirrors `crates/openapp-widget/tests/seam_13/seam_animated_value_lifecycle.rs`
//! (`on_main` singleton-worker thread pin + `make_runtime` + `scope_run` +
//! `advance_animations` + `value().peek()`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{spring, Runtime, SpringConfig};

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (mirrors seam_animated_value_lifecycle.rs so the
// main-thread-pinned `openapp_signals::SignalRuntime` assertion passes).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

/// The react-spring "wobbly" preset — genuinely underdamped, so the integrator
/// overshoots then settles (see the module note on why the PLAN default is too
/// damped to overshoot).
fn underdamped_config() -> SpringConfig {
    SpringConfig::new(180.0, 12.0)
}

/// Drive a spring `0.0 → 100.0` with `config` through the real
/// `advance_animations` tick, recording the signal value at each ~16 ms frame.
/// Returns the full sample sequence (including the initial value) and the final
/// `is_animating()` reading. Bounded so a never-settling bug FAILS the settle
/// assert instead of hanging.
fn run_spring_sequence(config: SpringConfig) -> (Vec<f32>, bool) {
    on_main(move || {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = spring(0.0f32, config);
            a.animate_to(100.0);
            a
        });

        let mut samples = vec![a.value_signal().peek()];
        let frame = Duration::from_millis(16);
        for _ in 0..600 {
            runtime.advance_animations(frame);
            samples.push(a.value_signal().peek());
            if !a.is_animating() {
                break;
            }
        }
        let still_animating = a.is_animating();
        (samples, still_animating)
    })
}

/// (a) OVERSHOOT — at least one recorded sample exceeds the target. No monotone
/// duration-easing can produce this.
#[test]
fn spring_overshoots_past_target() {
    let (samples, _still) = run_spring_sequence(underdamped_config());
    let max = samples.iter().copied().fold(f32::MIN, f32::max);
    assert!(
        max > 100.0 + 0.5,
        "phase6.3 p63-14 (spring-easing): an underdamped spring 0→100 must \
         OVERSHOOT (some recorded sample > 100.5). Max observed = {max}. A \
         monotone duration-easing alias, or a snap-to-target stub, cannot \
         overshoot — this is the velocity-carry/unclamped-lerp anchor. \
         Samples: {samples:?}"
    );
}

/// (b) SETTLE — the sequence converges back below the overshoot and settles
/// within epsilon of the target.
#[test]
fn spring_settles_back_to_target() {
    let (samples, _still) = run_spring_sequence(underdamped_config());
    let max = samples.iter().copied().fold(f32::MIN, f32::max);
    let last = *samples.last().expect("non-empty sample sequence");
    assert!(
        max > 100.0 + 0.5,
        "phase6.3 p63-14 (spring-easing): expected an overshoot before settling; \
         max = {max}. Samples: {samples:?}"
    );
    assert!(
        last < max,
        "phase6.3 p63-14 (spring-easing): the spring must converge BACK below its \
         overshoot peak (max = {max}, final = {last}) — a stub that overshoots \
         but never returns FAILS this. Samples: {samples:?}"
    );
    assert!(
        (last - 100.0).abs() < 0.5,
        "phase6.3 p63-14 (spring-easing): the spring must SETTLE within epsilon of \
         the target 100.0; final value = {last}. Samples: {samples:?}"
    );
}

/// (c) DONE — `is_animating()` reports `false` after the spring settles (the
/// settle-epsilon completion path, NOT `elapsed >= duration`).
#[test]
fn spring_reports_done_after_settle() {
    let (samples, still_animating) = run_spring_sequence(underdamped_config());
    assert!(
        !still_animating,
        "phase6.3 p63-14 (spring-easing): after the spring settles, \
         `is_animating()` must report false — the settle-epsilon completion path. \
         A stub that never settles (keyed on `elapsed >= duration`) FAILS this. \
         Final samples tail: {:?}",
        &samples[samples.len().saturating_sub(5)..]
    );
}

/// The PLAN-pinned `SpringConfig::default()` `{170,26,0}` is (near-)critically
/// damped: it must still SETTLE on the target and report done — proving the
/// default config drives the same real integrator (it just does not overshoot).
#[test]
fn default_config_spring_settles_on_target() {
    let (samples, still_animating) = run_spring_sequence(SpringConfig::default());
    let last = *samples.last().expect("non-empty sample sequence");
    assert!(
        (last - 100.0).abs() < 0.5,
        "phase6.3 p63-14 (spring-easing): the DEFAULT spring 0→100 must settle \
         within epsilon of the target 100.0; final value = {last}. Samples: {samples:?}"
    );
    assert!(
        !still_animating,
        "phase6.3 p63-14 (spring-easing): the DEFAULT spring must report \
         `is_animating() == false` after settling. Final samples tail: {:?}",
        &samples[samples.len().saturating_sub(5)..]
    );
}

/// The four monotone duration easings remain byte-identical: a `Linear` 0→100
/// animation NEVER exceeds the target (overshoot is exclusive to the spring
/// branch — proves the `Spring` `match` arm did not leak into the easing path).
#[test]
fn linear_easing_never_overshoots() {
    use openapp_widget::animation::animated;
    use openapp_widget::Easing;
    let max = on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(100.0);
            a
        });
        let mut max = a.value_signal().peek();
        for _ in 0..40 {
            runtime.advance_animations(Duration::from_millis(16));
            max = max.max(a.value_signal().peek());
        }
        max
    });
    assert!(
        max <= 100.0 + 1e-3,
        "Linear easing 0→100 must NEVER exceed the target (monotone); max = {max}. \
         The `Spring` branch must not have altered the duration-easing path."
    );
}
