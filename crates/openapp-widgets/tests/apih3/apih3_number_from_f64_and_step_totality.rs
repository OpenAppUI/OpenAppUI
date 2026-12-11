//! api-harden Wave 3 (picker-math) — `Number::from_f64` clamp totality +
//! `step_by`/`step_down_by`/`clamp_to` no-overflow property suite.
//!
//! **Ledger proptest target #9** (`from_f64` ∘ `clamp_to` always in
//! `[min,max]`, never panics, across every integer impl) **plus** the
//! picker-math worklist's flagged concern: *"step math near `T::MIN`/`T::MAX`
//! must not overflow"*.
//!
//! `Number::from_f64` is the inbound accesskit `Action::SetValue` narrow
//! path — `NumberField::set_from_f64` calls `T::from_f64(v).clamp_to(min,max)`
//! (`number/mod.rs`). A non-saturating cast (Rust `f64 as {int}` is
//! saturating since 1.45, and NaN → 0) or a panicking clamp would let an
//! AT-driven value crash the field. The steppers ride
//! `step_by`/`step_down_by` (saturating add/sub for integers) then
//! `clamp_to`; at the unbounded `Number::MIN`/`Number::MAX` defaults a
//! non-saturating step would panic under debug overflow-checks.
//!
//! Band-aid-immune: asserts computed containment / finiteness, never a
//! source string.
//!
//! **miri:** pure `f64`/integer arithmetic with no allocation, Signal,
//! Painter, or FFI in scope — this suite is miri-viable
//! (`cargo +nightly miri test -p openapp-widgets --test
//! apih3_number_from_f64_and_step_totality`).

#![forbid(unsafe_code)]

use openapp_widgets::Number;
use proptest::prelude::*;

// ─────────────────────────────────────────────────────────────────────
// from_f64 ∘ clamp_to containment + no-panic, per integer impl. The f64
// strategy spans finite magnitudes far outside every integer range PLUS
// the non-finite categories (NaN, ±Inf) accesskit could deliver.
// ─────────────────────────────────────────────────────────────────────

/// An f64 strategy that draws across all categories incl. NaN/±Inf and
/// magnitudes well past `i64`/`u64` range (so the saturating cast is
/// genuinely exercised, not just the in-range identity).
fn wild_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        proptest::num::f64::ANY,
        (-1.0e30_f64..1.0e30_f64),
        prop::sample::select(vec![
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -0.0,
            i64::MAX as f64,
            i64::MIN as f64,
            u64::MAX as f64,
            i32::MAX as f64 + 0.6, // rounds up past the max
            i32::MIN as f64 - 0.6, // rounds down past the min
        ]),
    ]
}

/// A FINITE f64 strategy spanning magnitudes past every integer range plus
/// the finite edge cases — the domain the `SetValue` caller guarantees.
fn finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        (-1.0e30_f64..1.0e30_f64),
        prop::sample::select(vec![
            0.0,
            -0.0,
            i64::MAX as f64,
            i64::MIN as f64,
            u64::MAX as f64,
            i32::MAX as f64 + 0.6, // rounds up past the max
            i32::MIN as f64 - 0.6, // rounds down past the min
            2.5,
            -2.5,
        ]),
    ]
}

macro_rules! from_f64_clamp_in_bounds {
    ($name:ident, $t:ty, $lo:expr, $span:expr) => {
        proptest! {
            #![proptest_config(ProptestConfig::with_cases(384))]
            #[test]
            fn $name(v in wild_f64(), lo in $lo, span in $span) {
                let min: $t = lo;
                let max: $t = min.saturating_add(span);
                // from_f64 must not panic (saturating cast, NaN→0) …
                let narrowed = <$t as Number>::from_f64(v);
                // … and the field's exact composition must land in [min,max].
                let clamped = narrowed.clamp_to(min, max);
                prop_assert!(
                    clamped >= min && clamped <= max,
                    "from_f64({}) = {} clamp_to({}, {}) = {} escaped the range",
                    v, narrowed, min, max, clamped
                );
                // And against the UNBOUNDED defaults the narrow is a no-op
                // clamp (never panics at the type extrema).
                let unbounded = narrowed.clamp_to(<$t as Number>::MIN, <$t as Number>::MAX);
                prop_assert_eq!(unbounded, narrowed, "clamp_to(MIN,MAX) is identity");
            }
        }
    };
}

