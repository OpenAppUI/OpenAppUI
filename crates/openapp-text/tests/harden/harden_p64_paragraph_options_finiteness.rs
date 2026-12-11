//! **phase6.4-airtight [TEXT] bug #18 (P2, finiteness SSOT) — engine seam.**
//! RED-first, band-aid-immune.
//!
//! # The bug (non-finite line-height + discriminant collision)
//!
//! A non-finite OR non-positive `line_height` (NaN / +Inf / 0.0 / negative)
//! flows into Skia's `set_height` (layout.rs `build_skia_paragraph`) →
//! non-finite / absurd painted height. SEPARATELY, NaN line-height and 0.0
//! line-height collide to the SAME cache discriminant
//! (`((m.max(0.0))*100.0).round() as u32` maps both NaN and 0.0 → 0) at the
//! `PaintCacheKey` encoder (layout.rs) AND the widget-side fingerprint
//! (text.rs) → a NaN-line-height paragraph cross-serves a 0.0-line-height
//! cached Arc (and vice versa).
//!
//! # The fix (the grid-gap / Dial-range finitize-SSOT remedy)
//!
//! Reject a non-finite OR non-positive `line_height` to "no override"
//! (`None`) at the engine guard (`build_skia_paragraph` only calls
//! `set_height` when `mult.is_finite() && mult > 0.0`) and at the widget
//! builder (`Text::line_height`). Rejecting the value also dissolves the
//! discriminant collision: NaN never reaches the encoder, so it can never
//! collide with 0.0.
//!
//! # Band-aid-immune observable (engine seam)
//!
//! `TextLayoutEngine::layout_with_paragraph_options(...).intrinsic_size()` —
//! the REAL shaped paragraph height. For ANY line-height (incl. NaN / ±Inf /
//! 0 / negative / huge) and ANY max_lines, the intrinsic size must be FINITE
//! and non-negative. Clamping only the discriminant would leave the shaped
//! paragraph non-finite — so the assertion is on the shaped geometry, not a
//! cache key.
//!
//! # Why RED today
//!
//! `build_skia_paragraph` calls `set_height(mult)` for ANY `Some(mult)`,
//! including NaN / +Inf / 0 / negative — so `intrinsic_size().height` goes
//! non-finite / absurd.
//!
//! # AP#18 revert-replay
//!
//! Reverting the engine finite-reject re-non-finites the shaped height; the
//! `is_finite()` proptest re-fails.
//!
//! DO NOT delete, #[ignore], or weaken this test.

use openapp_paint::{Color, Paragraph};
use openapp_text::{ParagraphOptions, TextLayoutEngine, TextStyle};
use proptest::prelude::*;

const FONT: f32 = 14.0;
const BODY: &str = "alpha bravo charlie delta echo foxtrot golf hotel india";

fn style() -> TextStyle {
    TextStyle::plain(FONT, Color::rgba(0, 0, 0, 0xFF))
}

/// Shape `body` at `width` with the given options and return the intrinsic
/// height (the band-aid-immune observable: the REAL shaped paragraph box).
fn shaped_height(body: &str, width: f32, opts: ParagraphOptions) -> f32 {
    TextLayoutEngine::new()
        .layout_with_paragraph_options(
            body,
            &style(),
            width,
            opts,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .height
}

/// **The headline edge cases**: each pathological line-height must shape a
/// finite, non-negative height.
#[test]
fn pathological_line_height_shapes_finite() {
    for &lh in &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0, 1e30] {
        let h = shaped_height(
            BODY,
            90.0,
            ParagraphOptions::default().with_line_height(Some(lh)),
        );
        assert!(
            h.is_finite() && h >= 0.0,
            "BUG #18 WITNESS (engine must reject a non-finite/non-positive \
             line_height before set_height): line_height={lh} shaped height \
             {h}, which is not finite-non-negative"
        );
    }
}

/// **The discriminant non-collision edge**: a NaN line-height and a 0.0
/// line-height must NOT both reach Skia as a height override — after the
/// reject, both behave as "no override" (natural metrics). The observable:
/// a NaN line-height shapes to the SAME finite height as the no-override
/// default (both rejected → natural metrics), and a 0.0 line-height likewise.
/// (Pre-fix, NaN poisons set_height while the cache discriminant collides
/// 0.0↔NaN — neither equals the natural-metrics height.)
#[test]
fn nan_and_zero_line_height_collapse_to_natural_not_each_others_garbage() {
    let natural = shaped_height(BODY, 90.0, ParagraphOptions::default());
    let nan_h = shaped_height(
        BODY,
        90.0,
        ParagraphOptions::default().with_line_height(Some(f32::NAN)),
    );
    let zero_h = shaped_height(
        BODY,
        90.0,
        ParagraphOptions::default().with_line_height(Some(0.0)),
    );
    assert!(
        natural.is_finite() && natural > 0.0,
        "harness sanity: the natural-metrics height must be finite-positive; \
         got {natural}"
    );
    // Both rejected → identical natural-metrics geometry (no garbage, no
    // cross-serve). Within a sub-pixel metric epsilon.
    assert!(
        (nan_h - natural).abs() <= 0.5,
        "BUG #18 WITNESS: a NaN line_height must collapse to natural metrics \
         ({natural}px), got {nan_h}px"
    );
    assert!(
        (zero_h - natural).abs() <= 0.5,
        "BUG #18 WITNESS: a 0.0 line_height must collapse to natural metrics \
         ({natural}px), got {zero_h}px"
    );
}

