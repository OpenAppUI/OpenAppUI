//! P4.13 probe T2 — `measure_text` height clamp (DEFECT A, lossy clamp).
//!
//! SEAM: `openapp_layout::measure::measure_text` returns its reflowed
//! `Size` through `BoxConstraints::constrain` (measure.rs `:154`). When the
//! inbound `BoxConstraints.max.height` is SMALLER than the height the text
//! actually reflows to, `constrain` clamps the true (shaped) height DOWN to
//! `max.height`. This is the lossy-clamp half of DEFECT A: once the
//! flex-shrink crush re-feeds a too-small height as `max.height`, the
//! measure pass truncates the genuine shaped height instead of preserving
//! it, and body text collapses to 0/1/4 px.
//!
//! SHAPING IS THE ORACLE: the supplied `TextMeasure` callback IS the oracle
//! here (it stands in for `TextLayoutEngine::layout(..).intrinsic_size()`).
//! It reports a definite reflowed height of 32.0 at the queried width. The
//! `measure_text` contract (§6.2) is that the *height* comes from the
//! reflow — a narrow width yields a taller height — so the returned height
//! MUST be the shaped 32.0, NOT silently truncated below it by the
//! `max.height` budget.
//!
//! INTENDED RED: this probe is EXPECTED TO FAIL on current `main` because
//! `constrain` clamps 32.0 down to 4.0. The failure is at a genuine,
//! band-aid-immune downstream observable — the measured `Size::height`
//! returned by the public `measure_text` API — not a compile/setup error.
//! A correct fix (preserve the shaped height; don't clamp height below the
//! reflow) turns this GREEN.

use openapp_geo::Size;
use openapp_layout::{measure_text, BoxConstraints, TextMeasure};

/// The shaped (oracle) height the text reflows to, independent of the
/// caller's height budget. Larger than the `max.height` we will pass in.
const SHAPED_HEIGHT: f32 = 32.0;

/// A deliberately tight height budget — smaller than the shaped height —
/// modelling the height a flex-shrink-crushed Column re-feeds into the
/// measure pass.
const TIGHT_MAX_HEIGHT: f32 = 4.0;

#[test]
fn measure_text_preserves_shaped_height_above_tight_max_height() {
    // Oracle: regardless of the width Taffy resolves, the text shapes to a
    // single definite reflowed size of (width-ish) x SHAPED_HEIGHT. The
    // height does NOT depend on the height budget — it is the true shaped
    // height, the thing the whole pipeline must preserve.
    let measure: TextMeasure = Box::new(move |input: openapp_widget::MeasureInput| {
        let w = input.width;
        let size = {
            {
                let width = w.unwrap_or(200.0);
                Size {
                    width,
                    height: SHAPED_HEIGHT,
                }
            }
        };
        openapp_widget::Measured::new(size)
    });

    // TIGHT height budget: max.height (4.0) is far below the shaped height
    // (32.0). Width is large so there is no horizontal wrap pressure — the
    // ONLY thing under test is the height clamp.
    let constraints = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: 10_000.0,
            height: TIGHT_MAX_HEIGHT,
        },
    };

    let size = measure_text(constraints, measure);

    // BAND-AID-IMMUNE OBSERVABLE: the measured height returned by the public
    // API. It must be the shaped 32.0 — the intrinsic height must not be
    // truncated below the shaped height by the height budget.
    //
    // CURRENT (broken): 4.0 (true 32.0 clamped down to max.height).
    // CORRECT:          32.0.
    assert!(
        (size.height - SHAPED_HEIGHT).abs() < 0.01,
        "measure_text must preserve the shaped height {SHAPED_HEIGHT}, not \
         clamp it to the tight max.height {TIGHT_MAX_HEIGHT}; got {}",
        size.height
    );
}