from_f64_clamp_in_bounds!(from_f64_i32, i32, i32::MIN..=i32::MAX, 0i32..=1_000_000);
from_f64_clamp_in_bounds!(from_f64_i64, i64, i64::MIN..=i64::MAX, 0i64..=1_000_000_000);
from_f64_clamp_in_bounds!(
    from_f64_isize,
    isize,
    isize::MIN..=isize::MAX,
    0isize..=1_000_000
);
from_f64_clamp_in_bounds!(from_f64_u32, u32, 0u32..=u32::MAX, 0u32..=1_000_000);
from_f64_clamp_in_bounds!(from_f64_u64, u64, 0u64..=u64::MAX, 0u64..=1_000_000_000);
from_f64_clamp_in_bounds!(
    from_f64_usize,
    usize,
    0usize..=usize::MAX,
    0usize..=1_000_000
);

// f32/f64 from_f64 narrow + clamp.
//
// CONTRACT NOTE: unlike the INTEGER impls (which round-then-saturate, so a
// NaN/±Inf payload sanitizes to 0 / the type extremum), the FLOAT impls pass
// their argument through UNCHANGED (`v as f32` / `v`). The trait doc is
// explicit that "the caller passes a finite f64 (the runtime guards
// non-finite payloads)" for `SetValue`, so a NaN would flow straight through
// `clamp_to` (whose `<`/`>` comparisons are both false for NaN → NaN out).
// The in-range guarantee therefore holds for the FINITE domain the caller
// actually delivers; the non-finite case is covered by a totality-only arm
// below (no panic, no in-range claim). This split faithfully documents the
// integer-sanitizes / float-relies-on-precondition asymmetry — a regression
// that made a float `clamp_to` PANIC on a NaN bound, or made an integer
// `from_f64` stop saturating, still REDs.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn from_f64_float_narrow_clamp_in_bounds(
        v in finite_f64(),
        min in -1.0e6_f64..1.0e6_f64,
        span in 0.0_f64..2.0e6_f64,
    ) {
        let max = min + span;
        // f32 path
        let n32 = <f32 as Number>::from_f64(v);
        let c32 = n32.clamp_to(min as f32, max as f32);
        prop_assert!(
            c32 >= min as f32 && c32 <= max as f32,
            "f32 from_f64({}) clamp escaped [{}, {}]: {}", v, min as f32, max as f32, c32
        );
        // f64 path
        let n64 = <f64 as Number>::from_f64(v);
        let c64 = n64.clamp_to(min, max);
        prop_assert!(
            c64 >= min && c64 <= max,
            "f64 from_f64({}) clamp escaped [{}, {}]: {}", v, min, max, c64
        );
    }

    // Non-finite float payload: TOTALITY only. `from_f64` + `clamp_to` must
    // not panic for any f64 (incl. NaN/±Inf). We assert the call completes and
    // the finite-input branch stays consistent — NOT that a NaN lands in range
    // (that is the caller's finite-precondition responsibility, per the doc).
    #[test]
    fn from_f64_float_is_total_over_wild_f64(
        v in wild_f64(),
        min in -1.0e6_f64..1.0e6_f64,
        span in 0.0_f64..2.0e6_f64,
    ) {
        let max = min + span;
        let c32 = <f32 as Number>::from_f64(v).clamp_to(min as f32, max as f32);
        let c64 = <f64 as Number>::from_f64(v).clamp_to(min, max);
        // A finite input MUST clamp into range; a non-finite input must merely
        // not panic (reaching here proves totality).
        if v.is_finite() {
            prop_assert!(c64 >= min && c64 <= max, "finite v={} must clamp in-range", v);
            prop_assert!(c32 >= min as f32 && c32 <= max as f32, "finite v={} f32 in-range", v);
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// step_by / step_down_by no-overflow totality near the type extrema, then
// the NumberField composition (step then clamp) stays in [min,max]. The
// integer step is saturating; a non-saturating regression would PANIC in
// this debug (overflow-checked) test build for values near MIN/MAX.
// ─────────────────────────────────────────────────────────────────────

macro_rules! int_step_saturates {
    ($name:ident, $t:ty, $range:expr) => {
        proptest! {
            #![proptest_config(ProptestConfig::with_cases(384))]
            #[test]
            fn $name(v in $range, step in $range) {
                // Neither direction may panic even at the extremes …
                let up = v.step_by(step);
                let down = v.step_down_by(step);
                // Saturating semantics: stepping up never decreases below the
                // saturated floor, stepping down never exceeds the ceiling —
                // and the results are, trivially, valid values of the type
                // (the assertion below is the load-bearing composition).
                //
                // The field always clamps post-step; with UNBOUNDED defaults
                // that clamp is a no-op and the raw step must already be a
                // real value of the type (no overflow/wrap).
                let up_c = up.clamp_to(<$t as Number>::MIN, <$t as Number>::MAX);
                let down_c = down.clamp_to(<$t as Number>::MIN, <$t as Number>::MAX);
                prop_assert_eq!(up_c, up, "unbounded clamp after step_by is identity");
                prop_assert_eq!(down_c, down, "unbounded clamp after step_down_by is identity");
            }
        }
    };
}

int_step_saturates!(step_i32, i32, i32::MIN..=i32::MAX);
int_step_saturates!(step_i64, i64, i64::MIN..=i64::MAX);
int_step_saturates!(step_isize, isize, isize::MIN..=isize::MAX);
int_step_saturates!(step_u32, u32, 0u32..=u32::MAX);
int_step_saturates!(step_u64, u64, 0u64..=u64::MAX);
int_step_saturates!(step_usize, usize, 0usize..=usize::MAX);

// The stepper composition lands inside an ARBITRARY bounded [min,max] for
// integers — the exact `next.clamp_to(min,max)` shape `NumberField::step_up`
// / `step_down` / `scroll_tick` use.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn integer_step_then_clamp_stays_in_arbitrary_bounds(
        v in i64::MIN..=i64::MAX,
        step in 0i64..=1_000_000,
        lo in i64::MIN..=i64::MAX,
        span in 0i64..=1_000_000_000,
    ) {
        let min = lo;
        let max = min.saturating_add(span);
        let up = v.step_by(step).clamp_to(min, max);
        let down = v.step_down_by(step).clamp_to(min, max);
        prop_assert!(up >= min && up <= max, "step_up composition {} escaped [{},{}]", up, min, max);
        prop_assert!(down >= min && down <= max, "step_down composition {} escaped [{},{}]", down, min, max);
    }

    // Float step composition: a FINITE value stepped by a FINITE step, then
    // clamped to FINITE bounds, is always finite and in range — even when the
    // raw step overflows to ±∞ (which the clamp pulls back to a finite edge).
    #[test]
    fn float_step_then_clamp_is_finite_and_in_bounds(
        v in -1.0e30_f64..1.0e30_f64,
        step in -1.0e30_f64..1.0e30_f64,
        min in -1.0e6_f64..1.0e6_f64,
        span in 0.0_f64..2.0e6_f64,
    ) {
        let max = min + span;
        let up = v.step_by(step).clamp_to(min, max);
        let down = v.step_down_by(step).clamp_to(min, max);
        prop_assert!(up.is_finite() && up >= min && up <= max, "f64 step_up {} not finite/in-range", up);
        prop_assert!(down.is_finite() && down >= min && down <= max, "f64 step_down {} not finite/in-range", down);
    }
}

