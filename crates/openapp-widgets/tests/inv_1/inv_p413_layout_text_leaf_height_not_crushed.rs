//! Phase 4.13 invariant **L-INV10 — text_leaf_height_not_crushed**.
//!
//! AP#15-style executable witness — the LAYOUT-side text law. Over RANDOM
//! `Text` leaves laid out through the production `Runtime::layout` inside a
//! container that has AMPLE vertical room, a `Text` leaf's RESERVED bounds
//! height (read via the canonical `bounds_for_test_support().get(id)` seam)
//! is ALWAYS at least the height its content actually needs at the width it
//! was measured at — i.e. it accounts for the real multi-line height (hard
//! newlines AND soft wrapping) and is never collapsed below it.
//!
//! # The oracle (font-robust, not a magic constant)
//!
//! The lower bound is computed from the `openapp-text` shaping engine, not a
//! hard-coded pixel constant, so it tracks the host font's real metrics:
//!
//! ```text
//!   oracle_height = engine.layout(content, plain(font_size), measure_width)
//!                         .line_count()
//!                 * single_line_height(font_size)
//! ```
//!
//! where `measure_width` is the width the Column made available to the Text
//! during MEASUREMENT (= the viewport content width). The Text widget's
//! `Renderable::layout` shapes at exactly that Taffy-resolved width via
//! `engine.layout(content, plain(font_size), width).intrinsic_size()`, so
//! the oracle is computed against the SAME width the widget saw — a faithful
//! `line_count × line_height` floor on the stored height. The assertion is:
//!
//! ```text
//!   bounds.height >= oracle_height - EPS
//! ```
//!
//! A second, INDEPENDENT cross-check asserts `bounds.height >=
//! engine_intrinsic_height - EPS` (the exact reflowed height the measure
//! pass consumes), so a crush is caught by BOTH the line-count product and
//! the direct engine height.
//!
//! ## Why the measure width, NOT the final `bounds.width`
//!
//! A `Column` with `AlignItems::Start` shrinks the child's FINAL rect width
//! down to its content width — so the leaf's `bounds.width` UNDER-states the
//! width the widget actually shaped at. Re-shaping the oracle at that
//! shrunk width would FORCE a wrap that never occurred in the real layout
//! (over-counting line_count). The faithful oracle therefore uses the
//! measure width (viewport content width), confirmed by a direct
//! engine-vs-widget height-equality measurement during authoring.
//!
//! ## Why ample vertical room (no false RED on legitimate clamping)
//!
//! If the viewport HEIGHT is starved, the Column legitimately space-clamps
//! the Text's reserved height below its content height — the SAME legitimate
//! overflow the L-INV2 fits-sizing caveat carves out (an over-stuffed
//! container is not a crush BUG). A starved-height viewport would RED on
//! correct production behaviour — a FALSE witness. So this invariant drives
//! multi-line purely via WIDTH (hard newlines / narrow width) inside a
//! viewport whose HEIGHT comfortably exceeds the content's multi-line height,
//! isolating the TRUE law: "given room, a multi-line Text reserves its full
//! multi-line height — never collapsed to a single line by the width-aware
//! reflow."
//!
//! # Non-vacuity (rejects single-line / collapsed cases)
//!
//! Each case asserts: exactly ONE Text leaf; the content laid out to `>= 2`
//! lines at its measure width (the multi-line path is genuinely exercised —
//! a single-line oracle is a trivial floor); and the oracle height is
//! strictly `> single_line_height` (a positive multi-line reservation).
//!
//! # Seam
//!
//! Height via `bounds_for_test_support().get(text_id)` (NEVER
//! `bounds_snapshot_for_test`, Defect E); the Text id from the
//! `Widget::children` walk by `type_name == "Text"`.
//!
//! # Expected
//!
//! GREEN on `phase4.13` (Defect A `flex_shrink = 0` + the `measure.rs`
//! height-ceiling removal + the width-aware `measure_text` reflow). A
//! collapsed Text reservation IN A ROOMY VIEWPORT is an HONEST WITNESS of a
//! real crush gap — land un-`#[ignore]`'d; do NOT weaken, do NOT edit
//! production to chase it. skia-gated; a font-less host (line_count `<= 1`
//! for a multi-newline string) ⇒ the non-vacuity guard fails loudly rather
//! than passing a degenerate single-line oracle.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{lay_out_one_text, on_main, TextLeafSnapshot, FONT_SIZE_MAX, FONT_SIZE_MIN};

