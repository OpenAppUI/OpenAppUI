//! AIRTIGHT campaign — FIX-4 MEASURE HARDENING (worklist fix_items 6,7,11;
//! tests 10,11,12; mutation 14,15,16,17,18,19).
//!
//! Pins the input/output finiteness + clamp contract of the ARCH §6.2
//! **Text-as-MeasureFunc** seam in `crates/openapp-layout/src/measure.rs`
//! (`measure_text` / `measure_text_checked` + their helpers
//! `available_from_max` / `sanitize`).
//!
//! ── The two asymmetries being closed ──
//!
//! 1. INPUT (the wrap budget handed to the *untrusted* `TextMeasure`
//!    callback). `available_from_max` only checked `is_finite()`, so a
//!    finite-NEGATIVE `max.width` flowed through as `Definite(neg)` and
//!    reached the callback verbatim (empirically: a `max.width = -50`
//!    produced a captured reflow width of `Some(-50.0)`). A negative wrap
//!    budget is nonsensical and a hostile callback can be fed a negative /
//!    out-of-domain width. FIX-4(1): only `max.is_finite() && max >= 0.0`
//!    becomes `Definite(max)`; a negative `max` is treated like an infinite
//!    one → `MaxContent` → the callback is asked with `None`. The doc
//!    contract on `TextMeasure` is now: the width arg is always `>= 0.0`
//!    (`Some(w)` ⇒ `w >= 0.0`).
//!
//! 2. OUTPUT (the `Size` returned to the caller). The local `sanitize`
//!    collapses `NaN`/negative → `0.0` but PRESERVED `+Inf`; the height
//!    path is floor-only (`.max(min_h)`, no ceiling, per §6.2). So a
//!    callback returning `height: +Inf` produced a returned
//!    `Size.height == +Inf` despite a finite `max.height` (empirically
//!    confirmed against the warm target), and a `+Inf` `max.width` paired
//!    with a `+Inf` callback width produced `Size.width == +Inf`. FIX-4(2):
//!    the returned `Size` is always finite — a non-finite reflowed width /
//!    height falls back to its sanitized `min` (a finite value). The §6.2
//!    floor-only / no-ceiling semantics are KEPT for FINITE values; only
//!    `+Inf` / `NaN` are rejected.
//!
//! ── By-design pins (FIX-4(3)) ──
//! The §6.2 no-ceiling invariant (a FINITE shaped height ABOVE a tight
//! `max.height` is preserved, never clamped down) is pinned as a property
//! across a width/height sweep — extending the existing
//! `probe_p413_text_measure_clamp` point witness. The unreachable taffy
//! `Err` arms (`new_leaf_with_context` / `compute_layout_with_measure`) are
//! equivalent-with-this-taffy mutants and are deliberately NOT covered.
//!
//! ── Witness doctrine (AP#15 + AP#18, BINDING) ──
//! Every assertion is on a REAL observable returned by the production
//! measure seam — the captured callback-input width, the returned
//! `Size`'s `width`/`height` coordinate, `.is_finite()` / `!is_nan()` /
//! `>= 0.0`, an exact width-bound containment, a min-floor, a
//! malformed-`max<min`-contracts-to-`min` equality, monotonicity across an
//! input sweep, a `catch_unwind` totality `Ok` — NEVER a return-flag /
//! source grep / bool proxy. Each non-finite / negative case was confirmed
//! RED-for-the-right-reason at HEAD (the captured width was `-50.0`; the
//! returned height/width was `inf`) and GREEN after the root fix; reverting
//! the fix re-REDs them. The `+Inf`-vs-`NaN` asymmetry is asserted in the
//! same suite (NaN was already collapsed; `+Inf` was not) precisely to
//! prove the `+Inf` arm is what FIX-4(2) repairs. Authored
//! un-`#[ignore]`'d.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-layout --test harden_measure_finiteness
//! ```

use std::panic::catch_unwind;
use std::sync::{Arc, Mutex};

use openapp_geo::{BoxConstraints, Size};
use openapp_layout::{measure_text, measure_text_checked, TextMeasure};

// ─────────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────────

