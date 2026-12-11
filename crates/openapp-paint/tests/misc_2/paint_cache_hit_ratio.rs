//! P2.1 §8.3 ship-gate test #18 — Paint cache hit ratio in steady state.
//!
//! Per `docs/PLAN.md` §8.3 #18 (paint-cache hit ratio):
//!
//! > **Cache hit ratio >90% in re-render-same-frame scenario**
//! > (integration). Build a 100-widget Text tree; render 100 frames
//! > with no text mutations between frames; the per-Painter
//! > `PaintCache` reports ≥9000 hits and ≤1000 misses (≥90% hit ratio
//! > steady-state).
//!
//! ## Reach
//!
//! This test is the FIRST production consumer of
//! [`openapp_paint::SkiaPainter::draw_paragraph_cached`] — per SA19 §6
//! the same-phase exception explicitly authorizes §8.3 ship-gate
//! tests as the production-shipped consumer for P2.1's `pub` cache
//! APIs. Production wiring continues at P2.3 (LaidOutParagraph
//! cache_key override) and P2.7 / P2.8 (TextField / TextArea use
//! `draw_paragraph_cached` from widget paint).
//!
//! ## Construction
//!
//! The test builds 100 distinct `MockParagraph` instances, each with
//! a unique `(text, font_family, font_size, color, max_width)`
//! tuple, and renders them across 100 frames against a single
//! retained `SkiaPainter`. The painter's cache is configured with
//! `PaintCacheConfig::with_capacity(100)` so all 100 paragraphs fit
//! and no cross-frame eviction happens.
//!
//! Per the §8.3 #18 assertion:
//! - Frame 1 produces 100 misses (one per first-render).
//! - Frames 2..=100 produce 100 hits each (re-renders of the same
//!   paragraphs).
//! - Total: 9900 hits, 100 misses → 99% hit ratio (well over the
//!   ≥90% bound).
//!
//! The test asserts `cache_hits >= 9000` and `cache_misses <= 1000`.

use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{
    test_support::build_test_painter_with_cache_config, PaintCacheConfig, PaintCacheKey, Painter,
    Paragraph,
};
use skia_safe::{surfaces, ImageInfo};

/// Minimal `Paragraph` impl that returns a parametric `cache_key`. The
/// test exercises the cache hot-path; the `paint` body is a no-op
/// because the assertions only read `cache_hits` / `cache_misses`.
struct MockParagraph {
    text: String,
    font_family: String,
    font_size: f32,
    color_rgba_u32: u32,
    max_width: f32,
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
        // No-op — the §8.3 #18 assertion reads counter values, not
        // pixel content.
    }
    fn cache_key(&self) -> Option<PaintCacheKey> {
        Some(PaintCacheKey::new(
            self.text.clone(),
            self.font_family.clone(),
            self.font_size,
            self.color_rgba_u32,
            self.max_width,
        ))
    }
}

/// 100 paragraphs × 100 frames → ≥9000 hits / ≤1000 misses.
#[test]
fn paint_cache_hit_ratio_above_90_percent_in_steady_state_re_render() {
    // Build a Skia raster surface of arbitrary size; the test never
    // reads pixels back, so size + content are irrelevant.
    let info = ImageInfo::new_n32_premul((100, 100), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");

    // Capacity 100 — covers all 100 paragraphs without evicting
    // across frames. Per Pitfall failure-escalation §"§8.3 #18
    // hit-ratio test flaky" the capacity must be ≥ N.
    let mut painter =
        build_test_painter_with_cache_config(surface, PaintCacheConfig::with_capacity(100));

    // Build 100 distinct paragraphs. Each paragraph holds an
    // `Arc<dyn Paragraph>` for the lifetime of the test — the cache
    // stores `Arc` clones, the test's vec retains the originals so
    // the source `Arc<MockParagraph>` survives across frames.
    let paragraphs: Vec<Arc<dyn Paragraph>> = (0..100u32)
        .map(|i| {
            Arc::new(MockParagraph {
                text: format!("paragraph-{i}"),
                font_family: "Helvetica".to_string(),
                font_size: 14.0,
                color_rgba_u32: 0xFF0000FF,
                max_width: f32::INFINITY,
            }) as Arc<dyn Paragraph>
        })
        .collect();

    // Render 100 frames. Each frame iterates all 100 paragraphs in
    // the same order so MRU promotion stays stable (the cache's
    // internal LRU list keeps every entry at MRU on its frame's
    // last-touch — but since all entries fit, no eviction happens
    // either way).
    for _frame in 0..100 {
        for paragraph in &paragraphs {
            painter.draw_paragraph_cached(
                Arc::clone(paragraph),
                openapp_geo::space::Point::new(0.0, 0.0),
            );
        }
    }

    let hits = painter.cache_hits();
    let misses = painter.cache_misses();

    // Expected exactly: frame 1 → 100 misses; frames 2..=100 → 100
    // hits each → 99 × 100 = 9900 hits + 100 misses.
    assert!(
        hits >= 9000,
        "PLAN §8.3 #18: cache_hits must be >= 9000 in steady-state \
         re-render; got hits={hits} misses={misses}"
    );
    assert!(
        misses <= 1000,
        "PLAN §8.3 #18: cache_misses must be <= 1000 in steady-state \
         re-render; got hits={hits} misses={misses}"
    );
    // Tighter sanity check: total lookups should be exactly
    // 100 × 100 = 10_000.
    assert_eq!(
        hits + misses,
        10_000,
        "100 paragraphs × 100 frames must produce exactly 10000 lookups"
    );
}
