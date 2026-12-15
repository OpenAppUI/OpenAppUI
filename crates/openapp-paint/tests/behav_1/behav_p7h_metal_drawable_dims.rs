//! Phase 7 (Metal GPU) — AIRTIGHT hardening — Wave 3 (COVERAGE), card
//! `cov1-metal-math`.
//!
//! ============================================================================
//! WHAT THIS FILE CLOSES — the headline coverage-theater hole (baseline Finding A)
//! ============================================================================
//!
//! The Wave-1 hunt's HEADLINE finding was COVERAGE THEATER: every "green"
//! degenerate/edge-case assertion over the Metal drawable-size math runs against
//! a *LOCAL reimplemented copy* of the recompute, not the real production fn:
//!   - `crates/openapp-paint/tests/cov_p7_e4_metal_drawable_size_edge_cases.rs`
//!     calls a file-local `drawable_size_px(u32, u32, f32)`.
//!   - `crates/openapp-paint/tests/seam_metal_drawable_dims_logic.rs` and
//!     `crates/openapp-paint/tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`
//!     each define a file-local `metal_drawable_dims` / `metal_contents_scale`.
//!   - The one source-presence witness that *does* `use openapp_paint::{...}`
//!     (`seam_p7_e4_drawable_size_recompute.rs`) is `#![cfg(feature =
//!     "gpu-metal")]` — it compiles to EMPTY on the default + `__test-support` CI
//!     builds, so it exercises the real fn on NO ungated run.
//! So mutating the REAL `openapp_paint::metal_drawable_dims` (floor→0, or
//! saturate→wrapping `as u32`) survived the whole suite — the baseline proved
//! this by by-hand mutation.
//!
//! THIS FILE is the band-aid-immune fix: it is **UN-GATED** (no `gpu-metal`, no
//! `__test-support`) and binds the **PRODUCTION** crate-root symbols
//! `openapp_paint::metal_drawable_dims(Size, f32) -> (u32, u32)` and
//! `openapp_paint::metal_contents_scale(f32) -> f64` directly. The helpers are
//! feature-agnostic pure arithmetic exported un-gated from `lib.rs` (the `snap_*`
//! pattern), so they are reachable — and now MUTATION-PINNED — on every target,
//! including non-macOS CI. Every load-bearing assertion below RED-flips when the
//! real fn's C-DEG min-1 floor or its `i32::MAX` saturating ceiling is mutated
//! (proven by by-hand mutation in this card; see the per-test mutation notes).
//!
//! ============================================================================
//! THE SANCTIONED 1-LINE PRODUCTION EDIT (metal.rs +Inf hardening) — RED-FIRST
//! ============================================================================
//!
//! `metal_drawable_dims` floors a *non-finite* product to min-1 via
//! `!rounded.is_finite() || rounded < 1.0`. That over-floors a **+Inf** product:
//! a finite huge logical dim multiplied by a finite scale can overflow `f64` to
//! `+Inf`, and the old guard collapses it to `1` — even though the SAME dim at a
//! SMALLER scale (where the product stays finite-but-`>= i32::MAX`) saturates to
//! `i32::MAX`. That is a NON-MONOTONIC collapse: scaling UP shrinks the drawable
//! from `i32::MAX` to `1`. The 1-line fix routes a `+Inf` product to the
//! `i32::MAX` SATURATE arm (only `NaN` / `-Inf` / finite-`< 1.0` → min-1), so a
//! finite huge dim never collapses to 1 and monotonicity-in-scale +
//! monotonicity-in-dim both hold. Concretely: `!rounded.is_finite()` →
//! `rounded.is_nan()` in the first guard (`+Inf >= i32::MAX as f64` is already
//! `true`, so `+Inf` falls through to the saturate arm; `-Inf < 1.0` keeps `-Inf`
//! on the min-1 arm; `NaN` stays on the min-1 arm because every `NaN` comparison
//! is `false`).
//!
//! The two proptests `prop_monotonic_non_decreasing_in_scale` and
//! `prop_monotonic_non_decreasing_in_dim` are RED on the current (pre-fix)
//! metal.rs (they find the `+Inf`-product collapse) and GREEN after the 1-line
//! fix. `monotonicity_plus_inf_product_does_not_collapse_to_one` is the
//! DETERMINISTIC anchor for the same defect (so the RED-first / AP#18 revert
//! proof is reproducible, not shrink-dependent).
//!
//! **+Inf is UNREACHABLE via the resize/scale hot path** (a real
//! `Window::inner_size()` logical extent × a real `scale_factor()` cannot
//! overflow `f64`); this is DEFENSIVE public-API hardening of the pure helper,
//! so it is a proptest + coverage item, NOT a user-facing bug.
//!
//! ============================================================================
//! BINDS THE PRODUCTION SYMBOLS (no local reimplementation anywhere in this file)
//! ============================================================================
//!
//!   - `openapp_paint::metal_drawable_dims(Size, f32) -> (u32, u32)`
//!   - `openapp_paint::metal_contents_scale(f32) -> f64`
//!   - `openapp_paint::Size` (the `f64`-component logical-size input type)
//!
//! miri = N/A: the openapp-paint test deps pull skia/metal FFI miri cannot
//! execute (same posture as the text/platform/layout campaigns). The invariants
//! are PROPTESTed instead.
//!
//! DO NOT delete / `#[ignore]` / weaken this file. If the real
//! `metal_drawable_dims` ever regresses its floor or saturate arm, the
//! assertions + proptests below go RED on purpose — that is the point.
//! ============================================================================

