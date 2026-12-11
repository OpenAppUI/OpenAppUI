//! Phase 6.3 (phase6.3-PickersVisualControls) — AIRTIGHT hardening of the
//! physics-spring integrator (`crates/openapp-widget/src/animation.rs`).
//!
//! `animation.rs` drives EVERY widget animation, so a divergent / non-settling
//! spring is an app-FREEZE: `is_animating()` stuck `true` ⇒ the runtime keeps
//! scheduling vsync wakes forever (100% of one core), and a non-finite value is
//! written through the bound signal every frame ⇒ a self-managed picker/dial/
//! slider renders NaN geometry and never recovers (the grid `Fr(NaN)` hang
//! analogue). These witnesses pin the confirmed-bug ledger fixes:
//!
//! - SPRING-1 — `SpringConfig::default()` `{170,26}` DIVERGES at the production
//!   delta-clamp ceiling `FRAME_BUDGET*4 ≈ 66.668ms` (unguarded explicit Euler
//!   instability → ±inf/NaN, never settles).
//! - SPRING-2 — a non-finite `progress`/`velocity` is NEVER classified settled
//!   (every NaN comparison is false), so `is_animating()` is `true` forever.
//! - SPRING-3 / PP-2 — `damping <= 0` (incl. `0.0`), negative stiffness, or any
//!   non-finite config field never settles (oscillates / injects energy / NaN).
//! - PP-1 — high `stiffness` (a snappy-UI preset ≥ ~900) diverges to NaN in a
//!   single `66.668ms` clamped frame.
//! - SPRING-4 — a `dt == 0` stream from rest deadlocks: `(p,v)` stay `(0,0)`,
//!   `is_animating()` stuck `true`, value frozen.
//! - SPRING-5 — `animate_to(f32::NAN/INFINITY)` writes a non-finite value
//!   through the signal every frame and "settles" on garbage.
//!
//! Every assertion is BEHAVIORAL — it reads the REAL signal value through
//! `value().peek()` and the REAL `is_animating()`, driven by the production
//! `Runtime::advance_animations` tick (the exact self-managed mount path the
//! prod animation loop uses; NO `finalize()`, NO reactive node). The loops are
//! BOUNDED so a never-settling bug FAILS the bounded-settle assert instead of
//! hanging the test binary.
//!
//! ## AP#18 revert-replay (each re-REDs without the fix)
//!
//! - Drop the substep loop / restore the bare `velocity += force*dt;
//!   progress += velocity*dt` recurrence → `default_config_settles_at_prod_dt_ceiling`
//!   and `high_stiffness_does_not_diverge_at_prod_dt_ceiling` re-RED (divergence
//!   → non-finite value, `is_animating()` stuck true).
//! - Drop the `!finite ⇒ settled` guard in `spring_settled` → the NaN-config /
//!   NaN-target asserts re-RED (`is_animating()` never false).
//! - Drop `SpringConfig::sanitized()` → `zero_damping_settles`,
//!   `negative_damping_settles`, `negative_stiffness_settles` re-RED.
//! - Drop the `SPRING_MAX_TICKS` cap → `zero_dt_stream_does_not_deadlock` re-RED.
//! - Drop the `finite_or` emit guard / target sanitize → `nan_target_*` and
//!   `inf_target_*` re-RED (NaN/Inf written through the signal).
//!
//! Harness mirrors `behav_p63_spring_overshoots.rs` (`on_main` singleton-worker
//! thread pin + `make_runtime` + `scope_run` + `advance_animations` +
//! `value().peek()`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{spring, Runtime, SpringConfig};

use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Singleton-worker thread pin (the runtime/SignalRuntime is main-thread-affine).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

fn make_runtime() -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()))
}

/// The production delta-clamp ceiling: `app.rs` clamps the wall-clock animation
/// delta to `FRAME_BUDGET * 4 = 16_667µs * 4 = 66_668µs`. The integrator MUST
/// be stable at this delta — it is the largest `dt` a production frame ever
/// feeds `advance_animations` (one dropped-frame batch / GC pause / resize
/// stall / background-tab return).
const PROD_DT_CEILING: Duration = Duration::from_micros(66_668);