use openapp_geo::Size;
use proptest::prelude::*;

/// Height tolerance (logical px). Skia's `apply_rounding_hack` rounds each
/// line's height UP to an integer pixel; comparing the stored height against
/// the `line_count × single_line_height` product can leave a sub-pixel slack
/// per line. We give a small per-comparison tolerance; a real crush collapses
/// the reservation by a full line-height or more, far above this.
const EPS: f32 = 2.0;

/// A viewport HEIGHT generous enough that no content here is ever vertically
/// space-clamped (the tallest oracle is ~5 lines × 22px ≈ 110px).
const ROOMY_H: f32 = 4000.0;

/// Hard-break paragraphs with `k ∈ 2..=5` embedded newlines. Each ALWAYS
/// lays out to `>= 2` lines through the real widget path regardless of the
/// assigned width, so the multi-line reservation is exercised even at a
/// wide measure width.
const NEWLINE_BODIES: &[&str] = &[
    "line one\nline two",
    "alpha\nbravo\ncharlie",
    "head\nbody\nfoot\nextra",
    "a\nb\nc\nd\ne",
];

/// Long single-paragraph (NO hard breaks) sentences that soft-WRAP to
/// multiple lines when measured at a narrow width — exercises the
/// width-driven (not newline-driven) multi-line reservation.
const WRAP_BODIES: &[&str] = &[
    "the quick brown fox jumps over the lazy sleeping dog again and again today",
    "wrapping multi word body content that should reflow across several distinct lines now",
];