/// The local sanitize the `measure_text` clamp mirrors
/// (`BoxConstraints::constrain`'s contract): `NaN`/negative collapse to
/// `0.0`; a finite non-negative value passes through. Used to compute the
/// expected width bound / height floor from the inbound constraints in the
/// property witnesses, so the oracle is independent of the production copy.
fn san(v: f32) -> f32 {
    if v.is_nan() || v < 0.0 {
        0.0
    } else {
        v
    }
}

/// A `TextMeasure` that records every width arg it is invoked with, into a
/// shared buffer, and returns a fixed finite `Size`. The recording is the
/// observable for the INPUT-sanitize witnesses.
fn recording(sink: Arc<Mutex<Vec<Option<f32>>>>, report: Size) -> TextMeasure {
    Box::new(move |input: openapp_widget::MeasureInput| {
        let w = input.width;
        let size = {
            {
                sink.lock().expect("measure sink poisoned").push(w);
                report
            }
        };
        openapp_widget::Measured::new(size)
    })
}

/// A `TextMeasure` that returns a caller-chosen `Size` (used to inject a
/// hostile `+Inf` / `NaN` / `-Inf` reflow result).
fn returns(report: Size) -> TextMeasure {
    Box::new(move |input: openapp_widget::MeasureInput| {
        let _w = input.width;
        let size = { report };
        openapp_widget::Measured::new(size)
    })
}

fn bc(min_w: f32, min_h: f32, max_w: f32, max_h: f32) -> BoxConstraints {
    BoxConstraints {
        min: Size {
            width: min_w,
            height: min_h,
        },
        max: Size {
            width: max_w,
            height: max_h,
        },
    }
}

// ─────────────────────────────────────────────────────────────────────────
// FIX-4(1) — INPUT SANITIZE: the wrap budget handed to the callback is
// never negative / NaN. (worklist test 10, mutation 19/18)
// ─────────────────────────────────────────────────────────────────────────

/// RED at HEAD: a finite-NEGATIVE `max.width` reached the callback as
/// `Some(-50.0)` (empirically confirmed). After FIX-4(1) `available_from_max`
/// maps `max < 0` → `MaxContent`, so the callback is asked with `None`.
///
/// OBSERVABLE: every width the callback was invoked with — never `< 0.0`,
/// never `NaN`.
#[test]
fn measure_text_never_hands_callback_a_negative_width() {
    let sink: Arc<Mutex<Vec<Option<f32>>>> = Arc::new(Mutex::new(Vec::new()));
    let m = recording(
        sink.clone(),
        Size {
            width: 100.0,
            height: 10.0,
        },
    );

    // A finite-negative wrap budget. min stays valid so the checked path
    // does not reject the call (we are exercising the available-space map,
    // not the validator).
    let _ = measure_text(bc(0.0, 0.0, -50.0, 1000.0), m);

    let widths = sink.lock().unwrap().clone();
    assert!(
        !widths.is_empty(),
        "the measure callback must have been invoked at least once"
    );
    for width in widths.into_iter().flatten() {
        assert!(
            width >= 0.0 && !width.is_nan(),
            "the callback width arg must be >= 0.0 and finite-domain; got {width}"
        );
    }
}

/// Sweep a band of NEGATIVE wrap budgets (and a NaN-min companion handled
/// by validation) — for every negative `max.width` the recorded width is
/// `>= 0.0`. A band-aid that special-cases only `-50.0` would still leak a
/// `-1.0`/`-1e30`; the sweep is band-aid-immune.
#[test]
fn measure_text_input_width_nonneg_across_negative_max_sweep() {
    for &neg in &[-0.5_f32, -1.0, -50.0, -1024.0, -1.0e30, f32::MIN] {
        let sink: Arc<Mutex<Vec<Option<f32>>>> = Arc::new(Mutex::new(Vec::new()));
        let m = recording(
            sink.clone(),
            Size {
                width: 80.0,
                height: 12.0,
            },
        );
        let _ = measure_text(bc(0.0, 0.0, neg, 500.0), m);
        let widths = sink.lock().unwrap().clone();
        for width in widths.into_iter().flatten() {
            assert!(
                width >= 0.0 && !width.is_nan(),
                "negative max.width={neg} leaked width={width} to the callback"
            );
        }
    }
}