// ─── PROPTESTS: finiteness totality + max_lines edges ──────────────────────

/// A line-height drawn from the full pathological domain plus the finite
/// regime.
fn any_line_height() -> impl Strategy<Value = Option<f32>> {
    prop_oneof![
        Just(None),
        Just(Some(f32::NAN)),
        Just(Some(f32::INFINITY)),
        Just(Some(f32::NEG_INFINITY)),
        Just(Some(0.0_f32)),
        (-5.0_f32..0.0).prop_map(Some),
        (0.0_f32..5.0).prop_map(Some),
        (1e6_f32..1e30).prop_map(Some),
    ]
}

/// max_lines drawn from the edges (0, 1, usize::MAX) and the finite regime.
fn any_max_lines() -> impl Strategy<Value = Option<usize>> {
    prop_oneof![
        Just(None),
        Just(Some(0usize)),
        Just(Some(1usize)),
        Just(Some(usize::MAX)),
        (1usize..8).prop_map(Some),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// FINITENESS TOTALITY: for any text / width>=0 / ANY ParagraphOptions
    /// (incl. line_height ∈ {NaN, ±Inf, 0, neg, huge}, max_lines ∈ {0, 1,
    /// usize::MAX}), `intrinsic_size` is finite and non-negative.
    #[test]
    fn layout_with_options_intrinsic_size_finite(
        body in "[a-z ]{0,40}",
        width in 0.0_f32..400.0,
        line_height in any_line_height(),
        max_lines in any_max_lines(),
        ellipsis in any::<bool>(),
    ) {
        let opts = ParagraphOptions::default().with_max_lines(max_lines).with_ellipsis(ellipsis).with_line_height(line_height);
        let sz = TextLayoutEngine::new()
            .layout_with_paragraph_options(&body, &style(), width, opts, openapp_geo::LayoutDirection::Ltr)
            .intrinsic_size();
        prop_assert!(
            sz.width.is_finite() && sz.width >= 0.0,
            "intrinsic width must be finite non-negative for opts={opts:?} \
             width={width} body={body:?}; got {}",
            sz.width
        );
        prop_assert!(
            sz.height.is_finite() && sz.height >= 0.0,
            "intrinsic height must be finite non-negative for opts={opts:?} \
             width={width} body={body:?}; got {}",
            sz.height
        );
    }

    /// CACHE-DISCRIMINANT INJECTIVITY: two paragraphs that shape to MATERIALLY
    /// different heights at the SAME (text, width) must NOT carry the SAME
    /// `PaintCacheKey` (or the per-Painter LRU would ghost-serve the wrong
    /// shaped Arc). The headline pre-fix collision is NaN-line-height ↔
    /// 0.0-line-height both mapping to discriminant 0. After the reject, NaN
    /// shapes to the natural height and 0.0 shapes to the natural height (both
    /// rejected), so they may legitimately share a key — but a finite override
    /// that shapes DIFFERENTLY must get a distinct key.
    #[test]
    fn distinct_height_implies_distinct_cache_key(
        width in 60.0_f32..200.0,
        lh_a in 1.0_f32..3.0,
        lh_b in 1.0_f32..3.0,
    ) {
        use openapp_paint::Paragraph;
        let mk = |lh: f32| {
            TextLayoutEngine::new().layout_with_paragraph_options(
                BODY,
                &style(),
                width,
                ParagraphOptions::default().with_line_height(Some(lh)),
                openapp_geo::LayoutDirection::Ltr,
            )
        };
        let pa = mk(lh_a);
        let pb = mk(lh_b);
        let ha = pa.intrinsic_size().height;
        let hb = pb.intrinsic_size().height;
        // Only assert the contrapositive on MATERIALLY-different heights.
        if (ha - hb).abs() > 1.0 {
            prop_assert_ne!(
                pa.cache_key(),
                pb.cache_key(),
                "line_height {} (h={}) and {} (h={}) shape to materially \
                 different heights but carry the SAME cache key — a \
                 ghost-collision the LRU would mis-serve",
                lh_a,
                ha,
                lh_b,
                hb
            );
        }
    }
}