#![forbid(unsafe_code)]

use openapp_paint::{metal_contents_scale, metal_drawable_dims, Size};
use proptest::prelude::*;

/// The Skia surface dimension ceiling — parity with
/// `RasterSurface::ensure` (`crates/openapp-paint/src/skia/surface.rs:113`,
/// `i32::try_from(width).unwrap_or(i32::MAX)`) and `metal.rs`'s
/// `I32_MAX_AS_U32`. A pathological resize must hand BOTH backends this same
/// non-wrapping ceiling.
const I32_MAX_AS_U32: u32 = i32::MAX as u32; // 2_147_483_647

// ============================================================================
// EXPLICIT DEGENERATE BEHAVIORAL CASES — bind the PRODUCTION fn directly.
// Each pins a concrete `(u32, u32)`; the per-test mutation note names the
// production mutation each assertion RED-flips.
// ============================================================================

/// **HAPPY PATH (anchors the math against the degenerate arms).** 800×600 @2×
/// retina = (1600, 1200); 1× = identity. Mutation catch: dropping `* scale`
/// reads (800, 600) and fails.
#[test]
fn drawable_dims_happy_path_2x_and_1x() {
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), 2.0),
        (1600, 1200),
        "PRODUCTION metal_drawable_dims({{800,600}}, 2.0) must be the 2× physical \
         dims (1600, 1200)."
    );
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), 1.0),
        (800, 600),
        "PRODUCTION metal_drawable_dims({{800,600}}, 1.0) must equal the logical size."
    );
}

/// **NaN scale ⇒ min-1 (1, 1), never (0, 0), never a wrapped value, never a
/// panic.** Mutation catch: floor→0 reads (0, 0); a `rounded as u32` of a NaN
/// product reads a garbage/0 value.
#[test]
fn drawable_dims_nan_scale_floors_to_one() {
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), f32::NAN),
        (1, 1),
        "PRODUCTION: a NaN scale on a real window floors each axis to 1 per C-DEG \
         — never (0, 0), never a NaN-through-`as u32` garbage value, never a panic."
    );
}