/// Assert the shared L-INV10 property on a laid-out single-Text snapshot.
fn assert_height_not_crushed(snap: &TextLeafSnapshot, regime: &str) -> Result<(), TestCaseError> {
    let stored_h = snap.text_rect[3];
    let oracle_h = snap.engine_line_count as f32 * snap.single_line_height;

    // ── NON-VACUITY: exactly one Text leaf, genuinely multi-line.
    prop_assert_eq!(
        snap.text_leaf_count,
        1,
        "L-INV10 [{}] setup: expected exactly 1 Text leaf; got {}.",
        regime,
        snap.text_leaf_count
    );
    prop_assert!(
        snap.engine_line_count >= 2,
        "L-INV10 [{}] non-vacuity: the content laid out to {} line(s) at its measure \
         width ({:.3}px) — the multi-line reservation was not exercised (a single-line \
         oracle is a trivial floor). On a font-less host this is the honest skip signal.",
        regime,
        snap.engine_line_count,
        snap.measure_width
    );
    prop_assert!(
        oracle_h > snap.single_line_height + EPS,
        "L-INV10 [{}] non-vacuity: oracle height {:.3} is not strictly above a single \
         line height {:.3} — `height >= oracle` would reduce to the vacuous \
         `height >= one_line`.",
        regime,
        oracle_h,
        snap.single_line_height
    );

    // ── LOAD-BEARING (line-count × line-height oracle).
    prop_assert!(
        stored_h >= oracle_h - EPS,
        "L-INV10 [{}] VIOLATION (honest witness): Text leaf reserved height {:.3} is \
         BELOW the line-count oracle {:.3} (= {} lines × {:.3} line-height) at measure \
         width {:.3} (roomy viewport, NOT vertically clamped).\n A multi-line Text \
         leaf's bounds must reserve at least the height its content needs — never \
         collapse below the real multi-line height. Do NOT weaken (eps={}).",
        regime,
        stored_h,
        oracle_h,
        snap.engine_line_count,
        snap.single_line_height,
        snap.measure_width,
        EPS
    );

    // ── LOAD-BEARING (independent engine intrinsic-height cross-check).
    prop_assert!(
        stored_h >= snap.engine_intrinsic_height - EPS,
        "L-INV10 [{}] VIOLATION (honest witness): Text leaf reserved height {:.3} is \
         BELOW the engine intrinsic height {:.3} at measure width {:.3} — the widget \
         reserved less than the exact reflowed height its own measure pass consumes. \
         Do NOT weaken (eps={}).",
        regime,
        stored_h,
        snap.engine_intrinsic_height,
        snap.measure_width,
        EPS
    );
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV10 (hard newlines): a Text with `k ∈ 2..=5` embedded newlines,
    /// in a wide + tall (roomy) viewport, reserves at least
    /// `line_count × line_height`.
    #[test]
    fn l_inv10_newline_text_height_not_crushed(
        body in prop::sample::select(NEWLINE_BODIES),
        font_size in FONT_SIZE_MIN..FONT_SIZE_MAX,
        // Wide viewport: each hard-break line stays whole, so line_count is
        // driven purely by the embedded newlines.
        view_w in 600.0f32..1400.0,
    ) {
        let content = body.to_string();
        let viewport = Size { width: view_w, height: ROOMY_H };
        let snap = on_main(move || lay_out_one_text(content, font_size, viewport));
        assert_height_not_crushed(&snap, "newline")?;
    }

    /// L-INV10 (soft wrap): a long single-paragraph sentence measured at a
    /// NARROW width soft-wraps to multiple lines; its reserved height must
    /// account for the wrapping (line-count oracle at the measure width),
    /// with ample vertical room so no legitimate height clamp occurs.
    #[test]
    fn l_inv10_wrapped_text_height_not_crushed(
        body in prop::sample::select(WRAP_BODIES),
        font_size in FONT_SIZE_MIN..FONT_SIZE_MAX,
        // Narrow measure width band that forces the long sentence to wrap.
        view_w in 150.0f32..280.0,
    ) {
        let content = body.to_string();
        let viewport = Size { width: view_w, height: ROOMY_H };
        let snap = on_main(move || lay_out_one_text(content, font_size, viewport));
        assert_height_not_crushed(&snap, "softwrap")?;
    }
}

/// Deterministic witness on a fixed fixture: a 5-line hard-break Text in a
/// WIDE + TALL viewport. Its reserved height must cover all 5 lines — pinning
/// that the width-aware measure pass reserves the full multi-line height for
/// a newline-laden paragraph when given room (the multi-line-not-collapsed
/// guarantee), on a known-good fixture independent of the proptest band.
#[test]
fn l_inv10_five_line_text_reserves_full_height_witness() {
    const FIVE_LINE: &str = "first\nsecond\nthird\nfourth\nfifth";
    let font_size = FONT_SIZE_MAX;
    // Wide + tall: line_count is the 5 hard breaks, height is not clamped.
    let viewport = Size {
        width: 800.0,
        height: ROOMY_H,
    };
    let snap = on_main(move || lay_out_one_text(FIVE_LINE.to_string(), font_size, viewport));

    assert_eq!(
        snap.text_leaf_count, 1,
        "witness: expected exactly one Text leaf; got {}.",
        snap.text_leaf_count
    );
    assert!(
        snap.engine_line_count >= 5,
        "witness: expected the 5-newline string to lay out to >= 5 lines; got {} \
         (font-less host?).",
        snap.engine_line_count
    );
    let oracle_h = snap.engine_line_count as f32 * snap.single_line_height;
    let stored = snap.text_rect[3];
    assert!(
        stored >= oracle_h - EPS,
        "witness: in a roomy viewport the 5-line Text reserved only {:.3}px, below the \
         {:.3}px line-count oracle ({} lines × {:.3}). The width-aware measure pass \
         collapsed the multi-line reservation.",
        stored,
        oracle_h,
        snap.engine_line_count,
        snap.single_line_height
    );
}