/// A settle-frame budget that is generous for any PHYSICALLY-VALID (sanitized)
/// config at 16ms (the default settles in ~70 frames) but WELL BELOW the
/// integrator's last-resort `SPRING_MAX_INTEGRATION_SECS` (10s ≈ 625 frames at
/// 16ms) and `SPRING_MAX_TICKS` caps. A config that only "settles" by hitting
/// the cap (because `sanitized()` was bypassed and the spring oscillates
/// undamped forever) is NOT settled by this frame — so a tight-budget assert
/// isolates the `sanitized()` fix from the cap backstop.
const SANITIZE_SETTLE_BUDGET: usize = 400;

/// Outcome of driving a spring to (forced) settle: the final signal value, the
/// max value ever observed, whether `is_animating()` flipped false within the
/// step budget, the FRAME at which it settled (for the prompt-budget asserts),
/// and whether EVERY sampled value stayed finite.
struct SpringOutcome {
    final_value: f32,
    max_value: f32,
    settled: bool,
    /// Number of `advance_animations` frames it took to settle (`usize::MAX` if
    /// it never settled within `max_frames`). A spring that only settles via
    /// the integrator's last-resort `SPRING_MAX_TICKS`/`_SECS` cap settles WAY
    /// later than a sanitized/stable one — the tight-budget asserts use this to
    /// isolate the `sanitized()` fix from the cap backstop.
    settle_frame: usize,
    all_finite: bool,
    samples: usize,
}

/// Drive a spring `0.0 → target` with `config` through the REAL
/// `advance_animations` tick at a fixed `frame` delta, for up to `max_frames`
/// frames (BOUNDED so a divergent/never-settling bug fails the settle assert
/// instead of hanging). Records finiteness of every sample.
fn drive_spring(
    config: SpringConfig,
    target: f32,
    frame: Duration,
    max_frames: usize,
) -> SpringOutcome {
    on_main(move || {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = spring(0.0f32, config);
            a.animate_to(target);
            a
        });

        let mut max_value = a.value_signal().peek();
        let mut all_finite = a.value_signal().peek().is_finite();
        let mut samples = 1usize;
        let mut settled = false;
        let mut settle_frame = usize::MAX;
        for frame_i in 0..max_frames {
            runtime.advance_animations(frame);
            let v = a.value_signal().peek();
            samples += 1;
            all_finite &= v.is_finite();
            if v.is_finite() {
                max_value = max_value.max(v);
            }
            if !a.is_animating() {
                settled = true;
                settle_frame = frame_i + 1;
                break;
            }
        }
        let final_value = a.value_signal().peek();
        SpringOutcome {
            final_value,
            max_value,
            settled,
            settle_frame,
            all_finite,
            samples,
        }
    })
}

// ===========================================================================
// SPRING-1 — default config at the production dt-clamp ceiling (66.668ms)
// ===========================================================================

/// The PLAN-pinned `SpringConfig::default()` `{170,26}` fed the PRODUCTION
/// clamped delta (`66.668ms`) every frame must SETTLE on the target with a
/// FINITE value — NOT diverge to ±inf/NaN. Before the substep fix this exact
/// recurrence grew geometrically to ±6.7e37 within ~30 frames and never settled
/// (`is_animating()` stuck true ⇒ permanent wake). The 16ms-only green suite
/// never exercised this delta.
#[test]
fn default_config_settles_at_prod_dt_ceiling() {
    let out = drive_spring(SpringConfig::default(), 100.0, PROD_DT_CEILING, 4000);
    assert!(
        out.all_finite,
        "SPRING-1: a default spring fed the prod dt-clamp ceiling (66.668ms) \
         must NEVER write a non-finite value through the signal — the unguarded \
         explicit-Euler step diverges to ±inf/NaN at this delta. (final={}, \
         max={}, samples={})",
        out.final_value, out.max_value, out.samples
    );
    // TRAJECTORY bound (band-aid-immune across the settle-cap backstop): a
    // correctly-integrated 0→100 spring is bounded — even an underdamped
    // overshoot peaks near ~150, never multiples of the target. A DIVERGING
    // integrator emits finite-but-enormous intermediate values (the trace grew
    // to ±6.7e37) BEFORE the time/tick cap force-snaps it to target, so this
    // catches the divergence even though the cap would later hide it in the
    // final value. Reverting ONLY the substep stability fix re-REDs here.
    assert!(
        out.max_value < 1_000.0,
        "SPRING-1: a default spring 0→100 at 66.668ms must stay BOUNDED \
         (max observed = {}); a divergent integrator emits huge intermediate \
         values before the settle-cap masks them.",
        out.max_value
    );
    assert!(
        out.settled,
        "SPRING-1: a default spring at 66.668ms must reach `is_animating() == \
         false` within the step budget (divergence ⇒ stuck-active-forever). \
         final={}",
        out.final_value
    );
    assert!(
        (out.final_value - 100.0).abs() < 1.0,
        "SPRING-1: the default spring at 66.668ms must SETTLE on the target \
         (100.0); final value = {}",
        out.final_value
    );
}