/// **+Inf scale ⇒ min-1 (1, 1).** A `+Inf` *scale* (the input is non-finite, not
/// the product) is degenerate from the start; the product is `+Inf`. AFTER the
/// 1-line hardening the `+Inf` product routes to the saturate arm, so this axis
/// becomes `i32::MAX`. This pins the POST-FIX behavior of a non-finite SCALE
/// input. (Distinct from a non-finite PRODUCT of finite inputs, exercised by the
/// monotonicity proptests.) Mutation catch: reverting the hardening (`is_nan()` →
/// `!is_finite()`) flips this back to (1, 1) and fails.
#[test]
fn drawable_dims_plus_inf_scale_saturates_after_hardening() {
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), f32::INFINITY),
        (I32_MAX_AS_U32, I32_MAX_AS_U32),
        "PRODUCTION (post +Inf hardening): a +Inf scale ⇒ +Inf product routes to \
         the i32::MAX saturate arm ({I32_MAX_AS_U32}), NOT the min-1 floor — so a \
         non-finite-large extent never collapses to 1. Reverting the 1-line fix \
         flips this to (1, 1)."
    );
}

/// **-Inf scale ⇒ min-1 (1, 1).** A `-Inf` product is sub-1 (`-Inf < 1.0`), so it
/// floors to 1 BOTH before and after the hardening (the hardening only re-homes
/// `+Inf`). Mutation catch: floor→0 reads (0, 0); routing `-Inf` to the saturate
/// arm would wrongly read `i32::MAX`.
#[test]
fn drawable_dims_neg_inf_scale_floors_to_one() {
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), f32::NEG_INFINITY),
        (1, 1),
        "PRODUCTION: a -Inf scale ⇒ -Inf product (< 1.0) floors to 1 per C-DEG \
         (the hardening re-homes only +Inf; -Inf stays on the min-1 arm)."
    );
}

/// **Zero / negative / sub-1 scale and zero dim ⇒ min-1 per axis, never (0, 0).**
/// Mutation catch: dropping the `< 1.0` min-1 floor reads (0, 0) for the zero /
/// negative cases and a wrapped negative `as u32` for the negative case.
#[test]
fn drawable_dims_zero_negative_subnormal_and_zero_dim_floor_to_one() {
    // Zero scale: product 0 < 1.0 ⇒ (1, 1).
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), 0.0),
        (1, 1),
        "0.0 scale ⇒ 0 product ⇒ (1, 1), never (0, 0)."
    );
    // Negative scale: negative product ⇒ (1, 1), never a wrapping `as u32`.
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 600.0), -2.0),
        (1, 1),
        "negative scale ⇒ negative product ⇒ (1, 1), never a wrapping negative `as u32`."
    );
    // Subnormal-positive scale whose product rounds below 1 ⇒ (1, 1).
    assert_eq!(
        metal_drawable_dims(Size::new(1.0, 1.0), f32::MIN_POSITIVE),
        (1, 1),
        "a subnormal positive scale ⇒ product rounds to 0 (< 1.0) ⇒ (1, 1)."
    );
    // Zero dim on one axis floors THAT axis to 1; the other scales normally.
    assert_eq!(
        metal_drawable_dims(Size::new(0.0, 600.0), 2.0),
        (1, 1200),
        "zero width floors to 1 (max(1, round(0*2))); the 600 axis scales to 1200 \
         — per-axis min-1, never a (0, …) extent."
    );
    assert_eq!(
        metal_drawable_dims(Size::new(800.0, 0.0), 2.0),
        (1600, 1),
        "zero height floors to 1; the 800 axis scales to 1600 — per-axis min-1."
    );
    // Both dims zero (fully minimized window) ⇒ (1, 1), never (0, 0).
    assert_eq!(
        metal_drawable_dims(Size::new(0.0, 0.0), 2.0),
        (1, 1),
        "0×0 window floors to (1, 1) per C-DEG; the zero-size present-skip is the \
         caller's job, not this fn's."
    );
    // Negative dim (nonsense, defensive) ⇒ (1, 1).
    assert_eq!(
        metal_drawable_dims(Size::new(-800.0, -600.0), 2.0),
        (1, 1),
        "negative dims ⇒ negative product ⇒ (1, 1), never a wrapping `as u32`."
    );
}

