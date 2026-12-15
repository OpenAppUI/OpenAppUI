//! §3.1 BREADTH — `BoxConstraints::constrain` monotonicity + tight/loose
//! coherence, including adversarial (NaN / +∞ / negative / malformed) inputs.
//!
//! `constrain` is the heart of the layout negotiation; the existing suite pins
//! its OUTPUT INVARIANT (in-range), idempotence, and no-panic-on-NaN. This file
//! adds the *relational* contracts a single-input test cannot see:
//!
//!   W7   monotonicity — `s1 ≤ s2 ⟹ constrain(s1) ≤ constrain(s2)`. A clamp is
//!        a monotone map; a reversed bound or a special-case branch would break
//!        ordering and make layout non-deterministic in sibling order.
//!   W8   tight coherence — `tight(s).constrain(anything) == sanitize(s)` for
//!        EVERY input, including NaN/∞. The root viewport is a tight box; it
//!        must force its exact (sanitized) size regardless of child intent.
//!   W9   loose coherence — `loose(max).constrain(x)` equals the hand-computed
//!        `sanitize(x).clamp(0, sanitize(max))`. Exact, no tolerance.
//!   W10  monotonicity UNDER MALFORMED bounds (`max < min`) — the documented
//!        `max := sanitize(max).max(min)` contraction must STILL be monotone.
//!   W11  idempotence — `constrain(constrain(s)) == constrain(s)` (re-clamping a
//!        clamped value is a no-op). Complements the existing idempotence test
//!        by also exercising NaN/∞/negative seeds.
//!
//! The `sanitize`/expected-clamp helpers here MIRROR the production logic in
//! `constraints.rs` deliberately — they are a second, independent statement of
//! the contract so a mutation to the production copy is caught by divergence.
//!
//! FLOAT DISCIPLINE: every assertion is EXACT (`==`). `constrain` only ever
//! does `is_nan`/`< 0` sanitization + `f32::clamp` + `f32::max` — no arithmetic
//! that introduces rounding — so bit-exact comparison is correct, and the
//! `total_le` helper handles the NaN-free, sanitized domain (sanitized outputs
//! are never NaN).

use openapp_geo::{BoxConstraints, Size};
use proptest::prelude::*;

/// Second, independent copy of production `sanitize` (NaN/neg -> 0.0).
fn sanitize(v: f32) -> f32 {
    if v.is_nan() || v < 0.0 {
        0.0
    } else {
        v
    }
}

/// Hand-computed expected `constrain` per the documented contract.
fn expected_constrain(c: BoxConstraints, s: Size) -> Size {
    let min_w = sanitize(c.min.width);
    let min_h = sanitize(c.min.height);
    let max_w = sanitize(c.max.width).max(min_w);
    let max_h = sanitize(c.max.height).max(min_h);
    Size {
        width: sanitize(s.width).clamp(min_w, max_w),
        height: sanitize(s.height).clamp(min_h, max_h),
    }
}

/// Component-wise `<=` on sanitized (NaN-free) sizes.
fn size_le(a: Size, b: Size) -> bool {
    a.width <= b.width && a.height <= b.height
}

/// Adversarial f32 generator: ordinary band + the dangerous specials.
fn adversarial_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        -300.0_f32..300.0,
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        Just(0.0_f32),
        Just(-0.0_f32),
        Just(f32::MIN_POSITIVE),
        Just(f32::MAX),
    ]
}

prop_compose! {
    fn arb_size_adversarial()(w in adversarial_f32(), h in adversarial_f32()) -> Size {
        Size { width: w, height: h }
    }
}

prop_compose! {
    /// Well-formed-ish constraints from a finite non-negative band.
    fn arb_constraints()(
        min_w in 0.0_f32..100.0, min_h in 0.0_f32..200.0,
        ext_w in 0.0_f32..200.0, ext_h in 0.0_f32..200.0,
    ) -> BoxConstraints {
        BoxConstraints {
            min: Size { width: min_w, height: min_h },
            // max >= min by construction (the well-formed contract).
            max: Size { width: min_w + ext_w, height: min_h + ext_h },
        }
    }
}

prop_compose! {
    /// MALFORMED constraints: max may be below min, and either bound may be a
    /// dangerous special. Exercises the `max := sanitize(max).max(min)` branch.
    fn arb_constraints_malformed()(
        min_w in adversarial_f32(), min_h in adversarial_f32(),
        max_w in adversarial_f32(), max_h in adversarial_f32(),
    ) -> BoxConstraints {
        BoxConstraints {
            min: Size { width: min_w, height: min_h },
            max: Size { width: max_w, height: max_h },
        }
    }
}

