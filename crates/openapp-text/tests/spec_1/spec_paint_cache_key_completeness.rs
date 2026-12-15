//! **W2 / A2-01 — paint paragraph cache-key completeness.**
//!
//! `build_skia_paragraph` shapes/paints with the full [`TextStyle`], but
//! [`openapp_paint::PaintCacheKey`] (stamped at `layout.rs`) historically
//! folded only `(text, font_family, font_size, color, max_width)` plus the
//! opt-in `weight`/`style`/`align`/paragraph-options/tab knobs — it OMITTED
//! `decoration`, `letter_spacing`, `word_spacing` and the resolved BiDi
//! `direction`. The per-Painter LRU
//! ([`openapp_paint::SkiaPainter::draw_paragraph_cached`]) keys purely on
//! that tuple, so two paragraphs equal on the folded fields but differing in
//! an omitted one CROSS-SERVE: the second paints whichever `Arc<dyn
//! Paragraph>` was inserted first (wrong underline / tracking / bidi order).
//!
//! Every `TextStyle` field that reaches Skia shaping/paint must therefore
//! reach the cache key. The four omitted fields each drive a real Skia call:
//!   * `decoration`   → `set_decoration_type` (`layout.rs` `sk_style`) — a
//!     PAINT property (underline / strikethrough line); shaping advance is
//!     unchanged in v0.1, so ONLY the cache key (and pixels) witness it.
//!   * `letter_spacing` → `set_letter_spacing` — widens/tightens the advance
//!     (a real geometry divergence).
//!   * `word_spacing`   → `set_word_spacing` — widens/tightens at spaces.
//!   * `direction`      → `ParagraphStyle::set_text_direction` (via the
//!     resolved base direction) — reorders bidi runs / moves the origin.
//!
//! ## Observables (real, band-aid-immune)
//!
//!   1. **`Paragraph::cache_key()` inequality** — the LRU keys on
//!      `cache_key().inner`; two paragraphs that shape/paint differently but
//!      collide on the key WILL cross-serve. Built through the real
//!      `TextLayoutEngine::layout` path, so a fix cannot pass without
//!      actually stamping the field into the key. Font-independent (the key
//!      is stamped whether or not glyphs shape on the host).
//!   2. **`SkiaPainter::cache_hits()` after `draw_paragraph_cached`** — the
//!      production paint path. Drawing A then B accumulates one hit iff the
//!      keys collide; a differing field MUST yield zero hits (no cross-serve),
//!      while a TRUE DUPLICATE MUST yield exactly one (the cache still
//!      amortizes — no spurious split). Font-independent (the lookup counts
//!      the key, not the pixels).
//!   3. **`intrinsic_size().width` divergence** (host-guarded) — proves the
//!      spacing splits are genuine, not spurious cache fragmentation.

use openapp_geo::LayoutDirection;
use openapp_paint::test_support::build_test_painter;
use openapp_paint::{Color, Paint, Painter, Paragraph as _};
use openapp_text::{LaidOutParagraph, TextDecoration, TextLayoutEngine, TextStyle};
use std::sync::Arc;

/// Fixed text: non-empty (so `cache_key()` is `Some`, not the empty-paragraph
/// bypass) and containing an inter-word space (so `word_spacing` engages).
const TEXT: &str = "abc def";

/// The shared folded 5-tuple every paragraph here holds constant, so the
/// ONLY thing that can move a key is the field under test.
fn base_style() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0)).with_font_family("Menlo".to_string())
}

fn shape(engine: &TextLayoutEngine, style: &TextStyle) -> LaidOutParagraph {
    engine.layout(
        TEXT,
        style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    )
}

/// True when the host shapes a non-zero advance (a real font is present).
/// Guards ONLY the geometry-divergence assertions; the key + hit-count
/// assertions are font-independent.
fn host_has_font(engine: &TextLayoutEngine) -> bool {
    shape(engine, &base_style()).intrinsic_size().width > 0.0
}

