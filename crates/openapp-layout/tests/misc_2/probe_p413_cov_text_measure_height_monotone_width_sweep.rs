//! P4.13 coverage probe — `measure_text` WRAP-MONOTONICITY across a WIDTH
//! SWEEP (text/measure POSITIVE-PATH correctness).
//!
//! SEAM: `openapp_layout::measure::measure_text` (measure.rs:90) ->
//! `compute_layout_with_measure` -> the measure closure resolves the reflow
//! width via `known.width.or(definite_width(available.width))` (measure.rs:141)
//! and calls the `TextMeasure` callback at that width; the result is returned
//! through `BoxConstraints::constrain`. The §6.2 contract states that "the
//! *height* comes from the reflow, so a narrow width yields a taller height".
//! This probe pins that invariant as MONOTONE across a multi-step descending
//! width vector fed as `max.width`.
//!
//! WHAT'S ALREADY COVERED (do NOT duplicate):
//!   - `probe_p413_cov_text_height_monotone_width_sequence.rs` (openapp-TEXT):
//!     asserts monotone height across a descending width vector but DIRECTLY on
//!     the shaping engine (`TextLayoutEngine::layout(..).intrinsic_size()`),
//!     NOT through the `openapp-layout::measure_text` Taffy seam.
//!   - `probe_p413_text_shaping_oracle.rs` (T3): single INF-vs-60 pair on the
//!     shaping engine, again not through `measure_text`.
//!   - `seam_d7_l4_theme_font_size_layout_reflow.rs` / the Text-widget gate:
//!     a SINGLE narrow point, not a sweep.
//!   - The in-crate `measure.rs` unit tests cover ONLY two discrete points
//!     (one narrow, one infinite) — no descending multi-step sweep, no
//!     pairwise-monotone assertion, no "at least one strict step" claim.
//!   - `probe_p413_cov_text_measure_huge_definite_width_no_wrap.rs`: a single
//!     huge-width point (Definite vs MaxContent parity), not a sweep.
//!
//! THE GAP THIS FILLS: a DESCENDING width SWEEP [400,200,100,50,25] driven
//! THROUGH the public `measure_text` API with a real reflowing callback whose
//! height grows step-wise as the queried width crosses wrap thresholds. The
//! returned `Size.height` sequence must be monotonically NON-DECREASING
//! (h[i+1] >= h[i] - eps) AND STRICTLY increase at least once as a width
//! crosses a wrap threshold. A `measure_text` seam that was correct at the two
//! discrete unit-test points yet dipped (lost height) at an intermediate width
//! — or that failed to surface the taller reflowed height as width tightens —
//! would pass every existing test and still be wrong; this probe catches it.
//!
//! POSITIVE-PATH / GREEN-IF-CORRECT: narrowing the wrap budget can only ADD
//! line breaks, never remove them, so the measured height is non-decreasing as
//! `max.width` shrinks. We assert the REAL observable (the `Size::height`
//! returned by `measure_text`), with the callback as the reflow oracle. If the
//! sequence dips, the seam dropped reflowed height at some width — a NEW
//! band-aid-immune RED witness. Do not weaken, do not fix.
//!
//! NON-VACUITY: the oracle's height is a strictly-increasing STEP function of
//! decreasing width, so a `measure_text` that ignored width (returned a
//! constant height) would FAIL the "at least one strict increase" check. The
//! sweep also gives `max.height` ample headroom (10_000) so the height clamp
//! (DEFECT A territory) cannot mask the reflow — the ONLY thing under test is
//! the width->height reflow monotonicity through the seam.

use openapp_geo::Size;
use openapp_layout::{measure_text, BoxConstraints, TextMeasure};

/// Float slack: far tighter than the oracle's 10px height steps, so a real
/// reflow dip cannot hide while sub-pixel rounding is absorbed.
const EPS: f32 = 0.25;