// -----------------------------------------------------------------
// W7 — constrain is monotone in the input size (well-formed bounds).
// -----------------------------------------------------------------
#[test]
fn constrain_is_monotone_in_input() {
    proptest!(|(c in arb_constraints(), a in 0.0_f32..300.0, b in 0.0_f32..300.0,
                da in 0.0_f32..300.0, db in 0.0_f32..300.0)| {
        // s1 <= s2 by construction (s2 = s1 + non-negative delta).
        let s1 = Size { width: a, height: b };
        let s2 = Size { width: a + da, height: b + db };
        prop_assert!(size_le(s1, s2));
        let r1 = c.constrain(s1);
        let r2 = c.constrain(s2);
        prop_assert!(size_le(r1, r2),
            "monotonicity broke: c={:?} s1={:?}->{:?}  s2={:?}->{:?}", c, s1, r1, s2, r2);
    });
}

// -----------------------------------------------------------------
// W8 — tight(s) forces the (sanitized) exact size for ANY input.
// -----------------------------------------------------------------
#[test]
fn tight_forces_exact_sanitized_size() {
    proptest!(|(sw in adversarial_f32(), sh in adversarial_f32(), input in arb_size_adversarial())| {
        let target = Size { width: sw, height: sh };
        let c = BoxConstraints::tight(target);
        let got = c.constrain(input);
        // tight => min == max == target; result is sanitize(target) regardless
        // of input (sanitize(input) is clamped into [sanitize(target),sanitize(target)]).
        let want = Size { width: sanitize(sw), height: sanitize(sh) };
        prop_assert_eq!(got, want, "tight({:?}).constrain({:?})", target, input);
    });
}

// -----------------------------------------------------------------
// W9 — loose(max).constrain(x) == sanitize(x).clamp(0, sanitize(max)).
// -----------------------------------------------------------------
#[test]
fn loose_is_sanitized_clamp_into_zero_max() {
    proptest!(|(mw in adversarial_f32(), mh in adversarial_f32(), input in arb_size_adversarial())| {
        let c = BoxConstraints::loose(Size { width: mw, height: mh });
        prop_assert_eq!(c.min, Size::default());
        let got = c.constrain(input);
        let want = Size {
            width: sanitize(input.width).clamp(0.0, sanitize(mw)),
            height: sanitize(input.height).clamp(0.0, sanitize(mh)),
        };
        prop_assert_eq!(got, want, "loose({},{}).constrain({:?})", mw, mh, input);
    });
}

// -----------------------------------------------------------------
// W10 — monotonicity holds even with malformed (max<min, NaN, ∞) bounds.
// -----------------------------------------------------------------
#[test]
fn constrain_is_monotone_even_with_malformed_bounds() {
    proptest!(|(c in arb_constraints_malformed(), a in 0.0_f32..300.0, b in 0.0_f32..300.0,
                da in 0.0_f32..300.0, db in 0.0_f32..300.0)| {
        let s1 = Size { width: a, height: b };
        let s2 = Size { width: a + da, height: b + db };
        let r1 = c.constrain(s1);
        let r2 = c.constrain(s2);
        // Never NaN (no-panic contract) and ordered.
        prop_assert!(!r1.width.is_nan() && !r1.height.is_nan());
        prop_assert!(!r2.width.is_nan() && !r2.height.is_nan());
        prop_assert!(size_le(r1, r2),
            "malformed monotonicity broke: c={:?} {:?}->{:?} {:?}->{:?}", c, s1, r1, s2, r2);
    });
}

// -----------------------------------------------------------------
// W11 — idempotence across the adversarial domain (incl. NaN/∞ seeds).
// -----------------------------------------------------------------
#[test]
fn constrain_is_idempotent_adversarial() {
    proptest!(|(c in arb_constraints_malformed(), s in arb_size_adversarial())| {
        let once = c.constrain(s);
        let twice = c.constrain(once);
        prop_assert_eq!(once, twice, "not idempotent: c={:?} s={:?}", c, s);
    });
}

// -----------------------------------------------------------------
// Cross-check: the production result ALWAYS equals our independent
// expected_constrain over the full adversarial domain. This is the single
// strongest mutation-catcher — any divergence in the production clamp logic
// shows up as inequality.
// -----------------------------------------------------------------
#[test]
fn constrain_matches_independent_reference() {
    proptest!(|(c in arb_constraints_malformed(), s in arb_size_adversarial())| {
        prop_assert_eq!(c.constrain(s), expected_constrain(c, s),
            "production diverged from reference: c={:?} s={:?}", c, s);
    });
}