/// A FINITE NON-NEGATIVE `max.width` is STILL passed through as the definite
/// wrap budget (the fix must not over-reject). A reasonable budget like
/// `120.0` must reach the callback as a `Some(w)` with `w <= 120.0` (taffy
/// resolves the leaf at exactly the available width). This is the
/// "don't regress the happy path" companion to the negative sweep, and kills
/// the `available_from_max` → `false` mutant (which would send EVERY width to
/// `MaxContent`/`None`).
#[test]
fn measure_text_definite_budget_still_reaches_callback() {
    let sink: Arc<Mutex<Vec<Option<f32>>>> = Arc::new(Mutex::new(Vec::new()));
    let m = recording(
        sink.clone(),
        Size {
            width: 50.0,
            height: 10.0,
        },
    );
    let _ = measure_text(bc(0.0, 0.0, 120.0, 1000.0), m);
    let widths = sink.lock().unwrap().clone();
    assert!(
        widths
            .iter()
            .any(|w| matches!(w, Some(x) if (*x - 120.0).abs() < 0.5)),
        "a finite non-negative max.width must reach the callback as a definite \
         budget; recorded widths = {widths:?}"
    );
}

/// The 0-budget contract: `max.width == 0.0` is finite AND non-negative, so
/// it is a *legitimate* definite wrap budget — the callback is asked with
/// `Some(0.0)` (NOT routed to `MaxContent`). Pins the `>= 0.0` boundary
/// (kills a `> 0.0` over-rejection mutant) and the returned width is `0.0`
/// (clamped to the zero max).
#[test]
fn measure_text_zero_budget_is_a_definite_query() {
    let sink: Arc<Mutex<Vec<Option<f32>>>> = Arc::new(Mutex::new(Vec::new()));
    let m = recording(
        sink.clone(),
        Size {
            width: 100.0,
            height: 10.0,
        },
    );
    let s = measure_text(bc(0.0, 0.0, 0.0, 1000.0), m);
    let widths = sink.lock().unwrap().clone();
    assert!(
        widths.iter().any(|w| matches!(w, Some(x) if *x == 0.0)),
        "max.width == 0.0 is a definite zero budget; the callback must be \
         asked with Some(0.0), recorded = {widths:?}"
    );
    assert!(
        s.width == 0.0 && s.width.is_finite(),
        "a zero wrap budget bounds the returned width to 0.0; got {}",
        s.width
    );
}