/// Drive the PRODUCTION paint path: draw paragraph A (cold miss → inserts),
/// then paragraph B; return the painter's cumulative `cache_hits`. Equal keys
/// ⇒ B hits A (== 1, cross-serve for distinct styles / correct amortization
/// for a true duplicate); distinct keys ⇒ B misses (== 0). Font-independent —
/// `draw_paragraph_cached` keys on `cache_key()`, not on shaped glyphs.
//
// `draw_paragraph_cached` takes `Arc<dyn Paragraph>` (the LRU stores `Arc`
// clones), and `LaidOutParagraph` is intentionally `!Send + !Sync` — the
// paint cache is thread-affine per `cache.rs`. The `Arc` here never crosses a
// thread, exactly the single-owner contract, so the lint is not applicable.
#[allow(clippy::arc_with_non_send_sync)]
fn hits_after_two_draws(a: LaidOutParagraph, b: LaidOutParagraph) -> u64 {
    let info = skia_safe::ImageInfo::new_n32_premul((256, 64), None);
    let surface =
        skia_safe::surfaces::raster(&info, None, None).expect("256x64 raster surface allocation");
    let mut painter = build_test_painter(surface);
    // A clear ground so paint has a defined canvas (irrelevant to the hit
    // counter, which is what we observe).
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 256.0, 64.0),
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    painter.draw_paragraph_cached(
        Arc::new(a) as Arc<dyn openapp_paint::Paragraph>,
        openapp_geo::space::Point::ZERO,
    );
    painter.draw_paragraph_cached(
        Arc::new(b) as Arc<dyn openapp_paint::Paragraph>,
        openapp_geo::space::Point::ZERO,
    );
    painter.cache_hits()
}

// ─── 1. cache_key() inequality — one arm per omitted field ──────────────────

#[test]
fn decoration_splits_the_cache_key() {
    let engine = TextLayoutEngine::new();
    let mut none = base_style();
    none.decoration = TextDecoration::None;
    let mut under = base_style();
    under.decoration = TextDecoration::Underline;
    let mut strike = base_style();
    strike.decoration = TextDecoration::Strikethrough;

    let k_none = shape(&engine, &none).cache_key();
    let k_under = shape(&engine, &under).cache_key();
    let k_strike = shape(&engine, &strike).cache_key();

    assert_ne!(
        k_none, k_under,
        "None vs Underline must key distinctly (else the underlined paragraph \
         cross-serves the plain cached Arc — missing underline)"
    );
    assert_ne!(
        k_none, k_strike,
        "None vs Strikethrough must key distinctly"
    );
    assert_ne!(
        k_under, k_strike,
        "Underline vs Strikethrough must key distinctly (different decoration lines)"
    );
}

#[test]
fn letter_spacing_splits_the_cache_key() {
    let engine = TextLayoutEngine::new();
    let mut tight = base_style();
    tight.letter_spacing = 0.0; // identity (default)
    let mut wide = base_style();
    wide.letter_spacing = 3.0;
    let mut neg = base_style();
    neg.letter_spacing = -2.0; // signed: negative tightening must not alias 0

    let k_tight = shape(&engine, &tight).cache_key();
    let k_wide = shape(&engine, &wide).cache_key();
    let k_neg = shape(&engine, &neg).cache_key();

    assert_ne!(
        k_tight, k_wide,
        "0.0 vs +3.0 letter_spacing must key distinctly (advance widens)"
    );
    assert_ne!(
        k_tight, k_neg,
        "0.0 vs -2.0 letter_spacing must key distinctly (advance tightens; \
         a signed encoding must not fold negative tracking onto the identity)"
    );
    assert_ne!(
        k_wide, k_neg,
        "+3.0 vs -2.0 letter_spacing must key distinctly"
    );
}

#[test]
fn word_spacing_splits_the_cache_key() {
    let engine = TextLayoutEngine::new();
    let plain = base_style();
    let mut wide = base_style();
    wide.word_spacing = 5.0;
    let mut neg = base_style();
    neg.word_spacing = -3.0;

    let k_plain = shape(&engine, &plain).cache_key();
    let k_wide = shape(&engine, &wide).cache_key();
    let k_neg = shape(&engine, &neg).cache_key();

    assert_ne!(
        k_plain, k_wide,
        "0.0 vs +5.0 word_spacing must key distinctly"
    );
    assert_ne!(
        k_plain, k_neg,
        "0.0 vs -3.0 word_spacing must key distinctly"
    );
    assert_ne!(
        k_wide, k_neg,
        "+5.0 vs -3.0 word_spacing must key distinctly"
    );
}

#[test]
fn direction_splits_the_cache_key() {
    let engine = TextLayoutEngine::new();
    let mut ltr = base_style();
    ltr.direction = LayoutDirection::Ltr;
    let mut rtl = base_style();
    rtl.direction = LayoutDirection::Rtl;

    let k_ltr = shape(&engine, &ltr).cache_key();
    let k_rtl = shape(&engine, &rtl).cache_key();

    // Forced Ltr resolves to Skia's default base direction (the fast path);
    // forced Rtl flips `set_text_direction`, reordering bidi runs / moving
    // the paragraph origin. Same folded tuple, different resolved direction
    // ⇒ the keys MUST diverge or an Rtl paragraph cross-serves the Ltr Arc.
    assert_ne!(
        k_ltr, k_rtl,
        "forced Ltr vs forced Rtl must key distinctly (resolved base direction differs)"
    );
}