/// At a SUSTAINED slow frame rate (~15fps, every frame at the clamp ceiling) the
/// default spring must still converge — the "app consistently missing its 16ms
/// budget" mode the ledger names (the slow load is otherwise compounded into a
/// permanent CPU burn).
#[test]
fn default_config_settles_under_sustained_slow_frames() {
    // 50ms ≈ 20fps, comfortably above the 16ms test delta and below the ceiling.
    let out = drive_spring(
        SpringConfig::default(),
        100.0,
        Duration::from_millis(50),
        4000,
    );
    assert!(
        out.all_finite,
        "SPRING-1: sustained slow frames must stay finite"
    );
    assert!(
        out.settled && (out.final_value - 100.0).abs() < 1.0,
        "SPRING-1: sustained slow frames must settle on target; settled={}, final={}",
        out.settled,
        out.final_value
    );
}

// ===========================================================================
// PP-1 — high stiffness at the production dt-clamp ceiling
// ===========================================================================

/// A snappy-UI spring (`stiffness` 900/1500/2000 — all reachable via the public
/// `pub stiffness: f32` field) diverged to NaN in a SINGLE 66.668ms clamped
/// frame before the fix. The substep guard keeps the per-step `dt` under the
/// stability bound, so EVERY high-stiffness preset must stay finite AND settle.
#[test]
fn high_stiffness_does_not_diverge_at_prod_dt_ceiling() {
    for stiffness in [900.0, 1500.0, 2000.0] {
        let cfg = SpringConfig::new(stiffness, 26.0);
        let out = drive_spring(cfg, 100.0, PROD_DT_CEILING, 4000);
        assert!(
            out.all_finite,
            "PP-1: stiffness={stiffness} at 66.668ms must NOT produce a \
             non-finite value (it diverged to NaN in ONE frame before the \
             substep fix). final={}, max={}",
            out.final_value, out.max_value
        );
        assert!(
            out.max_value < 1_000.0,
            "PP-1: stiffness={stiffness} 0→100 at 66.668ms must stay BOUNDED \
             (max = {}); the unguarded step diverges before the cap masks it.",
            out.max_value
        );
        assert!(
            out.settled && (out.final_value - 100.0).abs() < 1.0,
            "PP-1: stiffness={stiffness} must settle on the target at the prod \
             ceiling; settled={}, final={}",
            out.settled,
            out.final_value
        );
    }
}

// ===========================================================================
// SPRING-3 / PP-2 — hostile SpringConfig is sanitized → always settles finite
// ===========================================================================

/// `damping == 0.0` is a frictionless oscillator — the `SpringConfig::damping`
/// doc itself admits it "oscillates forever and never settles". The sanitizer
/// must coerce it so the spring still settles.
#[test]
fn zero_damping_settles() {
    let cfg = SpringConfig::new(170.0, 0.0);
    let out = drive_spring(cfg, 100.0, Duration::from_millis(16), 4000);
    assert!(out.all_finite, "PP-2: zero-damping spring must stay finite");
    assert!(
        out.settle_frame <= SANITIZE_SETTLE_BUDGET && (out.final_value - 100.0).abs() < 1.0,
        "PP-2: a zero-damping spring (admitted 'oscillates forever and never \
         settles') must be SANITIZED so it settles PROMPTLY on the target — not \
         merely force-settled by the last-resort cap hundreds of frames later. \
         settle_frame={} (budget {SANITIZE_SETTLE_BUDGET}), final={}",
        out.settle_frame,
        out.final_value
    );
}