/// Build the reflowing oracle. It stands in for
/// `TextLayoutEngine::layout(text, style, width).intrinsic_size()`: each time
/// the queried wrap width drops past a threshold the paragraph picks up another
/// line, so the reported height is a strictly-increasing STEP function of
/// DECREASING width. `None` (max-content / single-line query) returns the
/// minimum single-line height.
///
/// Thresholds chosen so the sweep [400,200,100,50,25] lands one value in each
/// band, producing line counts 1,2,3,4,5 and heights 10,20,30,40,50.
fn reflowing_oracle() -> TextMeasure {
    const LINE_H: f32 = 10.0;
    Box::new(move |input: openapp_widget::MeasureInput| {
        let w = input.width;
        let size = {
            {
                let lines = match w {
                    None => 1.0, // max-content / single line
                    Some(width) if width >= 300.0 => 1.0,
                    Some(width) if width >= 150.0 => 2.0,
                    Some(width) if width >= 75.0 => 3.0,
                    Some(width) if width >= 40.0 => 4.0,
                    Some(_) => 5.0,
                };
                // Report the queried width as the content width (clamped by `constrain`
                // to the budget) and the line-count-driven reflowed height.
                let content_w = w.unwrap_or(400.0);
                Size {
                    width: content_w,
                    height: lines * LINE_H,
                }
            }
        };
        openapp_widget::Measured::new(size)
    })
}

/// Drive `measure_text` at one `max.width` with ample height headroom.
fn measured_height_at(max_width: f32) -> f32 {
    let constraints = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: max_width,
            // Ample height budget: the height clamp must NOT truncate the
            // reflowed height — the ONLY observable under test is reflow.
            height: 10_000.0,
        },
    };
    measure_text(constraints, reflowing_oracle()).height
}

#[test]
fn measure_text_height_is_monotone_non_decreasing_across_descending_width_sweep() {
    // DESCENDING width sweep fed as `max.width`. Each step crosses a wrap
    // threshold in the oracle, so a correct seam reports a non-decreasing —
    // and somewhere strictly increasing — height.
    let widths = [400.0_f32, 200.0, 100.0, 50.0, 25.0];

    let heights: Vec<f32> = widths.iter().map(|&w| measured_height_at(w)).collect();

    // ANCHOR (non-collapse): the widest point must report a real, positive
    // single-line height — ties the monotonicity claim to a genuine observable
    // rather than 0-vs-0.
    assert!(
        heights[0] > EPS,
        "widest width ({}) must report a positive single-line height through \
         measure_text; got {} (full heights={heights:?})",
        widths[0],
        heights[0],
    );

    // PAIRWISE MONOTONICITY (band-aid-immune): walking wider -> narrower, each
    // step's measured height must be >= the previous (wider) step's height.
    // A DIP here means `measure_text` lost reflowed height as the wrap budget
    // tightened — a NEW RED witness.
    for i in 1..widths.len() {
        let wider_h = heights[i - 1];
        let narrower_h = heights[i];
        assert!(
            narrower_h >= wider_h - EPS,
            "measure_text height is non-monotone: narrowing max.width from {} \
             to {} SHRANK the measured height ({wider_h} -> {narrower_h}). \
             full widths={widths:?} heights={heights:?}",
            widths[i - 1],
            widths[i],
        );
    }

    // AT LEAST ONE STRICT INCREASE (non-vacuity + correctness): somewhere in
    // the sweep a narrower width must produce a STRICTLY taller height —
    // proving `measure_text` actually surfaces the reflowed (taller) height as
    // the width crosses a wrap threshold, not merely holds flat. A seam that
    // ignored width (constant height) would fail HERE.
    let strict_step = (1..widths.len()).any(|i| heights[i] > heights[i - 1] + EPS);
    assert!(
        strict_step,
        "measure_text must surface at least one STRICT height increase as \
         max.width narrows across a wrap threshold; the height never grew. \
         widths={widths:?} heights={heights:?}",
    );

    // END-TO-END STRICT GROWTH: the narrowest width's measured height must be
    // strictly greater than the widest width's height — the reflow across the
    // FULL range added real height through the seam, not just at one step.
    let widest_h = heights[0];
    let narrowest_h = *heights.last().unwrap();
    assert!(
        narrowest_h > widest_h + EPS,
        "measure_text height across the full sweep must grow strictly from the \
         widest width to the narrowest: narrowest={narrowest_h} not > \
         widest={widest_h}. heights={heights:?}",
    );
}