// -----------------------------------------------------------------
// Spot fixtures — exact hand-computed anchors.
// -----------------------------------------------------------------

#[test]
fn fixture_tight_extreme_inputs() {
    let c = BoxConstraints::tight(Size {
        width: 100.0,
        height: 100.0,
    });
    assert_eq!(
        c.constrain(Size {
            width: 1.0,
            height: 1.0
        }),
        Size {
            width: 100.0,
            height: 100.0
        }
    );
    assert_eq!(
        c.constrain(Size {
            width: 999.0,
            height: 999.0
        }),
        Size {
            width: 100.0,
            height: 100.0
        }
    );
    assert_eq!(
        c.constrain(Size {
            width: f32::NAN,
            height: f32::INFINITY
        }),
        Size {
            width: 100.0,
            height: 100.0
        }
    );
}

#[test]
fn fixture_tight_zero_and_inf_target() {
    // tight(0,0) forces zero on any input.
    let c0 = BoxConstraints::tight(Size {
        width: 0.0,
        height: 0.0,
    });
    assert_eq!(
        c0.constrain(Size {
            width: 999.0,
            height: 999.0
        }),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
    // tight(∞,∞) sanitizes target? No — +∞ survives sanitize; result is +∞.
    let cinf = BoxConstraints::tight(Size {
        width: f32::INFINITY,
        height: f32::INFINITY,
    });
    let r = cinf.constrain(Size {
        width: 0.0,
        height: 0.0,
    });
    assert!(r.width.is_infinite() && r.width > 0.0);
    assert!(r.height.is_infinite() && r.height > 0.0);
}

#[test]
fn fixture_loose_clamp() {
    let c = BoxConstraints::loose(Size {
        width: 100.0,
        height: 100.0,
    });
    assert_eq!(
        c.constrain(Size {
            width: 50.0,
            height: 50.0
        }),
        Size {
            width: 50.0,
            height: 50.0
        }
    );
    assert_eq!(
        c.constrain(Size {
            width: 200.0,
            height: 5.0
        }),
        Size {
            width: 100.0,
            height: 5.0
        }
    );
    // negative + NaN sanitize to 0, then clamp up to min=0.
    assert_eq!(
        c.constrain(Size {
            width: -10.0,
            height: f32::NAN
        }),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
    // +∞ clamps to max.
    assert_eq!(
        c.constrain(Size {
            width: f32::INFINITY,
            height: 50.0
        }),
        Size {
            width: 100.0,
            height: 50.0
        }
    );
}

#[test]
fn fixture_malformed_max_below_min_contracts_to_min() {
    // max < min: result is contracted to min, not below it.
    let c = BoxConstraints {
        min: Size {
            width: 100.0,
            height: 100.0,
        },
        max: Size {
            width: 10.0,
            height: 10.0,
        },
    };
    // Any input clamps into [min, max.max(min)] == [100, 100].
    assert_eq!(
        c.constrain(Size {
            width: 5.0,
            height: 5.0
        }),
        Size {
            width: 100.0,
            height: 100.0
        }
    );
    assert_eq!(
        c.constrain(Size {
            width: 999.0,
            height: 999.0
        }),
        Size {
            width: 100.0,
            height: 100.0
        }
    );
}

#[test]
fn fixture_nan_min_does_not_panic_and_sanitizes() {
    // A raw NaN lower bound would panic f32::clamp; production sanitizes it.
    let c = BoxConstraints {
        min: Size {
            width: f32::NAN,
            height: 5.0,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    let r = c.constrain(Size {
        width: 50.0,
        height: 50.0,
    });
    assert_eq!(
        r,
        Size {
            width: 50.0,
            height: 50.0
        }
    );
}

#[test]
fn fixture_monotone_pair_exact() {
    let c = BoxConstraints {
        min: Size {
            width: 10.0,
            height: 10.0,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    let r1 = c.constrain(Size {
        width: 5.0,
        height: 50.0,
    }); // (10, 50)
    let r2 = c.constrain(Size {
        width: 200.0,
        height: 80.0,
    }); // (100, 80)
    assert_eq!(
        r1,
        Size {
            width: 10.0,
            height: 50.0
        }
    );
    assert_eq!(
        r2,
        Size {
            width: 100.0,
            height: 80.0
        }
    );
    assert!(size_le(r1, r2));
}
