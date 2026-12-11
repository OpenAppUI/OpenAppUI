//! AIRTIGHT campaign — FIX-2 ERROR-PROPAGATION witnesses, part (a):
//! the CHECKED `try_compute` / `measure_text_checked` contract (worklist
//! fix_item "wire propagation"; test 14 "try_compute CONTRACT"; mutations
//! covering the validate / wrap / swallow arms). This is the unit that
//! GREENS the baseline §14.1 RED
//! `spec_red_arch-s14-error-handling::layout_error_used_in_a_result_signature`
//! by introducing the first `Result<_, LayoutError>` public signatures in
//! `openapp-layout/src`.
//!
//! CONTRACT pinned (every assertion a REAL observable — a returned `Size`
//! coordinate, an `Ok` / `Err` discriminant on a concrete `LayoutError`
//! variant, an exact `Display`-prefix substring — never a bool proxy):
//!
//!   (a1) SUCCESS PARITY — `FlexBuilder::try_compute` / `GridBuilder::
//!        try_compute` return `Ok(size)`, and that size is EXACTLY what the
//!        infallible `compute` returns for the same builder (byte-identical
//!        success geometry — the checked path does not perturb layout).
//!
//!   (a2) VALIDATED FAILURE — a non-finite constraint (flex) and an
//!        out-of-range grid cell (grid) each yield
//!        `Err(LayoutError::ConstraintViolation(_))` whose `Display`
//!        contains the expected prefix `"layout constraint violated:"`.
//!
//!   (a3) BACK-COMPAT SWALLOW — for the SAME failing input, the infallible
//!        `compute` does NOT propagate: it returns
//!        `constraints.constrain(Size::default())` (a finite size, never a
//!        panic). Pinned against the exact constrained-default value so a
//!        future change that makes `compute` panic / return garbage on the
//!        swallow path is caught.
//!
//!   (a4) measure_text_checked — `Ok(size)` parity with `measure_text` on
//!        success; a non-finite `min` constraint yields
//!        `Err(LayoutError::ConstraintViolation(_))`; `measure_text` swallows
//!        the same input to the constrained default.
//!
//! Heat 3 / U5-1 c: arms (a1)–(a3) drove `FlexBuilder` / `GridBuilder`'s
//! `try_compute`, deleted with `Renderable::layout`; (a4) stays.
//!
//! AP#18 REVERT-REPLAY: each VALIDATED-FAILURE / §14.1-greening assertion
//! was confirmed RED at HEAD (reverting FIX-2 makes `try_compute` /
//! `measure_text_checked` not exist → the file fails to compile, i.e. RED)
//! and GREEN after. The maker confirmed this by reverting the production
//! diff and observing the compile failure, then restoring.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-layout --test harden_try_compute_contract
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_layout::{
    measure_text, measure_text_checked, BoxConstraints, LayoutError, TextMeasure,
};

const EPS: f32 = 0.5;

// ─────────────────────────────────────────────────────────────────────
// (a4) measure_text_checked — Ok parity + Err on non-finite min + swallow.
// ─────────────────────────────────────────────────────────────────────

/// `measure_text_checked` returns `Ok(size)` matching the infallible
/// `measure_text` on a well-formed reflow.
#[test]
fn measure_text_checked_ok_matches_infallible() {
    let constraints = BoxConstraints {
        min: Size::default(),
        max: Size {
            width: 50.0,
            height: 1000.0,
        },
    };
    let make_measure = || -> TextMeasure {
        Box::new(move |input: openapp_widget::MeasureInput| {
            let w = input.width;
            let size = {
                match w {
                    Some(width) if width < 100.0 => Size {
                        width,
                        height: 20.0,
                    },
                    _ => Size {
                        width: 100.0,
                        height: 10.0,
                    },
                }
            };
            openapp_widget::Measured::new(size)
        })
    };
    let infallible = measure_text(constraints, make_measure());
    let checked = measure_text_checked(constraints, make_measure())
        .expect("a well-formed text measure must return Ok(size)");
    assert!(
        (checked.width - infallible.width).abs() <= EPS
            && (checked.height - infallible.height).abs() <= EPS,
        "measure_text_checked Ok {checked:?} must equal measure_text \
         {infallible:?}",
    );
    // And the §6.2 reflow invariant holds on the checked path: narrow width
    // yields the taller (20px) reflowed height.
    assert!(
        (checked.height - 20.0).abs() <= EPS,
        "checked narrow-width reflow must give the taller height 20, got {}",
        checked.height,
    );
}

/// A non-finite (`NaN`) `min.width` makes `measure_text_checked` return
/// `Err(LayoutError::ConstraintViolation(_))`.
#[test]
fn measure_text_checked_rejects_non_finite_min() {
    let bad = BoxConstraints {
        min: Size {
            width: f32::NAN,
            height: 0.0,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    let measure: TextMeasure = Box::new(move |input: openapp_widget::MeasureInput| {
        let _w = input.width;
        let size = {
            Size {
                width: 10.0,
                height: 10.0,
            }
        };
        openapp_widget::Measured::new(size)
    });
    match measure_text_checked(bad, measure) {
        Err(LayoutError::ConstraintViolation(msg)) => {
            assert!(
                msg.contains("min.width"),
                "the violation message must name min.width, got {msg:?}",
            );
        }
        other => panic!(
            "a non-finite min.width must yield Err(ConstraintViolation), got \
             {other:?}"
        ),
    }
}

/// The infallible `measure_text` SWALLOWS the same non-finite-min input to
/// the constrained default (finite, never a panic).
#[test]
fn measure_text_swallows_non_finite_min_to_constrained_default() {
    let bad = BoxConstraints {
        min: Size {
            width: f32::NAN,
            height: 0.0,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    let measure: TextMeasure = Box::new(move |input: openapp_widget::MeasureInput| {
        let _w = input.width;
        let size = {
            Size {
                width: 10.0,
                height: 10.0,
            }
        };
        openapp_widget::Measured::new(size)
    });
    let got = measure_text(bad, measure);
    assert!(
        got.width.is_finite() && got.height.is_finite(),
        "measure_text must never return a non-finite Size on the swallow \
         path, got {got:?}",
    );
    let expected = bad.constrain(Size::default());
    assert!(
        (got.width - expected.width).abs() <= EPS && (got.height - expected.height).abs() <= EPS,
        "measure_text swallow must equal constraints.constrain(default) = \
         {expected:?}, got {got:?}",
    );
}