/// Negative damping INJECTS energy (diverges); negative stiffness is a
/// repulsive 'spring' (diverges away). Both must be sanitized to settling
/// defaults.
#[test]
fn negative_damping_settles() {
    let cfg = SpringConfig::new(170.0, -26.0);
    let out = drive_spring(cfg, 100.0, Duration::from_millis(16), 4000);
    assert!(
        out.all_finite,
        "SPRING-3: negative-damping must stay finite"
    );
    assert!(
        out.max_value < 1_000.0,
        "SPRING-3: negative damping injects energy ⇒ unbounded divergence; max \
         observed = {} (a sanitized spring stays bounded).",
        out.max_value
    );
    assert!(
        out.settle_frame <= SANITIZE_SETTLE_BUDGET && (out.final_value - 100.0).abs() < 1.0,
        "SPRING-3: negative damping (energy injection ⇒ divergence) must be \
         sanitized so it settles PROMPTLY; settle_frame={} (budget \
         {SANITIZE_SETTLE_BUDGET}), final={}",
        out.settle_frame,
        out.final_value
    );
}

#[test]
fn negative_stiffness_settles() {
    let cfg = SpringConfig::new(-170.0, 26.0);
    let out = drive_spring(cfg, 100.0, Duration::from_millis(16), 4000);
    assert!(
        out.all_finite,
        "SPRING-3: negative-stiffness must stay finite"
    );
    assert!(
        out.max_value < 1_000.0,
        "SPRING-3: negative stiffness is repulsive ⇒ unbounded divergence; max \
         observed = {} (a sanitized spring stays bounded).",
        out.max_value
    );
    assert!(
        out.settle_frame <= SANITIZE_SETTLE_BUDGET && (out.final_value - 100.0).abs() < 1.0,
        "SPRING-3: negative stiffness (repulsive ⇒ divergence) must be \
         sanitized so it settles PROMPTLY; settle_frame={} (budget \
         {SANITIZE_SETTLE_BUDGET}), final={}",
        out.settle_frame,
        out.final_value
    );
}

// ===========================================================================
// SPRING-2 — a fully non-finite config never produces NaN-forever
// ===========================================================================

/// A NaN/Inf SpringConfig must be sanitized at construction so the integrator
/// never goes non-finite and the spring still settles (before the fix, a NaN
/// config produced NaN `progress`/`velocity`, which `spring_settled` could
/// never classify settled ⇒ `is_animating()` true forever).
#[test]
fn nan_inf_config_settles_finite() {
    let hostile = [
        SpringConfig::new(f32::NAN, f32::NAN).with_initial_velocity(f32::NAN),
        SpringConfig::new(f32::INFINITY, f32::NEG_INFINITY).with_initial_velocity(f32::INFINITY),
        SpringConfig::new(0.0, 0.0),
    ];
    for cfg in hostile {
        // Drive at 16ms so the tight settle-frame budget (well below the
        // last-resort cap) isolates the sanitize+settled-guard fixes.
        let out = drive_spring(cfg, 100.0, Duration::from_millis(16), 4000);
        assert!(
            out.all_finite,
            "SPRING-2: hostile config {cfg:?} must NEVER write a non-finite \
             value (NaN config ⇒ NaN forever before the sanitize+settled guard). \
             final={}",
            out.final_value
        );
        assert!(
            out.max_value < 1_000.0,
            "SPRING-2: hostile config {cfg:?} must stay BOUNDED (max = {}).",
            out.max_value
        );
        assert!(
            out.settle_frame <= SANITIZE_SETTLE_BUDGET,
            "SPRING-2: hostile config {cfg:?} must reach is_animating()==false \
             PROMPTLY via sanitize+the non-finite-is-settled guard — not merely \
             via the last-resort cap. settle_frame={} (budget \
             {SANITIZE_SETTLE_BUDGET})",
            out.settle_frame
        );
        assert!(
            (out.final_value - 100.0).abs() < 1.0,
            "SPRING-2: hostile config {cfg:?} sanitized must settle on target; \
             final={}",
            out.final_value
        );
    }
}

// ===========================================================================
// SPRING-4 — dt==0 stream from rest must not deadlock
// ===========================================================================