/// **Fractional scale rounds at the .5 boundary (winit `to_physical` =
/// round-half-away-from-zero).** 101 @1.5× = 151.5 → 152 (floor/trunc would
/// under-size to 151). Mutation catch: `round`→`floor`/`trunc` reads (151, 151).
#[test]
fn drawable_dims_fractional_scale_rounds_at_half_boundary() {
    assert_eq!(
        metal_drawable_dims(Size::new(101.0, 101.0), 1.5),
        (152, 152),
        "PRODUCTION: 101*1.5 = 151.5 must round to 152 (winit `to_physical` \
         round-half-away-from-zero); floor/trunc would under-size to 151 and leave \
         a 1px uncovered seam."
    );
    // Round-DOWN side of the boundary (kills a `ceil` mutant the .5 case lets
    // through): 100.4 @1.0× = 100.4 → 100 (ceil would over-size to 101).
    assert_eq!(
        metal_drawable_dims(Size::new(100.4, 100.6), 1.0),
        (100, 101),
        "PRODUCTION: round(100.4)=100 (DOWN), round(100.6)=101 (UP) — kills a \
         `ceil` mutant."
    );
}

/// **A `> i32::MAX` product saturates to `i32::MAX as u32` — parity with
/// `RasterSurface::ensure` (surface.rs:113).** Mutation catch: replacing the
/// saturating ceiling with a wrapping `as u32` reads a small wrong value (the
/// low bits of the `> i32::MAX` product), NOT 2_147_483_647.
#[test]
fn drawable_dims_large_product_saturates_at_i32_max_ceiling() {
    // A finite huge logical dim driven over the ceiling by a 2× scale.
    assert_eq!(
        metal_drawable_dims(Size::new(1_500_000_000.0, 1000.0), 2.0),
        (I32_MAX_AS_U32, 2000),
        "PRODUCTION: 1.5e9 @2× = 3.0e9 > i32::MAX must saturate to i32::MAX \
         ({I32_MAX_AS_U32}) (parity with surface.rs:113's \
         `i32::try_from(..).unwrap_or(i32::MAX)`); the 1000-px axis scales \
         normally to 2000 — per-axis saturation, no cross-axis contamination, no \
         wrap, no panic."
    );
    // Exactly i32::MAX @1× stays i32::MAX (no off-by-one that clips a legitimately
    // representable max dimension).
    assert_eq!(
        metal_drawable_dims(Size::new(I32_MAX_AS_U32 as f64, 1.0), 1.0),
        (I32_MAX_AS_U32, 1),
        "PRODUCTION: exactly i32::MAX @1× is representable and must NOT be clipped \
         below the ceiling."
    );
    // A value just past i32::MAX @1× saturates to i32::MAX (the small axis is
    // untouched — no false saturation).
    assert_eq!(
        metal_drawable_dims(Size::new((I32_MAX_AS_U32 as f64) + 1.0, 100.0), 1.0),
        (I32_MAX_AS_U32, 100),
        "PRODUCTION: a width just past i32::MAX @1× saturates to i32::MAX; the \
         small height is untouched."
    );
}

/// **`metal_contents_scale` is the EXACT identity map widened to `f64` — no
/// clamp, no round.** Mutation catch: a hardcoded `1.0` (the "forgot to
/// propagate the new backing scale" E6 bug) fails the 2×/fractional cases; a
/// rounded return fails the fractional case; a clamp-to-1 fails the 0.0 case.
#[test]
fn contents_scale_is_exact_identity_no_clamp_no_round() {
    assert_eq!(metal_contents_scale(2.0), 2.0_f64, "2× retina");
    assert_eq!(metal_contents_scale(1.0), 1.0_f64, "1× display");
    assert_eq!(
        metal_contents_scale(1.5),
        1.5_f64,
        "1.5× scaled 'More Space' mode"
    );
    assert_eq!(metal_contents_scale(2.5), 2.5_f64, "2.5× scaled mode");
    // EXACT identity, NOT clamped: contents_scale carries even degenerate values
    // through verbatim (the min-1 clamp lives only in metal_drawable_dims, never
    // here — contents_scale is `scale_factor as f64`).
    assert_eq!(
        metal_contents_scale(0.0),
        0.0_f64,
        "contents_scale is the EXACT identity — a 0.0 scale stays 0.0, NOT clamped \
         to 1.0 (the min-1 clamp is a drawable-DIMS contract, not a contents-scale one)."
    );
    // Mutation made explicit: a hardcoded-1.0 return fails.
    assert_ne!(
        metal_contents_scale(2.0),
        1.0_f64,
        "contents_scale must reflect the NEW backing scale, not stay at 1.0."
    );
}

