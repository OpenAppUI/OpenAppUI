//! **Phase 4.13 invariant T-INV-DETERMINISM** — re-shaping IDENTICAL
//! input yields BIT-IDENTICAL geometry. Skia textlayout is deterministic
//! given a stable FontCollection, so the full observable geometry tuple
//! (`intrinsic_size`, `line_count`, the per-byte `caret_rect` vector, and
//! the full-range `selection_rects` vector) must be bit-for-bit equal:
//!   - across TWO freshly-constructed `TextLayoutEngine::new()` engines, AND
//!   - across TWO `layout()` calls on the SAME engine.
//!
//! SEAM (the openapp-text shaping ORACLE):
//!   `TextLayoutEngine::layout(text, &style, width)` then
//!   `intrinsic_size()` (`paragraph.rs:657`), `line_count()`
//!   (`paragraph.rs:543`), `caret_rect(BytePos)` (`paragraph.rs:357`),
//!   `selection_rects(0..len)` (`paragraph.rs:451`).
//!
//! This is the ONE invariant where bit-equality (`f32::to_bits`) is the
//! sound assertion — it UNDERWRITES the paint-cache invariants (a cache
//! is only sound if identical inputs shape identically). Random
//! (text, size, weight, style, align, width) over Latin content,
//! INCLUDING wrap widths that force multiple visual lines (so the
//! per-line caret/selection vectors are exercised, not just single-line).
//!
//! Expected GREEN on both branches. A RED here is an honest witness of
//! NON-DETERMINISTIC shaping (a real correctness bug that would corrupt
//! the paint LRU) — do NOT weaken / fake / ignore it.

use openapp_paint::{Color, Paragraph};
use openapp_text::{
    BytePos, FontStyle, FontWeight, LaidOutParagraph, TextAlign, TextLayoutEngine, TextStyle,
};
use proptest::prelude::*;

const CASES: u32 = 32;

/// A visible Latin word (1..=10 chars).
fn word() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select("abcdefghijklmnopqrstuvwxyz".chars().collect::<Vec<_>>()),
        1..=10usize,
    )
    .prop_map(|cs| cs.into_iter().collect())
}

/// RANDOM content: 1..=6 words joined by spaces (short single word up to
/// a long multi-word phrase that can wrap).
fn phrase() -> impl Strategy<Value = String> {
    proptest::collection::vec(word(), 1..=6usize).prop_map(|ws| ws.join(" "))
}

fn weight_strategy() -> impl Strategy<Value = FontWeight> {
    prop::sample::select(vec![
        FontWeight::Thin,
        FontWeight::Light,
        FontWeight::Regular,
        FontWeight::Medium,
        FontWeight::Bold,
        FontWeight::Black,
    ])
}

fn style_strategy() -> impl Strategy<Value = FontStyle> {
    prop::sample::select(vec![FontStyle::Normal, FontStyle::Italic])
}

fn align_strategy() -> impl Strategy<Value = TextAlign> {
    prop::sample::select(vec![TextAlign::Start, TextAlign::Center, TextAlign::End])
}

/// A bit-comparable fingerprint of the full geometry observable. Every
/// f32 is captured via `to_bits` so the comparison is exact (no epsilon
/// — determinism MUST be exact).
#[derive(Debug, PartialEq, Eq)]
struct GeomBits {
    intrinsic_w: u32,
    intrinsic_h: u32,
    line_count: usize,
    carets: Vec<[u32; 4]>,
    selections: Vec<[u32; 4]>,
}

fn rect_bits(r: openapp_geo::space::Rect<openapp_geo::space::Local>) -> [u32; 4] {
    [
        r.origin.x.to_bits(),
        r.origin.y.to_bits(),
        r.size.width.to_bits(),
        r.size.height.to_bits(),
    ]
}

fn geom_of(p: &LaidOutParagraph, text: &str) -> GeomBits {
    let sz = p.intrinsic_size();
    // Caret at every char boundary (incl. the after-last position).
    let mut carets = Vec::new();
    let mut i = 0usize;
    loop {
        carets.push(rect_bits(p.caret_rect(BytePos(i))));
        if i >= text.len() {
            break;
        }
        // Advance to next char boundary.
        let mut j = i + 1;
        while j < text.len() && !text.is_char_boundary(j) {
            j += 1;
        }
        i = j;
    }
    let selections = p
        .selection_rects(0..text.len())
        .into_iter()
        .map(rect_bits)
        .collect();
    GeomBits {
        intrinsic_w: sz.width.to_bits(),
        intrinsic_h: sz.height.to_bits(),
        line_count: p.line_count(),
        carets,
        selections,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    #[test]
    fn reshaping_identical_input_is_bit_identical(
        text in phrase(),
        font_size in 8.0_f32..48.0,
        weight in weight_strategy(),
        fstyle in style_strategy(),
        align in align_strategy(),
        // Width factor sweeps from a wrapping budget up through no-wrap,
        // so the per-line caret/selection vectors are exercised.
        width_factor in 0.3_f32..1.5,
    ) {
        let mut style = TextStyle::plain(font_size, Color::rgb(17, 34, 51));
        style.weight = weight;
        style.style = fstyle;
        style.align = align;

        // Derive a concrete width from the natural advance so a fraction
        // of cases genuinely wrap (width_factor < ~0.9).
        let probe_engine = TextLayoutEngine::new();
        let natural = probe_engine.measure_intrinsic_max_width(&text, &style);
        let width = (natural * width_factor).max(1.0);

        // Four shapings: two fresh engines, plus a second call on one of
        // them (same engine twice).
        let engine_a = TextLayoutEngine::new();
        let engine_b = TextLayoutEngine::new();

        let g_a1 = geom_of(&engine_a.layout(&text, &style, width, openapp_geo::LayoutDirection::Ltr), &text);
        let g_a2 = geom_of(&engine_a.layout(&text, &style, width, openapp_geo::LayoutDirection::Ltr), &text); // same engine, 2nd call
        let g_b1 = geom_of(&engine_b.layout(&text, &style, width, openapp_geo::LayoutDirection::Ltr), &text); // fresh engine

        prop_assert_eq!(
            &g_a1, &g_a2,
            "same-engine re-shape NOT bit-identical (text={:?} size={} width={})",
            text, font_size, width
        );
        prop_assert_eq!(
            &g_a1, &g_b1,
            "fresh-engine re-shape NOT bit-identical (text={:?} size={} width={})",
            text, font_size, width
        );

        // Anti-vacuity floor: non-empty visible content shapes to >= 1
        // line and a positive height (so we are not comparing two
        // degenerate empty geometries — which would trivially match).
        prop_assume!(!text.trim().is_empty());
        prop_assert!(
            g_a1.line_count >= 1 && f32::from_bits(g_a1.intrinsic_h) > 0.0,
            "non-empty content shaped to a degenerate geometry \
             (lines={}, height={}); text={:?}",
            g_a1.line_count, f32::from_bits(g_a1.intrinsic_h), text
        );
    }
}