/// MUTATION-KILL (`available_from_max` `max >= 0.0` guard, worklist mutation
/// 19c). The DUAL of the zero-budget pin above: a finite-NEGATIVE `max.width`
/// must route the callback to the max-content query `None`, NOT to a zero wrap
/// budget `Some(0.0)`.
///
/// WHY THE EXISTING NEGATIVE TESTS MISS IT: dropping `&& max >= 0.0` turns
/// `available_from_max(-50.0)` from `MaxContent` into `Definite(-50.0)`. The
/// inner `.map(|w| if w.is_finite() && w >= 0.0 { w } else { 0.0 })` callback
/// boundary then clamps the resolved `-50.0` to `0.0`, so the callback still
/// receives a value that is `>= 0.0` — the
/// `..never_hands_callback_a_negative_width` / `..nonneg_across_negative_max_sweep`
/// witnesses (which only assert the recorded width is `>= 0.0`) STAY GREEN.
/// But the SEMANTICS flip: the mutant asks the callback with `Some(0.0)` (a
/// zero-width wrap budget = maximally-wrapped reflow) instead of `None`
/// (max-content / single-line). A reflowing callback distinguishes the two.
///
/// BAND-AID-IMMUNE OBSERVABLES (both required):
///   1. the RECORDED callback input for a negative `max.width` is exactly
///      `None` — never `Some(_)` (a band-aid that merely clamps the input to
///      `Some(0.0)` still FAILS this);
///   2. the RETURNED height is the `None`/max-content reflow result
///      (single-line), NOT the `Some(0.0)` zero-budget (fully-wrapped) result —
///      the geometry oracle, independent of the recorded-input assertion.
///
/// Confirmed RED-for-the-right-reason under mutation 19c (recorded `Some(0.0)`,
/// returned height = the wrapped 99.0) and GREEN on the unmutated guard
/// (recorded `None`, returned height = the single-line 10.0); reverting the
/// `>= 0.0` guard re-REDs it.
#[test]
fn measure_text_negative_max_routes_callback_to_none_not_zero_budget() {
    let sink: Arc<Mutex<Vec<Option<f32>>>> = Arc::new(Mutex::new(Vec::new()));
    let sink2 = sink.clone();
    // Reflowing oracle that DISTINGUISHES the three regimes:
    //   - None         -> max-content single line (height 10)
    //   - Some(0.0)..1  -> zero/tiny wrap budget = maximally wrapped (height 99)
    //   - Some(w>=1)    -> ordinary definite budget (height 30)
    // The height is the geometry oracle for which branch the seam took.
    let m: TextMeasure = Box::new(move |input: openapp_widget::MeasureInput| {
        let w = input.width;
        let size = {
            {
                sink2.lock().expect("measure sink poisoned").push(w);
                match w {
                    None => Size {
                        width: 100.0,
                        height: 10.0,
                    },
                    Some(x) if x < 1.0 => Size {
                        width: x.max(0.0),
                        height: 99.0,
                    },
                    Some(x) => Size {
                        width: x.min(100.0),
                        height: 30.0,
                    },
                }
            }
        };
        openapp_widget::Measured::new(size)
    });

    let s = measure_text(bc(0.0, 0.0, -50.0, 1000.0), m);

    let recorded = sink.lock().unwrap().clone();
    assert!(
        !recorded.is_empty(),
        "the measure callback must have been invoked at least once"
    );
    // OBSERVABLE 1 — the negative budget routes to the max-content query.
    assert!(
        recorded.iter().all(|w| w.is_none()),
        "a finite-negative max.width must route the callback to the max-content \
         query None (no wrap budget), never a Some(_) zero/negative budget; \
         recorded callback inputs = {recorded:?}"
    );
    // OBSERVABLE 2 — the returned geometry is the max-content (single-line)
    // reflow (height 10), NOT the zero-budget full-wrap reflow (height 99).
    assert!(
        (s.height - 10.0).abs() < 1e-3,
        "a negative max.width must yield the max-content (single-line) reflow \
         height 10.0, not the zero-budget fully-wrapped height 99.0; got {}",
        s.height
    );
}

// ─────────────────────────────────────────────────────────────────────────
// FIX-4(2) — OUTPUT FINITENESS: the returned Size is always finite even when
// the untrusted callback returns +Inf / NaN / -Inf. (worklist test 11,
// mutation 14)
// ─────────────────────────────────────────────────────────────────────────

/// RED at HEAD: a callback returning `height: +Inf` under a finite
/// `max:{200,50}` produced a returned `Size.height == +Inf` (the floor-only
/// `.max(min_h)` preserved `+Inf`). After FIX-4(2) the non-finite height
/// collapses to a finite fallback (the sanitized `min.height`).
#[test]
fn measure_text_returns_finite_height_when_callback_height_is_inf() {
    let m = returns(Size {
        width: 100.0,
        height: f32::INFINITY,
    });
    let s = measure_text(bc(0.0, 0.0, 200.0, 50.0), m);
    assert!(
        s.height.is_finite(),
        "a +Inf callback height must not leak; got height = {}",
        s.height
    );
    assert!(s.height >= 0.0 && !s.height.is_nan());
}

/// RED at HEAD: a callback returning `width: +Inf` under an infinite
/// `max:{+Inf,+Inf}` produced a returned `Size.width == +Inf` (no ceiling
/// because `max.width` is infinite, and `sanitize` preserved `+Inf`). After
/// FIX-4(2) the returned width is finite.
#[test]
fn measure_text_returns_finite_width_when_callback_width_is_inf() {
    let m = returns(Size {
        width: f32::INFINITY,
        height: 10.0,
    });
    let s = measure_text(bc(0.0, 0.0, f32::INFINITY, f32::INFINITY), m);
    assert!(
        s.width.is_finite(),
        "a +Inf callback width must not leak under an infinite max.width; \
         got width = {}",
        s.width
    );
    assert!(s.width >= 0.0 && !s.width.is_nan());
}