// ─── 2. true-duplicate control — the fast path must NOT over-split ──────────

#[test]
fn true_duplicates_share_the_cache_key() {
    let engine = TextLayoutEngine::new();
    // Two independently-shaped paragraphs with byte-identical style must map
    // to ONE slot — both on the all-default fast path and on a non-default
    // (underlined + tracked) style, so the fix stamps deterministically and
    // does not fragment the cache for genuine duplicates.
    let default_a = shape(&engine, &base_style()).cache_key();
    let default_b = shape(&engine, &base_style()).cache_key();
    assert_eq!(
        default_a, default_b,
        "identical default paragraphs must share one cache slot"
    );

    let mut fancy = base_style();
    fancy.decoration = TextDecoration::Underline;
    fancy.letter_spacing = 4.0;
    fancy.word_spacing = 2.0;
    fancy.direction = LayoutDirection::Rtl;
    let fancy_a = shape(&engine, &fancy).cache_key();
    let fancy_b = shape(&engine, &fancy).cache_key();
    assert_eq!(
        fancy_a, fancy_b,
        "identical non-default paragraphs must share one cache slot (no spurious split)"
    );
}

// ─── 3. production paint path — no cross-serve, correct dup amortization ─────

#[test]
fn draw_paragraph_cached_does_not_cross_serve_distinct_styles() {
    let engine = TextLayoutEngine::new();

    let plain = || shape(&engine, &base_style());

    let mut under = base_style();
    under.decoration = TextDecoration::Underline;
    let mut spaced = base_style();
    spaced.letter_spacing = 3.0;
    let mut worded = base_style();
    worded.word_spacing = 5.0;
    let mut rtl = base_style();
    rtl.direction = LayoutDirection::Rtl;

    for (label, other) in [
        ("decoration", shape(&engine, &under)),
        ("letter_spacing", shape(&engine, &spaced)),
        ("word_spacing", shape(&engine, &worded)),
        ("direction", shape(&engine, &rtl)),
    ] {
        let hits = hits_after_two_draws(plain(), other);
        assert_eq!(
            hits, 0,
            "drawing a plain paragraph then one differing only in {label} must NOT \
             hit the LRU (0 hits) — a hit means the {label} paragraph cross-served \
             the plain cached Arc"
        );
    }
}

#[test]
fn draw_paragraph_cached_amortizes_true_duplicates() {
    let engine = TextLayoutEngine::new();
    // Two byte-identical paragraphs: the second MUST hit (the whole point of
    // the LRU). This is the control that keeps the fix from over-splitting.
    let hits = hits_after_two_draws(shape(&engine, &base_style()), shape(&engine, &base_style()));
    assert_eq!(
        hits, 1,
        "a true duplicate must hit the LRU exactly once (cache still amortizes)"
    );

    let mut fancy = base_style();
    fancy.decoration = TextDecoration::Underline;
    fancy.letter_spacing = 4.0;
    fancy.direction = LayoutDirection::Rtl;
    let hits_fancy = hits_after_two_draws(shape(&engine, &fancy), shape(&engine, &fancy));
    assert_eq!(
        hits_fancy, 1,
        "a true non-default duplicate must also hit exactly once"
    );
}

// ─── 4. genuine-difference justification (host-guarded geometry) ────────────

#[test]
fn spacing_actually_changes_the_advance() {
    let engine = TextLayoutEngine::new();
    if !host_has_font(&engine) {
        eprintln!("skip: host shapes zero advance (no Menlo/system font)");
        return;
    }

    let plain_w = shape(&engine, &base_style()).intrinsic_size().width;

    let mut ls = base_style();
    ls.letter_spacing = 6.0;
    let ls_w = shape(&engine, &ls).intrinsic_size().width;
    assert!(
        ls_w > plain_w,
        "positive letter_spacing must widen the advance (plain {plain_w}, spaced {ls_w}) \
         — proves the cache split is genuine, not spurious fragmentation"
    );

    let mut ws = base_style();
    ws.word_spacing = 10.0;
    let ws_w = shape(&engine, &ws).intrinsic_size().width;
    assert!(
        ws_w > plain_w,
        "positive word_spacing must widen the advance at the space (plain {plain_w}, worded {ws_w})"
    );
}