// ============================================================================
// DETERMINISTIC +Inf HARDENING ANCHOR (RED-first / AP#18 reproducible proof)
// ============================================================================

/// **DETERMINISTIC anchor for the +Inf-product monotonicity collapse (the
/// sanctioned 1-line metal.rs hardening).**
///
/// A finite huge logical dim (`1e308`) at scale 1.0 has a finite product
/// `>= i32::MAX` ⇒ saturates to `i32::MAX`. The SAME dim at scale 4.0 overflows
/// `f64` to `+Inf`. On the PRE-FIX metal.rs the `+Inf` product hits the
/// `!is_finite()` min-1 arm and collapses to 1 — so scaling UP SHRINKS the
/// drawable from `i32::MAX` to 1 (non-monotonic). After the 1-line fix the `+Inf`
/// product routes to the saturate arm, so both stay `i32::MAX`.
///
/// RED on current metal.rs (the scale-4.0 axis reads 1); GREEN after the fix
/// (both read i32::MAX); AP#18: revert the fix ⇒ RED again. Deterministic (no
/// proptest shrink), so the RED-first proof is reproducible.
#[test]
fn monotonicity_plus_inf_product_does_not_collapse_to_one() {
    let dim = Size::new(1e308, 1.0);
    let at_1x = metal_drawable_dims(dim, 1.0).0; // finite product >= i32::MAX
    let at_4x = metal_drawable_dims(dim, 4.0).0; // +Inf product (1e308 * 4 overflows f64)

    assert_eq!(
        at_1x, I32_MAX_AS_U32,
        "1e308 @1× has a finite product >= i32::MAX and must saturate to \
         {I32_MAX_AS_U32}."
    );
    assert_eq!(
        at_4x, I32_MAX_AS_U32,
        "1e308 @4× overflows f64 to +Inf; after the 1-line +Inf hardening the \
         +Inf product routes to the i32::MAX saturate arm ({I32_MAX_AS_U32}), NOT \
         the min-1 floor. PRE-FIX this reads 1 (the non-monotonic collapse this \
         card fixes)."
    );
    assert!(
        at_1x <= at_4x,
        "monotonic-in-scale: scaling UP must never SHRINK the drawable \
         (at_1x={at_1x}, at_4x={at_4x}). A +Inf-product collapse to 1 violates this."
    );
}

// ============================================================================
// PROPTEST INVARIANTS over the full (w: f64, h: f64, scale: f32) domain.
// ============================================================================

/// Strategy for a logical dimension across the full meaningful domain: small,
/// normal, very large (past the saturate ceiling), and overflow-to-+Inf large.
fn dim_strategy() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(0.0_f64),
        0.0_f64..1.0,              // sub-1 ⇒ min-1 floor
        1.0_f64..10_000.0,         // normal window extents
        1_000_000_000.0_f64..1e18, // past the i32::MAX ceiling
        1e305_f64..f64::MAX,       // overflow-to-+Inf when scaled up
    ]
}