/// The `+Inf` / `NaN` / `-Inf` asymmetry, swept across both axes: for EVERY
/// non-finite reflow result the returned `Size` is finite + non-negative.
/// `NaN` and `-Inf` were ALREADY collapsed to `0.0` by the old `sanitize`
/// (the `is_nan() || v < 0.0` arm — `-Inf < 0.0` is true); `+Inf` was the
/// only leak. Asserting all three together proves it is specifically the
/// `+Inf` arm FIX-4(2) closes, and is a band-aid-immune property.
#[test]
fn measure_text_output_finite_across_nonfinite_callback_sweep() {
    let bads = [f32::INFINITY, f32::NEG_INFINITY, f32::NAN];
    // Both a finite and an infinite max on each axis, so neither the ceiling
    // (finite max) nor the no-ceiling (infinite max) path can leak.
    let maxes = [
        (200.0_f32, 50.0_f32),
        (f32::INFINITY, f32::INFINITY),
        (0.0, 0.0),
    ];
    for &bw in &bads {
        for &bh in &bads {
            for &(mw, mh) in &maxes {
                let m = returns(Size {
                    width: bw,
                    height: bh,
                });
                let s = measure_text(bc(0.0, 0.0, mw, mh), m);
                assert!(
                    s.width.is_finite() && !s.width.is_nan() && s.width >= 0.0,
                    "non-finite callback (w={bw}, h={bh}) under max=({mw},{mh}) \
                     leaked width {}",
                    s.width
                );
                assert!(
                    s.height.is_finite() && !s.height.is_nan() && s.height >= 0.0,
                    "non-finite callback (w={bw}, h={bh}) under max=({mw},{mh}) \
                     leaked height {}",
                    s.height
                );
            }
        }
    }
}

