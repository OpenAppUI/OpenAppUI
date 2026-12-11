//! P4.13 COVERAGE PROBE [text/measure] — `Text::layout` DETERMINISM
//! through the REAL Text widget + Skia engine.
//!
//! # Seam under test
//!
//! `crates/openapp-widgets/src/text.rs:525` `Text::layout` builds a
//! *fresh* `TextLayoutEngine` inside the measure closure on EVERY call
//! (text.rs:550-554):
//!
//! ```ignore
//! let measure: TextMeasure = Box::new(move |width: Option<f32>| {
//!     let engine = TextLayoutEngine::new();        // <-- fresh per call
//!     let paragraph = engine.layout(&content, &style, width.unwrap_or(f32::INFINITY));
//!     paragraph.intrinsic_size()
//! });
//! ctx.measure_text(c, measure)
//! ```
//!
//! Because the engine is reconstructed each call (new Skia
//! `FontCollection` / `ParagraphBuilder` state under the hood), it is NOT
//! self-evident that two identical `Text::layout` invocations return a
//! bit-identical `Size`. A correct measure path MUST be reproducible:
//! identical `(Text, LayoutCtx theme+scale, BoxConstraints)` → identical
//! `Size`, with EXACTLY equal width AND height — no float drift, no
//! per-instance engine state leaking into the result.
//!
//! # What this probe asserts (meaningful, band-aid-immune)
//!
//! For the SAME `Text` widget, driven through a `LayoutCtx` with the SAME
//! theme + scale, at the SAME `BoxConstraints`, `widget.layout(...)`
//! called TWICE returns `Size`s whose width and height are EXACTLY equal
//! (`==` on `f32`, not an epsilon band — determinism means bit-identical,
//! and a regression that introduced any drift would change at least one
//! bit and FAIL).
//!
//! Two constraint regimes are exercised, so the pin covers both branches
//! of the measure callback's `width.unwrap_or(f32::INFINITY)`:
//!   * NARROW width → Taffy resolves a definite `Some(w)` → wrapping path.
//!   * WIDE width   → single-line path (the wide branch the layout takes
//!     when the text fits without wrapping).
//!
//! This is NOT vacuous: it would FAIL if `Text::layout` ever became
//! non-reproducible (e.g. a future change that cached mutable engine
//! state, seeded shaping with a clock/RNG, or let the per-call fresh
//! engine pick a different fallback face on the second pass).
//!
//! # Dedup
//!
//! `text_static.rs` only checks a SINGLE `layout` call is non-zero.
//! `seam_gate_5` calls `layout` ONCE (reflow height). The other P4.13
//! text probes assert weight-width divergence and reactive-remeasure —
//! none assert REPEATED-CALL determinism on the real `Text::layout`
//! measure path. This case is unique.
//!
//! # Font-availability guard (NOT a skip of the canonical assertion)
//!
//! Determinism is only a meaningful pin when the host font collection
//! yields a non-degenerate size (non-zero advances). On a CI host with no
//! system fonts the engine can yield a zero-size paragraph; equality of
//! two zeros is trivially true and would not witness reproducible
//! shaping. We guard exactly like `seam_gate_5` /
//! `text_layout_engine.rs:60-65`: if the measured size is degenerate
//! (both dims zero), return early with an explanatory message. On a
//! normal host the equality assertions run.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::Color;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Font size shared by both constraint regimes.
const FONT_SIZE: f32 = 14.0;

/// Opaque black — pinned so the widget's color channel is deterministic
/// regardless of theme cascade (mirrors `seam_gate_5`'s `.color(BLACK)`).
const BLACK: Color = Color::rgb(0, 0, 0);

/// Several short words: fits on one line at WIDE width, wraps at NARROW
/// width. Mirrors the wrapping fixture in `seam_gate_5` /
/// `text_layout_engine.rs`.
const TEXT: &str = "aaa bbb ccc ddd eee fff ggg hhh iii jjj";

/// Narrow width — forces the definite-width (`Some(w)`) wrapping branch.
const NARROW_WIDTH: f32 = 50.0;

/// Wide width — single-line branch (text fits without wrapping).
const WIDE_WIDTH: f32 = 10_000.0;