/// Strategy for a non-negative finite scale across the full meaningful domain.
fn scale_strategy() -> impl Strategy<Value = f32> {
    prop_oneof![
        Just(0.0_f32),
        0.0_f32..1.0,  // sub-1
        1.0_f32..4.0,  // normal 1×..4× backing scales
        4.0_f32..1e30, // large finite scale (drives overflow)
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// **TOTALITY / ALWAYS-FINITE-AND-IN-[1, i32::MAX]** — over the FULL domain
    /// (including NaN/±Inf scales and dims), `metal_drawable_dims` never panics
    /// and every returned axis is in `[1, i32::MAX as u32]`: never 0, never a
    /// wrapped value, never a value above the ceiling. Holds before AND after the
    /// +Inf hardening (the hardening moves +Inf from 1 to i32::MAX — both in
    /// range). Mutation catch: floor→0 produces an out-of-range 0; saturate→wrap
    /// produces a value `> i32::MAX`.
    #[test]
    fn prop_always_finite_in_range(
        w in prop_oneof![dim_strategy(), Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY), -1e300_f64..0.0],
        h in prop_oneof![dim_strategy(), Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY), -1e300_f64..0.0],
        s in prop_oneof![scale_strategy(), Just(f32::NAN), Just(f32::INFINITY), Just(f32::NEG_INFINITY), -1e30_f32..0.0],
    ) {
        let (dw, dh) = metal_drawable_dims(Size::new(w, h), s);
        prop_assert!(dw >= 1, "width must be >= 1 (C-DEG min-1 floor); got {dw} for ({w}, {h}) @ {s}");
        prop_assert!(dh >= 1, "height must be >= 1 (C-DEG min-1 floor); got {dh} for ({w}, {h}) @ {s}");
        prop_assert!(dw <= I32_MAX_AS_U32, "width must be <= i32::MAX (saturate ceiling); got {dw}");
        prop_assert!(dh <= I32_MAX_AS_U32, "height must be <= i32::MAX (saturate ceiling); got {dh}");
    }

    /// **MONOTONIC-NON-DECREASING-IN-SCALE** — for a fixed FINITE non-negative
    /// dim, increasing a FINITE non-negative scale never shrinks the drawable.
    /// RED on the current metal.rs: a finite huge dim's product overflows to
    /// `+Inf` at the larger scale and collapses to 1 while the smaller scale
    /// saturates to i32::MAX. GREEN after the 1-line +Inf hardening.
    #[test]
    fn prop_monotonic_non_decreasing_in_scale(
        w in dim_strategy(),
        h in dim_strategy(),
        s1 in scale_strategy(),
        s2 in scale_strategy(),
    ) {
        let (lo, hi) = if s1 <= s2 { (s1, s2) } else { (s2, s1) };
        let (w_lo, _) = metal_drawable_dims(Size::new(w, h), lo);
        let (w_hi, _) = metal_drawable_dims(Size::new(w, h), hi);
        let (_, h_lo) = metal_drawable_dims(Size::new(w, h), lo);
        let (_, h_hi) = metal_drawable_dims(Size::new(w, h), hi);
        prop_assert!(
            w_lo <= w_hi,
            "monotonic-in-scale (width): scale {lo} -> {w_lo} but scale {hi} -> {w_hi} \
             for dim {w} (a +Inf-product collapse to 1 violates this)"
        );
        prop_assert!(
            h_lo <= h_hi,
            "monotonic-in-scale (height): scale {lo} -> {h_lo} but scale {hi} -> {h_hi} \
             for dim {h}"
        );
    }

    /// **MONOTONIC-NON-DECREASING-IN-DIM** — for a fixed FINITE non-negative
    /// scale, increasing a FINITE non-negative dim never shrinks that axis. RED
    /// on the current metal.rs (a huge dim overflows to +Inf and collapses to 1
    /// while a smaller dim saturates to i32::MAX); GREEN after the +Inf hardening.
    #[test]
    fn prop_monotonic_non_decreasing_in_dim(
        d1 in dim_strategy(),
        d2 in dim_strategy(),
        s in scale_strategy(),
    ) {
        let (lo, hi) = if d1 <= d2 { (d1, d2) } else { (d2, d1) };
        // Use the SAME value on both axes so the width result is the per-axis
        // recompute of `lo`/`hi` directly.
        let (out_lo, _) = metal_drawable_dims(Size::new(lo, lo), s);
        let (out_hi, _) = metal_drawable_dims(Size::new(hi, hi), s);
        prop_assert!(
            out_lo <= out_hi,
            "monotonic-in-dim: dim {lo} -> {out_lo} but dim {hi} -> {out_hi} at \
             scale {s} (a +Inf-product collapse to 1 violates this)"
        );
    }

    /// **WINIT-PARITY** — for finite, non-degenerate, non-overflowing inputs the
    /// production fn equals winit's `LogicalSize::to_physical` =
    /// `round(logical * scale)` (round-half-away-from-zero), re-derived here
    /// independently (paint is a leaf crate; we do NOT call winit). Any divergence
    /// is the source of a 1px backend mismatch / black seam between the Metal path
    /// and the softbuffer fallback. Restricted to the in-range domain so the min-1
    /// floor and saturate ceiling never mask a divergence. Mutation catch:
    /// round→floor/ceil/trunc diverges from winit on a fractional product.
    #[test]
    fn prop_winit_to_physical_parity(
        w in 1.0_f64..50_000.0,
        h in 1.0_f64..50_000.0,
        s in 0.5_f32..8.0,
    ) {
        let winit = |dim: f64| -> u32 {
            // winit `to_physical` = `(logical * scale).round()` (round-half-away-
            // from-zero, the same `f64::round` the production fn uses). In this
            // restricted domain the product is in (0, i32::MAX), so the result
            // equals the production value with no clamp/saturate interference.
            (dim * (s as f64)).round() as u32
        };
        let (dw, dh) = metal_drawable_dims(Size::new(w, h), s);
        prop_assert_eq!(dw, winit(w), "winit-parity (width) for ({}, {}) @ {}", w, h, s);
        prop_assert_eq!(dh, winit(h), "winit-parity (height) for ({}, {}) @ {}", w, h, s);
    }

    /// **PHYS→LOGICAL→PHYS ROUND-TRIP** — taking an integer physical extent at an
    /// integer scale back through logical (`phys / scale`) and forward again
    /// (`metal_drawable_dims`) reproduces the original physical extent exactly
    /// (integer scales divide evenly and round-trip with no drift). Pins that the
    /// recompute is the exact inverse of the integer-scale logical division the
    /// softbuffer path performs. Mutation catch: round→floor/ceil breaks the
    /// round-trip at a non-trivial scale.
    #[test]
    fn prop_phys_logical_phys_round_trip(
        phys_logical in 1u32..20_000,
        scale in 1u32..8,
    ) {
        let phys = phys_logical * scale; // an integer physical extent at this scale
        let logical = (phys as f64) / (scale as f64); // exact integer division
        let (dw, _) = metal_drawable_dims(Size::new(logical, logical), scale as f32);
        prop_assert_eq!(
            dw, phys,
            "phys->logical->phys round-trip: phys {} / scale {} = logical {} -> \
             metal_drawable_dims should return {} (got {})",
            phys, scale, logical, phys, dw
        );
    }

    /// **`metal_contents_scale` IDENTITY-EXACT** — over the full f32 domain
    /// (including degenerate / non-finite scales) the result is bit-for-bit
    /// `scale as f64`: no clamp, no round, NaN-preserving. Mutation catch: any
    /// clamp/round/hardcode diverges from the exact widen.
    #[test]
    fn prop_contents_scale_identity_exact(s in prop_oneof![
        -1e30_f32..1e30,
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        Just(0.0_f32),
    ]) {
        let got = metal_contents_scale(s);
        if s.is_nan() {
            prop_assert!(got.is_nan(), "contents_scale must preserve NaN (got {got})");
        } else {
            prop_assert_eq!(
                got,
                s as f64,
                "contents_scale must be the EXACT `scale as f64` widen (no clamp/round) for {}",
                s
            );
        }
    }
}