/// The checked twin (`measure_text_checked`) shares the same output-clamp,
/// so it must ALSO return a finite `Size` on a `+Inf` callback — it returns
/// `Ok` (an infinite `max` is a legal "no wrap budget" query, NOT a
/// constraint violation), and the `Ok` payload is finite.
#[test]
fn measure_text_checked_ok_payload_is_finite_on_inf_callback() {
    let m = returns(Size {
        width: f32::INFINITY,
        height: f32::INFINITY,
    });
    let r = measure_text_checked(bc(0.0, 0.0, f32::INFINITY, f32::INFINITY), m);
    let s = r.expect("an infinite max is a legal max-content query, not a violation");
    assert!(
        s.width.is_finite() && s.height.is_finite(),
        "checked measure Ok payload must be finite; got {s:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// FIX-4 — WIDTH-BOUND + HEIGHT-FLOOR + max<min CONTRACTION. (worklist test
// 12, mutation 15/16/17)
// ─────────────────────────────────────────────────────────────────────────

/// PROPERTY: for a sweep of FINITE constraints and a (possibly oversized)
/// finite callback result, the returned `width` is always within
/// `[san(min.width), san(max.width).max(san(min.width))]` and the returned
/// `height` is always `>= san(min.height)` (the §6.2 floor). A non-zero
/// `min.height` drives the floor. This kills:
///   - dropping the upper width clamp (mutation 16),
///   - dropping `.max(min_w)` on the width bound (mutation 15),
///   - turning the height `.max(min_h)` into identity = DEFECT-A regression
///     (mutation 17).
#[test]
fn measure_text_width_bounded_height_floored_property() {
    let mins = [0.0_f32, 7.0, 40.0];
    let maxes = [0.0_f32, 10.0, 120.0, 1000.0];
    // Callback reports a large finite size, so the width upper bound and the
    // height floor are both genuinely exercised (the raw reflow exceeds some
    // maxes and falls below some min heights).
    for &min_w in &mins {
        for &min_h in &mins {
            for &max_w in &maxes {
                for &max_h in &maxes {
                    let report = Size {
                        width: 500.0,
                        height: 2.0, // below several min_h → proves the floor
                    };
                    let m = returns(report);
                    let s = measure_text(bc(min_w, min_h, max_w, max_h), m);

                    let lo_w = san(min_w);
                    let hi_w = san(max_w).max(lo_w);
                    assert!(
                        s.width >= lo_w - 1e-3 && s.width <= hi_w + 1e-3,
                        "width {} out of [{lo_w},{hi_w}] for \
                         min=({min_w},{min_h}) max=({max_w},{max_h})",
                        s.width
                    );
                    assert!(
                        s.height >= san(min_h) - 1e-3,
                        "height {} below floor {} for \
                         min=({min_w},{min_h}) max=({max_w},{max_h})",
                        s.height,
                        san(min_h)
                    );
                    assert!(
                        s.width.is_finite() && s.height.is_finite(),
                        "finite constraints must yield a finite Size; got {s:?}"
                    );
                }
            }
        }
    }
}

/// A malformed `max < min` never panics (the `.max(min_w)` floor on the
/// upper bound is what makes `f32::clamp` safe — kills the "drop `.max(min_w)`"
/// mutant, which would panic `clamp(min > max)`).
///
/// The two axes behave DIFFERENTLY by §6.2 design, and the witness pins both:
///   - WIDTH is genuinely BOUNDED — the upper bound floors at `min_w`, so a
///     shaped width of 500 under `min=60, max=10` contracts to `60`
///     (`clamp(500, 60, max(10,60)=60) = 60`), NOT to the smaller `max=10`.
///   - HEIGHT is FLOOR-ONLY (no ceiling) — a shaped height ABOVE `min` is
///     preserved (the §6.2 invariant), and a shaped height BELOW `min` is
///     raised to `min`. The malformed `max.height < min.height` is irrelevant
///     to the height (it is never a ceiling). A small shaped height (`3.0`)
///     under `min.height=80` floors to `80`.
#[test]
fn measure_text_malformed_max_below_min_contracts_to_min() {
    // max strictly below min on both axes; shaped width oversized (proves the
    // width upper-bound floor) and shaped height undersized (proves the height
    // min-floor, the only height bound).
    let s = measure_text(
        bc(60.0, 80.0, 10.0, 4.0),
        returns(Size {
            width: 500.0,
            height: 3.0,
        }),
    );
    assert!(
        (s.width - 60.0).abs() < 1e-3,
        "max.width < min.width must contract the bounded width to min.width=60.0 \
         (the upper bound floors at min), not to the smaller max=10; got {}",
        s.width
    );
    assert!(
        (s.height - 80.0).abs() < 1e-3,
        "a shaped height (3.0) below min.height must floor to min.height=80.0 \
         (height is floor-only, max.height is never a ceiling); got {}",
        s.height
    );
}

// ─────────────────────────────────────────────────────────────────────────
// FIX-4(3) BY-DESIGN PIN — the §6.2 no-ceiling invariant as a PROPERTY
// (extends probe_p413_text_measure_clamp). (worklist test 12 / mutation 17
// reverse direction)
// ─────────────────────────────────────────────────────────────────────────

/// PROPERTY: a FINITE shaped height ABOVE a tight `max.height` is PRESERVED
/// (never clamped down to `max.height`) — the §6.2 no-ceiling contract,
/// across a width/height sweep. This is the reverse direction of the height
/// mutant: adding a `.min(max_h)` ceiling would re-introduce the
/// §6.2-forbidden clamp and RED this. The shaped height is the oracle
/// (independent of the height budget).
#[test]
fn measure_text_no_ceiling_on_finite_shaped_height_property() {
    let shaped_h = 64.0_f32;
    for &max_h in &[0.0_f32, 1.0, 4.0, 32.0, 63.0] {
        for &max_w in &[10.0_f32, 200.0, 10_000.0] {
            // Oracle: text shapes to a definite finite height of 64.0,
            // regardless of the queried width / height budget.
            let m = returns(Size {
                width: 50.0,
                height: shaped_h,
            });
            let s = measure_text(bc(0.0, 0.0, max_w, max_h), m);
            assert!(
                (s.height - shaped_h).abs() < 1e-3,
                "the FINITE shaped height {shaped_h} must be preserved above \
                 the tight max.height {max_h} (no §6.2 ceiling); got {}",
                s.height
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// TOTALITY — measure_text never panics across a hostile input × output
// matrix (the never-panic / always-finite contract). catch_unwind Ok.
// ─────────────────────────────────────────────────────────────────────────

/// The total-call contract: across a hostile cartesian product of inbound
/// constraints (incl. negative / NaN / +Inf / -Inf on every field) and
/// hostile callback results, `measure_text` NEVER panics and ALWAYS returns
/// a finite, non-negative `Size`. `catch_unwind` Ok is the totality
/// observable; the finiteness is re-asserted inside. (No stack-overflow
/// case here — `measure_text` has no recursion, so `catch_unwind` is sound.)
#[test]
fn measure_text_totality_never_panics_always_finite() {
    let edges = [
        0.0_f32,
        1.0,
        -1.0,
        -50.0,
        4.0,
        500.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ];
    let bad_reports = [
        Size {
            width: 50.0,
            height: 50.0,
        },
        Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
        Size {
            width: f32::NAN,
            height: f32::NAN,
        },
        Size {
            width: f32::NEG_INFINITY,
            height: -10.0,
        },
    ];

    // Keep the matrix tractable but adversarial: sweep max on both axes
    // fully, hold a representative set of mins, sweep all bad reports.
    let mins = [0.0_f32, 8.0, f32::NAN, f32::INFINITY, -3.0];
    for &min_w in &mins {
        for &min_h in &mins {
            for &max_w in &edges {
                for &max_h in &edges {
                    for &report in &bad_reports {
                        let c = bc(min_w, min_h, max_w, max_h);
                        let res = catch_unwind(|| measure_text(c, returns(report)));
                        let s = res.unwrap_or_else(|_| {
                            panic!(
                                "measure_text PANICKED for min=({min_w},{min_h}) \
                                 max=({max_w},{max_h}) report={report:?}"
                            )
                        });
                        assert!(
                            s.width.is_finite() && !s.width.is_nan() && s.width >= 0.0,
                            "non-finite width {} for min=({min_w},{min_h}) \
                             max=({max_w},{max_h}) report={report:?}",
                            s.width
                        );
                        assert!(
                            s.height.is_finite() && !s.height.is_nan() && s.height >= 0.0,
                            "non-finite height {} for min=({min_w},{min_h}) \
                             max=({max_w},{max_h}) report={report:?}",
                            s.height
                        );
                    }
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// HAPPY-PATH REGRESSION GUARD — the reflow seam still works for ordinary,
// finite inputs (kills over-eager `available_from_max → MaxContent` mutants
// and the monotone-width-sweep mutation 18).
// ─────────────────────────────────────────────────────────────────────────

/// A reflow callback whose height GROWS as the queried width SHRINKS (the
/// real wrap shape). Across a DECREASING finite width sweep the returned
/// height is monotonically NON-DECREASING — proving the definite budget
/// actually reaches the callback (mutation 18: dropping `known.width` or
/// `definite_width` would break the per-width resolution). The widths are
/// all finite + non-negative, so FIX-4(1) does not route them to None.
#[test]
fn measure_text_height_monotone_under_narrowing_width() {
    let reflow = |w: Option<f32>| -> Size {
        // ceil(content / width) lines of 16px; content = 400px-worth.
        let width = w.unwrap_or(400.0).max(1.0);
        let lines = (400.0_f32 / width).ceil().max(1.0);
        Size {
            width: width.min(400.0),
            height: lines * 16.0,
        }
    };

    let widths = [400.0_f32, 200.0, 100.0, 50.0, 25.0];
    let mut last_h = f32::NEG_INFINITY;
    for &w in &widths {
        let m: TextMeasure =
            Box::new(move |input| openapp_widget::Measured::new(reflow(input.width)));
        let s = measure_text(bc(0.0, 0.0, w, f32::INFINITY), m);
        assert!(
            s.height + 1e-3 >= last_h,
            "height must be non-decreasing as width narrows: at width {w} \
             height {} < previous {last_h}",
            s.height
        );
        assert!(s.height.is_finite() && s.width.is_finite());
        last_h = s.height;
    }
    assert!(
        last_h > 16.0,
        "the narrowest width must have wrapped to >1 line; got {last_h}"
    );
}