/// A `dt == 0` frame stream (a fast headless loop where the wall-clock residual
/// is ~0) left a freshly-launched spring at `(p=0, v=0)` — never advancing,
/// never settling, `is_animating()` true forever, value frozen. The bounded
/// tick-cap must force a settle so `is_animating()` reaches false in a bounded
/// number of ticks even when no time ever accrues.
#[test]
fn zero_dt_stream_does_not_deadlock() {
    let (settled, final_value, finite) = on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        let a = runtime.scope_run(|| {
            let a = spring(0.0f32, SpringConfig::default());
            a.animate_to(100.0);
            a
        });
        // The tick cap is large but reached in pure arithmetic; bound the loop
        // above the cap so a deadlock bug FAILS rather than hangs.
        let mut settled = false;
        for _ in 0..200_001 {
            runtime.advance_animations(Duration::ZERO);
            if !a.is_animating() {
                settled = true;
                break;
            }
        }
        let v = a.value_signal().peek();
        (settled, v, v.is_finite())
    });
    assert!(
        finite,
        "SPRING-4: dt==0 stream must keep a finite value; got {final_value}"
    );
    assert!(
        settled,
        "SPRING-4: a dt==0 frame stream must NOT deadlock — is_animating() must \
         reach false via the bounded tick-cap (it stayed true forever, value \
         frozen at start, before the cap). final={final_value}"
    );
}

/// An ALREADY-settled spring fed dt==0 stays settled and idle (the
/// already-settled-stays-settled half of the SPRING-4 contract).
#[test]
fn zero_dt_on_settled_spring_stays_idle() {
    let still_animating = on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = make_runtime();
        // A fresh spring (never `animate_to`'d) is settled at `initial`.
        let a = runtime.scope_run(|| spring(42.0f32, SpringConfig::default()));
        let mut any_active = a.is_animating();
        for _ in 0..100 {
            // advance_animations returns true if any animation is active.
            let active = runtime.advance_animations(Duration::ZERO);
            any_active |= active || a.is_animating();
        }
        any_active
    });
    assert!(
        !still_animating,
        "SPRING-4: an already-settled spring fed dt==0 must STAY settled/idle \
         (no spurious wake)"
    );
}

// ===========================================================================
// SPRING-5 — non-finite animate_to target is sanitized, not written through
// ===========================================================================

/// `animate_to(f32::NAN)` must never write NaN through the signal: the emit
/// guard sanitizes the `f32` value, and the spring settles on a finite value.
#[test]
fn nan_target_never_writes_nan() {
    let out = drive_spring(
        SpringConfig::default(),
        f32::NAN,
        Duration::from_millis(16),
        4000,
    );
    assert!(
        out.all_finite,
        "SPRING-5: animate_to(NaN) must NEVER write a non-finite value through \
         the bound signal (start.lerp(target, p) = NaN before the emit guard). \
         A self-managed picker reading value().peek() would render NaN geometry. \
         final={}",
        out.final_value
    );
    assert!(
        out.settled,
        "SPRING-5: a NaN-target spring must still settle (the integrator stays \
         finite; only the emitted value needs sanitizing). final={}",
        out.final_value
    );
}

/// `animate_to(f32::INFINITY)` must likewise never write a non-finite value.
#[test]
fn inf_target_never_writes_inf() {
    for target in [f32::INFINITY, f32::NEG_INFINITY] {
        let out = drive_spring(
            SpringConfig::default(),
            target,
            Duration::from_millis(16),
            4000,
        );
        assert!(
            out.all_finite,
            "SPRING-5: animate_to({target}) must NEVER write a non-finite value \
             through the signal. final={}",
            out.final_value
        );
        assert!(
            out.settled,
            "SPRING-5: an Inf-target spring must settle. final={}",
            out.final_value
        );
    }
}

// ===========================================================================
// REQUIRED PROPTEST — arbitrary (finite/NaN/Inf) config × target × dt sequence
// ALWAYS reaches a FINITE settled value in a bounded step budget.
// ===========================================================================

/// Generate an `f32` that is frequently a hostile sentinel (NaN/Inf/0/negative)
/// so the strategy actively exercises the sanitizer, not just nice values.
fn hostile_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        2 => -5000.0f32..5000.0f32,
        1 => Just(0.0f32),
        1 => Just(f32::NAN),
        1 => Just(f32::INFINITY),
        1 => Just(f32::NEG_INFINITY),
        1 => -3000.0f32..0.0f32,
    ]
}