/// Drive `Text::layout` twice with identical inputs at one constraint and
/// return the two measured sizes. A fresh `LayoutCtx` (fresh `TaffyTree`)
/// is built per call so the only shared state is the immutable `Text`
/// widget + theme — exactly the production scenario where two layout
/// passes (e.g. two frames) re-measure the same widget.
fn measure_twice(max_width: f32) -> (Size, Size) {
    let widget = || text(TEXT).font_size(FONT_SIZE).color(BLACK);
    let constraints = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: max_width,
            // Generous height so the height clamp is a no-op — the only
            // thing that can move the reported size is the shaping itself.
            height: 10_000.0,
        },
    };

    let first = { openapp_widgets_testkit::Solve::new(constraints).size(widget) };
    let second = { openapp_widgets_testkit::Solve::new(constraints).size(widget) };
    (first, second)
}

/// Assert two `Size`s are bit-identical in width AND height, with a
/// descriptive failure message naming the regime + the per-call fresh
/// engine as the determinism risk.
fn assert_identical(regime: &str, max_width: f32, first: Size, second: Size) {
    assert_eq!(
        first.width,
        second.width,
        "P4.13 cov text-layout-determinism ({regime}, max.width={max_width}): \
         two identical Text::layout calls returned DIFFERENT widths \
         (first={fw}, second={sw}). The measure closure builds a fresh \
         TextLayoutEngine::new() per call (text.rs:551); a deterministic \
         measure path must return a bit-identical Size — this drift means \
         per-call engine state leaked into the result.",
        fw = first.width,
        sw = second.width,
    );
    assert_eq!(
        first.height,
        second.height,
        "P4.13 cov text-layout-determinism ({regime}, max.width={max_width}): \
         two identical Text::layout calls returned DIFFERENT heights \
         (first={fh}, second={sh}). The measure closure builds a fresh \
         TextLayoutEngine::new() per call (text.rs:551); a deterministic \
         measure path must return a bit-identical Size — this drift means \
         per-call engine state leaked into the result.",
        fh = first.height,
        sh = second.height,
    );
}

/// Determinism on the NARROW (definite-width / wrapping) branch.
#[test]
fn text_layout_is_deterministic_under_narrow_wrapping_width() {
    on_main(|| {
        let (first, second) = measure_twice(NARROW_WIDTH);

        // Font-availability guard: a degenerate (all-zero) size means the
        // host yielded no glyph advances — equality of two zeros is
        // trivially true and witnesses nothing. Skip with a message.
        if first.width <= 0.0 && first.height <= 0.0 {
            eprintln!(
                "P4.13 cov text-layout-determinism (narrow) inconclusive on this host: \
                 degenerate measured size {first:?} (no glyph advances). Re-run on a \
                 host with system fonts."
            );
            return;
        }

        assert_identical("narrow/wrapping", NARROW_WIDTH, first, second);
    });
}

/// Determinism on the WIDE (single-line) branch.
#[test]
fn text_layout_is_deterministic_under_wide_single_line_width() {
    on_main(|| {
        let (first, second) = measure_twice(WIDE_WIDTH);

        if first.width <= 0.0 && first.height <= 0.0 {
            eprintln!(
                "P4.13 cov text-layout-determinism (wide) inconclusive on this host: \
                 degenerate measured size {first:?} (no glyph advances). Re-run on a \
                 host with system fonts."
            );
            return;
        }

        assert_identical("wide/single-line", WIDE_WIDTH, first, second);

        // Cross-regime sanity: the wide single-line width must be strictly
        // GREATER than the narrow wrapping width (the wrapped text occupies
        // less horizontal extent). This guards against a degenerate world
        // where both regimes collapse to the same constant, which would make
        // the per-regime determinism pins pass vacuously. Only runs when
        // both regimes are non-degenerate on this host.
        let (narrow_first, _) = measure_twice(NARROW_WIDTH);
        if narrow_first.width > 0.0 || narrow_first.height > 0.0 {
            assert!(
                first.width > narrow_first.width,
                "P4.13 cov text-layout-determinism cross-regime: wide single-line width \
                 ({wide}) must exceed narrow wrapping width ({narrow}); if equal, the two \
                 constraint branches collapsed and the determinism pins risk being vacuous.",
                wide = first.width,
                narrow = narrow_first.width,
            );
        }
    });
}