// ─────────────────────────────────────────────────────────────────────
// Deterministic extreme pins (not randomized): the literal MIN/MAX corner
// cases the property generalizes. A non-saturating step here would panic.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn step_at_integer_extrema_saturates_no_panic() {
    assert_eq!(i32::MAX.step_by(i32::MAX), i32::MAX, "i32 up-saturates");
    assert_eq!(
        i32::MIN.step_down_by(i32::MAX),
        i32::MIN,
        "i32 down-saturates"
    );
    assert_eq!(u64::MAX.step_by(u64::MAX), u64::MAX, "u64 up-saturates");
    assert_eq!(0u64.step_down_by(u64::MAX), 0, "u64 down-saturates at 0");
    assert_eq!(usize::MAX.step_by(1), usize::MAX, "usize up-saturates");
    assert_eq!(
        isize::MIN.step_down_by(1),
        isize::MIN,
        "isize down-saturates"
    );
}

#[test]
fn from_f64_out_of_range_saturates_no_panic() {
    // Well past every integer range, and the non-finite categories.
    assert_eq!(
        i32::from_f64(1.0e30),
        i32::MAX,
        "over-range f64 saturates up"
    );
    assert_eq!(
        i32::from_f64(-1.0e30),
        i32::MIN,
        "under-range f64 saturates down"
    );
    assert_eq!(u32::from_f64(-5.0), 0, "negative f64 → 0 for unsigned");
    assert_eq!(
        u32::from_f64(1.0e30),
        u32::MAX,
        "over-range f64 → max for unsigned"
    );
    assert_eq!(i64::from_f64(f64::NAN), 0, "NaN → 0 (Rust saturating cast)");
    assert_eq!(i64::from_f64(f64::INFINITY), i64::MAX, "+Inf → max");
    assert_eq!(i64::from_f64(f64::NEG_INFINITY), i64::MIN, "-Inf → min");
    // Rounding: 2.5 rounds to 3 (round-half-away-from-zero), -2.5 to -3.
    assert_eq!(i32::from_f64(2.5), 3, "round-half-away-from-zero up");
    assert_eq!(i32::from_f64(-2.5), -3, "round-half-away-from-zero down");
}
