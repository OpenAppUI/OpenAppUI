//! P4.13 coverage probe — `measure_text` DETERMINISM / idempotency
//! (text/measure POSITIVE-PATH correctness).
//!
//! SEAM: `openapp_layout::measure::measure_text` (measure.rs:90) builds a
//! FRESH, self-contained single-leaf `taffy::TaffyTree<MeasureCtx>` on
//! EVERY call (`TaffyTree::new()` + `new_leaf_with_context` +
//! `compute_layout_with_measure`). Because the measure tree is rebuilt per
//! invocation, the public API's reproducibility is NOT a given — any
//! ordering / allocation / Taffy-internal-state dependence would let the
//! returned `Size` drift between two calls with identical inputs. The §6.2
//! contract is that one widget = one reflow pass with a pure callback, so
//! the same `BoxConstraints` + an equivalent deterministic callback MUST
//! yield a byte-identical `Size`.
//!
//! WHAT'S ALREADY COVERED (do NOT duplicate): the in-crate `measure.rs`
//! unit tests pin (a) the narrow `Definite` wrap height and (b) the
//! `INFINITY`/`MaxContent` single-line height — each a SINGLE call, never
//! a repeat. The T2 probe (`probe_p413_text_measure_clamp.rs`) pins the
//! height-clamp on one call. The huge-definite probe
//! (`probe_p413_cov_text_measure_huge_definite_width_no_wrap.rs`) pins
//! Definite-vs-MaxContent PARITY across two DIFFERENT constraint shapes —
//! it does NOT repeat the SAME constraint to test run-to-run stability,
//! and it compares only `height` with an `abs() < 0.01` tolerance, not a
//! bitwise-exact `Size`. `seam_d7_l4` pins THEME-cascade determinism, not
//! the text-measure seam. T3 is the shaping-ENGINE oracle, not
//! `measure_text`. No determinism / idempotency test exists for the
//! `measure_text` measure-tree.
//!
//! THE GAP THIS FILLS: call `measure_text` TWICE with the SAME
//! `BoxConstraints` and an equivalent PURE callback, under BOTH the narrow
//! (wrapping) regime AND the wide (single-line) regime, and assert the two
//! `Size`s are EXACTLY equal — bitwise `f32 ==` on BOTH `width` and
//! `height`, not an approximate match. This pins that the per-call
//! rebuilt measure tree introduces zero nondeterminism.
//!
//! POSITIVE-PATH / GREEN-IF-CORRECT: a deterministic layout pass over a
//! self-contained tree with a pure callback is normal, correct behavior;
//! this SHOULD be GREEN. If the two `Size`s ever differ (even in the last
//! mantissa bit), `measure_text` is nondeterministic for identical inputs
//! — a NEW band-aid-immune RED witness. The observable is the `Size`
//! returned by the public `measure_text` API across repeated calls.
//!
//! BAND-AID-IMMUNE: the assertion is bitwise `==` on the public return
//! value; it cannot be made to pass by loosening a tolerance (there is no
//! tolerance), and it would FAIL the instant any run-to-run drift were
//! introduced into the measure tree.

use openapp_geo::Size;
use openapp_layout::{measure_text, BoxConstraints, TextMeasure};

/// Pure reflowing oracle, standing in for
/// `TextLayoutEngine::layout(text, style, width).intrinsic_size()`. It is
/// a deterministic `Fn(Option<f32>) -> Size`: a width >= 100 (or the
/// max-content `None` query) fits one 14px line at a 90px content width;
/// anything narrower wraps to two 28px lines at the queried width. The
/// fractional constants are deliberate so the result exercises real f32
/// values, making a bitwise-exact equality a meaningful claim.
fn pure_oracle() -> TextMeasure {
    Box::new(move |input: openapp_widget::MeasureInput| {
        let w = input.width;
        let size = {
            match w {
                Some(width) if width < 100.0 => Size {
                    width,
                    // Two wrapped lines; a non-round height to make `==` real.
                    height: 28.5,
                },
                Some(_) => Size {
                    // Single-line content width (independent of the budget) +
                    // a non-round single-line height.
                    width: 90.25,
                    height: 14.5,
                },
                None => Size {
                    width: 90.25,
                    height: 14.5,
                },
            }
        };
        openapp_widget::Measured::new(size)
    })
}

/// Bitwise-exact `Size` equality on BOTH fields (no tolerance). Uses the
/// raw f32 bit patterns so even a `-0.0` vs `+0.0` or last-mantissa-bit
/// drift is caught — the strongest possible determinism claim.
fn size_bits_eq(a: Size, b: Size) -> bool {
    a.width.to_bits() == b.width.to_bits() && a.height.to_bits() == b.height.to_bits()
}

