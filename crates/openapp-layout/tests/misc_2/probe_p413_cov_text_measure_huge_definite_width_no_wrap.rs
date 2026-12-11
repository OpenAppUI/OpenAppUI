//! P4.13 coverage probe — `measure_text` Definite-huge-width branch parity
//! (text/measure POSITIVE-PATH correctness).
//!
//! SEAM: `openapp_layout::measure::measure_text` (measure.rs:90) feeds the
//! inbound `BoxConstraints.max.width` through `available_from_max`
//! (measure.rs:189). That helper takes TWO DIFFERENT BRANCHES:
//!   - `max.width.is_finite()`  -> `AvailableSpace::Definite(w)`
//!   - otherwise (`f32::INFINITY`) -> `AvailableSpace::MaxContent`
//! The measure closure then resolves the reflow width via
//! `known.width.or(definite_width(available.width))` (measure.rs:141):
//! `Definite(w)` yields `Some(w)`, `MaxContent` yields `None`.
//!
//! WHAT'S ALREADY COVERED (do NOT duplicate): the in-crate `measure.rs`
//! unit tests cover ONLY (a) the INFINITY-max / `MaxContent` path
//! (`...single_line_at_infinite_width`) and (b) a NARROW `Definite` path
//! that intentionally forces a wrap (`...reflowed_height_under_narrow_width`).
//! The T2 probe (`probe_p413_text_measure_clamp.rs`) uses a wide width too,
//! but its callback NEVER reflows on width (constant height) and it asserts
//! the height-clamp under a tight `max.height` — it does not exercise the
//! wrap decision and does not pin the two-branch parity.
//!
//! THE GAP THIS FILLS: a FINITE-BUT-HUGE `Definite` width (the
//! `available_from_max` Definite branch with a WIDE budget). With a real
//! reflowing callback (one 10px line when the queried width >= 100, else two
//! 20px lines), a 10_000px definite budget must NOT force a wrap — it must
//! return the single-line size, EXACTLY as the `INFINITY`/`MaxContent` path
//! does, even though the two go through different `available_from_max`
//! branches. This pins the auto/unconstrained-via-huge-finite-width contract
//! that "a wide definite width returns the max-content (single-line) size".
//!
//! POSITIVE-PATH / GREEN-IF-CORRECT: this is normal, correct behavior — a
//! huge available width should let the text stay on one line. If it instead
//! comes back two-line (height 20.0), the wide-definite-width path is wrongly
//! wrapping, which would be a NEW band-aid-immune RED witness. The observable
//! is the `Size::height` returned by the public `measure_text` API.

use openapp_geo::Size;
use openapp_layout::{measure_text, BoxConstraints, TextMeasure};

/// The single-line (max-content) height the oracle reports when the queried
/// width is generous (>= 100). This is what BOTH the huge-finite-`Definite`
/// path and the `INFINITY`/`MaxContent` path must return.
const SINGLE_LINE_HEIGHT: f32 = 10.0;

/// The wrapped (two-line) height the oracle reports ONLY when squeezed below
/// 100px. A correct huge-width measure must NEVER surface this.
const WRAPPED_HEIGHT: f32 = 20.0;

/// Build the reflowing oracle callback. It stands in for
/// `TextLayoutEngine::layout(text, style, width).intrinsic_size()`: a width
/// >= 100 fits on one 10px line; anything narrower wraps to two 20px lines.
/// `None` (max-content / single-line query) also returns the single-line
/// size — that is what makes the two branches comparable.
fn reflowing_oracle() -> TextMeasure {
    Box::new(move |input: openapp_widget::MeasureInput| {
        let w = input.width;
        let size = {
            match w {
                Some(width) if width < 100.0 => Size {
                    width,
                    height: WRAPPED_HEIGHT,
                },
                // width >= 100  OR  None (max-content) -> single line.
                Some(width) => Size {
                    width: width.min(100.0),
                    height: SINGLE_LINE_HEIGHT,
                },
                None => Size {
                    width: 100.0,
                    height: SINGLE_LINE_HEIGHT,
                },
            }
        };
        openapp_widget::Measured::new(size)
    })
}

#[test]
fn measure_text_huge_definite_width_returns_single_line_and_matches_infinity() {
    // BRANCH 1 — huge but FINITE max.width -> `available_from_max` ==
    // Definite(10_000). definite_width(..) == Some(10_000) >= 100, so the
    // oracle must report the single-line height. A wide definite budget must
    // NOT force a wrap.
    let huge_finite = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: 10_000.0,
            height: 10_000.0,
        },
    };
    let size_definite = measure_text(huge_finite, reflowing_oracle());

    // BRANCH 2 — INFINITY max.width -> `available_from_max` == MaxContent.
    // definite_width(MaxContent) == None, so the oracle's `None` arm runs,
    // also single-line. This is the path the in-crate unit test already
    // covers; we recompute it HERE only to pin PARITY against branch 1.
    let infinite = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    };
    let size_maxcontent = measure_text(infinite, reflowing_oracle());

    // OBSERVABLE 1 (band-aid-immune): the huge-finite-Definite path returns
    // the single-line height. If it wrongly returned WRAPPED_HEIGHT (20.0),
    // the wide definite budget forced a spurious wrap -> NEW RED witness.
    assert!(
        (size_definite.height - SINGLE_LINE_HEIGHT).abs() < 0.01,
        "huge FINITE max.width (Definite branch) must return the single-line \
         height {SINGLE_LINE_HEIGHT} (no wrap), got {} (WRAPPED_HEIGHT is {WRAPPED_HEIGHT})",
        size_definite.height,
    );

    // OBSERVABLE 2 (band-aid-immune): the width is honored as a budget but
    // the text did not stretch to fill 10_000 — the oracle reported its
    // single-line content width (clamped to 100), and `constrain` only caps
    // the width at max (10_000). It must be a real content width, not the
    // full 10_000 budget, proving the result is the measured content size.
    assert!(
        size_definite.width <= 10_000.0 + 0.01,
        "measured width must honor the max.width budget, got {}",
        size_definite.width,
    );
    assert!(
        size_definite.width < 1_000.0,
        "measured width must be the single-line CONTENT width (~100), not the \
         full 10_000 budget, got {}",
        size_definite.width,
    );

    // OBSERVABLE 3 (the parity pin — the core of this probe): the two
    // DIFFERENT `available_from_max` branches (Definite vs MaxContent) must
    // AGREE on the single-line height. A divergence here means the
    // huge-finite-width path no longer matches the canonical unconstrained
    // (max-content) result.
    assert!(
        (size_definite.height - size_maxcontent.height).abs() < 0.01,
        "Definite-huge-width branch (height {}) must AGREE with the \
         MaxContent/INFINITY branch (height {}) — both are single-line",
        size_definite.height,
        size_maxcontent.height,
    );
}
