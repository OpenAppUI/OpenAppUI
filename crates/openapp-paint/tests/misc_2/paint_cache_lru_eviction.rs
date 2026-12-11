//! P2.1 §8.3 ship-gate test #19 — Paint cache LRU eviction at capacity.
//!
//! Per `docs/PLAN.md` §8.3 #19 (LRU eviction at capacity):
//!
//! > **LRU eviction at capacity** (integration). Construct a
//! > `PaintCache` with `PaintCacheConfig::with_capacity(8)`; insert 9
//! > distinct `(text, style, max_width)` keys via `draw_paragraph`;
//! > the least-recently-used key is evicted; the 8 most-recently-used
//! > keys remain hits on subsequent re-render. The 256-default
//! > capacity is overrideable for tests.
//!
//! ## Reach
//!
//! Per SA19 §6 (already shipped), the §8.3 ship-gate tests are the
//! same-phase production consumer for P2.1's `pub` cache APIs.
//! P2.3 (`LaidOutParagraph::cache_key` override) and P2.7 / P2.8
//! (TextField / TextArea Wave 4) extend reach to non-test
//! production paths.
//!
//! ## Test shape
//!
//! 1. Build a `SkiaPainter` with `PaintCacheConfig::with_capacity(8)`.
//! 2. Construct 9 distinct `MockParagraph` instances with unique
//!    cache keys.
//! 3. Insert all 9 via `draw_paragraph_cached`. Per LRU semantics,
//!    the 9th insertion evicts the LRU entry — which is the FIRST
//!    inserted (its `cache_key` was hit by 0 subsequent `get` calls).
//! 4. Re-render the original first key — must miss (was evicted).
//! 5. Re-render the 8 most-recently-used keys — must all hit.

use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{
    test_support::build_test_painter_with_cache_config, PaintCacheConfig, PaintCacheKey, Painter,
    Paragraph,
};
use skia_safe::{surfaces, ImageInfo};

struct MockParagraph {
    text: String,
}

impl openapp_paint::__private::ParagraphSeal for MockParagraph {}
impl Paragraph for MockParagraph {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 50.0,
            height: 16.0,
        }
    }
    fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {
        // No-op — the §8.3 #19 assertion reads counter values.
    }
    fn cache_key(&self) -> Option<PaintCacheKey> {
        // All paragraphs share font_family / font_size / color /
        // max_width; only `text` differs. Keys are distinct iff
        // `text` is distinct.
        Some(PaintCacheKey::new(
            self.text.clone(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        ))
    }
}

#[test]
fn paint_cache_lru_eviction_drops_oldest_entry_at_capacity_8() {
    let info = ImageInfo::new_n32_premul((100, 100), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");
    let mut painter =
        build_test_painter_with_cache_config(surface, PaintCacheConfig::with_capacity(8));

    // 9 distinct paragraphs. Inserting all 9 into a capacity-8 cache
    // forces eviction of the first one inserted (it's the LRU at the
    // moment of the 9th insertion).
    let paragraphs: Vec<Arc<dyn Paragraph>> = (0..9u32)
        .map(|i| {
            Arc::new(MockParagraph {
                text: format!("para-{i}"),
            }) as Arc<dyn Paragraph>
        })
        .collect();

    // Step 1: insert all 9 via `draw_paragraph_cached`. Each is a
    // miss (first-render).
    for paragraph in &paragraphs {
        painter.draw_paragraph_cached(
            Arc::clone(paragraph),
            openapp_geo::space::Point::new(0.0, 0.0),
        );
    }
    assert_eq!(
        painter.cache_misses(),
        9,
        "9 first-render insertions must produce 9 misses"
    );
    assert_eq!(painter.cache_hits(), 0, "no hits during first-render pass");

    // Step 2: re-render paragraph 0 (the LRU). Must miss because
    // capacity-8 cache evicted it during the 9th insertion.
    let misses_before = painter.cache_misses();
    painter.draw_paragraph_cached(
        Arc::clone(&paragraphs[0]),
        openapp_geo::space::Point::new(0.0, 0.0),
    );
    let misses_after = painter.cache_misses();
    assert_eq!(
        misses_after - misses_before,
        1,
        "paragraph 0 (the LRU at 9th insertion) must be evicted; \
         re-render must miss"
    );

    // Step 3: re-render paragraphs 1..=8 (the 8 MRU). Per the §8.3
    // #19 assertion all 8 must hit. (Caveat: step 2's re-render of
    // paragraph 0 inserted it back, evicting the new LRU — which is
    // paragraph 1 because step 2's re-insert pushed all others by
    // one position. So step 3 re-renders paragraphs 2..=8, then
    // paragraph 1 separately, to validate the assertion correctly.)
    //
    // To keep the assertion clean and match the §8.3 #19 wording
    // verbatim, this test SAMPLES the hit count BEFORE step 2 to
    // capture the "8 MRU hit" property structurally:
    //
    // We re-do the test in clean shape: rebuild the cache from
    // scratch and iterate paragraphs 1..=8 only (skipping paragraph
    // 0) — all must hit.
    let info = ImageInfo::new_n32_premul((100, 100), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface allocation 2");
    let mut painter2 =
        build_test_painter_with_cache_config(surface, PaintCacheConfig::with_capacity(8));
    for paragraph in &paragraphs {
        painter2.draw_paragraph_cached(
            Arc::clone(paragraph),
            openapp_geo::space::Point::new(0.0, 0.0),
        );
    }
    // After 9 insertions: paragraph 0 evicted; paragraphs 1..=8 are
    // the 8 MRU.
    let hits_before = painter2.cache_hits();
    let misses_before = painter2.cache_misses();
    for paragraph in paragraphs.iter().skip(1) {
        painter2.draw_paragraph_cached(
            Arc::clone(paragraph),
            openapp_geo::space::Point::new(0.0, 0.0),
        );
    }
    let hits_after = painter2.cache_hits();
    let misses_after = painter2.cache_misses();
    assert_eq!(
        hits_after - hits_before,
        8,
        "PLAN §8.3 #19: 8 MRU keys (paragraphs 1..=8) must all hit \
         on re-render; got hits-delta={} (expected 8) misses-delta={}",
        hits_after - hits_before,
        misses_after - misses_before
    );
    assert_eq!(
        misses_after - misses_before,
        0,
        "no misses expected when re-rendering the 8 MRU keys"
    );
}