#[test]
fn measure_text_is_deterministic_across_repeated_calls_both_regimes() {
    // ----- REGIME 1: NARROW (wrapping) constraint -----
    // max.width 50 < 100 -> `available_from_max` == Definite(50); the
    // oracle's wrap arm runs (two lines, height 28.5). max.height is
    // generous so `constrain` does not clamp the height.
    let narrow = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: 50.0,
            height: 1000.0,
        },
    };

    // Two INDEPENDENT calls with the SAME constraints and an EQUIVALENT
    // pure callback (rebuilt each time so each call gets its own fresh
    // closure value — equivalent inputs, not a shared mutable closure).
    let narrow_a = measure_text(narrow, pure_oracle());
    let narrow_b = measure_text(narrow, pure_oracle());

    // BAND-AID-IMMUNE OBSERVABLE: the two narrow-regime `Size`s are
    // bitwise-identical. Any drift from the per-call rebuilt measure tree
    // would make these differ -> NEW RED witness.
    assert!(
        size_bits_eq(narrow_a, narrow_b),
        "narrow (wrapping) regime must be DETERMINISTIC: \
         call A = ({}, {}) [bits {:#x}, {:#x}] vs \
         call B = ({}, {}) [bits {:#x}, {:#x}]",
        narrow_a.width,
        narrow_a.height,
        narrow_a.width.to_bits(),
        narrow_a.height.to_bits(),
        narrow_b.width,
        narrow_b.height,
        narrow_b.width.to_bits(),
        narrow_b.height.to_bits(),
    );

    // Sanity (non-vacuity): the narrow regime actually took the WRAP path.
    // The oracle reports 28.5 for two lines; `measure_text` runs Taffy with
    // its DEFAULT integer rounding enabled (it does not disable rounding),
    // so the public result is the deterministically-rounded 29.0 — NOT the
    // single-line height. The point is that the determinism above is over a
    // real, non-degenerate reflow (a genuine two-line height), not a zero.
    // We assert it is the wrap height and STRICTLY ABOVE the single-line
    // height, so the claim survives the rounding without pinning the raw
    // oracle byte.
    assert!(
        narrow_a.height.to_bits() == 29.0_f32.to_bits(),
        "narrow regime must have reflowed to the (rounded) two-line height \
         29.0 [oracle 28.5, Taffy default rounding] (non-vacuous \
         determinism), got {}",
        narrow_a.height,
    );

    // ----- REGIME 2: WIDE (single-line) constraint -----
    // max.width INFINITY -> `available_from_max` == MaxContent ->
    // definite_width == None -> the oracle's single-line arm runs
    // (height 14.5, content width 90.25). `constrain` with INFINITY max
    // leaves the values untouched.
    let wide = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    };

    let wide_a = measure_text(wide, pure_oracle());
    let wide_b = measure_text(wide, pure_oracle());

    // BAND-AID-IMMUNE OBSERVABLE: the two wide-regime `Size`s are
    // bitwise-identical across repeated calls.
    assert!(
        size_bits_eq(wide_a, wide_b),
        "wide (single-line) regime must be DETERMINISTIC: \
         call A = ({}, {}) [bits {:#x}, {:#x}] vs \
         call B = ({}, {}) [bits {:#x}, {:#x}]",
        wide_a.width,
        wide_a.height,
        wide_a.width.to_bits(),
        wide_a.height.to_bits(),
        wide_b.width,
        wide_b.height,
        wide_b.width.to_bits(),
        wide_b.height.to_bits(),
    );

    // Sanity (non-vacuity): the wide regime actually took the SINGLE-LINE
    // path. The oracle reports (90.25, 14.5); with Taffy's default integer
    // rounding the public result is the deterministically-rounded
    // (90.0, 15.0). Again we pin the rounded observed value (not the raw
    // oracle byte) so the determinism claim is over a real, non-degenerate
    // single-line size.
    assert!(
        wide_a.height.to_bits() == 15.0_f32.to_bits()
            && wide_a.width.to_bits() == 90.0_f32.to_bits(),
        "wide regime must have produced the (rounded) single-line size \
         (90.0, 15.0) [oracle (90.25, 14.5), Taffy default rounding] \
         (non-vacuous determinism), got ({}, {})",
        wide_a.width,
        wide_a.height,
    );

    // Cross-regime sanity: the two regimes are genuinely DIFFERENT results,
    // so the determinism claim is not trivially satisfied by every call
    // returning the same constant Size regardless of input.
    assert!(
        !size_bits_eq(narrow_a, wide_a),
        "the narrow and wide regimes must produce DIFFERENT sizes \
         (else determinism would be vacuous): narrow = ({}, {}), \
         wide = ({}, {})",
        narrow_a.width,
        narrow_a.height,
        wide_a.width,
        wide_a.height,
    );
}