/// A delta in microseconds spanning 0 (deadlock), the normal frame, the prod
/// clamp ceiling, and beyond it (a driver that fails to clamp).
fn hostile_dt_micros() -> impl Strategy<Value = u64> {
    prop_oneof![
        1 => Just(0u64),
        2 => 1u64..=16_667,
        2 => 16_668u64..=66_668,
        1 => 66_669u64..=500_000,
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 200,
        // Each case spins a runtime on the worker thread; keep the budget tight.
        max_shrink_iters: 256,
        ..ProptestConfig::default()
    })]

    /// CORE AIRTIGHT INVARIANT: for ANY (possibly hostile) `SpringConfig`, ANY
    /// (possibly non-finite) target, and ANY sequence of frame deltas (incl. 0
    /// and supra-ceiling), the spring driven through the REAL
    /// `advance_animations` tick ALWAYS:
    ///   (1) writes ONLY finite values through the signal, and
    ///   (2) reaches `is_animating() == false` within a BOUNDED step budget.
    /// This is the integrator's non-divergence + bounded-termination guarantee
    /// (the SPRING-1/2/3/4/5 + PP-1/2 cluster, fuzzed as one).
    #[test]
    fn spring_always_settles_finite_under_arbitrary_input(
        stiffness in hostile_f32(),
        damping in hostile_f32(),
        initial_velocity in hostile_f32(),
        target in hostile_f32(),
        dts in prop::collection::vec(hostile_dt_micros(), 1..40),
    ) {
        let cfg = SpringConfig::new(stiffness, damping).with_initial_velocity(initial_velocity);
        let dts_run = dts.clone();
        let (all_finite, settled, final_value) = on_main(move || {
            set_reduce_motion_for_test(false);
            let mut runtime = make_runtime();
            let a = runtime.scope_run(|| {
                let a = spring(0.0f32, cfg);
                a.animate_to(target);
                a
            });
            let mut all_finite = a.value_signal().peek().is_finite();
            // Replay the generated dt sequence, then continue at the ceiling
            // until settled (BOUNDED so a divergence/deadlock fails not hangs).
            for &us in &dts_run {
                runtime.advance_animations(Duration::from_micros(us));
                all_finite &= a.value_signal().peek().is_finite();
            }
            let mut settled = !a.is_animating();
            for _ in 0..6000 {
                if settled {
                    break;
                }
                runtime.advance_animations(PROD_DT_CEILING);
                all_finite &= a.value_signal().peek().is_finite();
                settled = !a.is_animating();
            }
            (all_finite, settled, a.value_signal().peek())
        });
        prop_assert!(
            all_finite,
            "spring wrote a non-finite value under cfg={cfg:?} target={target} \
             dts={dts:?} (final={final_value})"
        );
        prop_assert!(
            settled,
            "spring never settled (is_animating stuck true) under cfg={cfg:?} \
             target={target} dts={dts:?} (final={final_value})"
        );
        prop_assert!(
            final_value.is_finite(),
            "final settled value non-finite under cfg={cfg:?} target={target}"
        );
    }
}

// ===========================================================================
// Certify follow-up — a pathological frame delta near Duration::MAX must NOT
// panic in the wall-clock backstop's Duration add. Production hard-clamps dt to
// ~66.7ms (app.rs) so this is only reachable via an unclamped headless harness,
// but the backstop must `saturating_add` (NOT `+`), which overflows on a delta
// within ~10s of Duration::MAX. Pre-fix: PANIC "overflow when adding durations".
// ===========================================================================
#[test]
fn duration_max_dt_does_not_panic_and_settles_finite() {
    let outcome = drive_spring(SpringConfig::default(), 100.0, Duration::MAX, 4);
    assert!(
        outcome.all_finite,
        "Duration::MAX dt must keep the spring finite (no overflow panic)"
    );
    assert!(
        outcome.settled,
        "Duration::MAX dt must settle within the bounded budget (the wall-clock backstop fires)"
    );
    assert!(
        outcome.final_value.is_finite(),
        "settled value must be finite after a Duration::MAX frame"
    );
}
