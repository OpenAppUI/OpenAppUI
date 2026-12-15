//! **P1.10.1 A3 — Paint-cache fill-in convergence temporal seam.**
//!
//! ## What this test asserts
//!
//! Across 30 consecutive frames of a steady-state widget composition
//! (Text + Button — the canonical paint-cache consumers from P1.9.3
//! QW1 + QW2 wiring), the per-window `WindowPainterState`'s
//! `PaintCache` LRU MUST exhibit:
//!
//! - **Frame 1 hit ratio = 0%** (cold cache; every paragraph is a
//!   first-time lookup).
//! - **Frame 30 hit ratio ≥ 80%** (LRU is warm; steady-state Text /
//!   Button paragraphs reuse cached entries).
//!
//! The transition shape is "monotonically converging from 0% to
//! ~100%" — frame 2 sees most of frame 1's paragraphs hit, frame 3
//! sees frame 2's misses hit, etc. By frame ~5 the cache is
//! saturated; by frame 30 the steady-state ratio is well-pinned.
//!
//! ## Why a single-frame test cannot catch this
//!
//! The pre-P1.9.3 paint-cache shipped public + tested in isolation
//! (`paint_cache_hit_ratio.rs` / `paint_cache_lru_eviction.rs`) but
//! had ZERO production callers — every `SkiaPainter::begin_frame`
//! constructed a fresh `PaintCache::new` so even prospective callers
//! always missed. AP#11 case #1. Single-frame tests cannot witness
//! the persistent-LRU contract: "the cache survives across frames"
//! is structurally a temporal invariant. Without 3+ frames of
//! observation, the cache's persistence-across-frames is unobservable.
//!
//! Per the AP#12 BINDING wording: "single-frame tests are
//! insufficient for any persistent-state structure." The PaintCache
//! IS persistent state across frames; AP#12 binds it to a ≥3-frame
//! test. This test exceeds that minimum at 30 frames to also pin the
//! convergence-rate invariant (frame-1 = 0%, frame-30 ≥ 80%).
//!
//! ## Cross-frame state structure exercised
//!
//! `WindowPainterState`'s persistent `PaintCache` LRU. P1.9.3 QW2
//! promoted this onto `WindowPainterState` so the cache survives
//! across `begin_frame_into` invocations. The fill-in test pins the
//! "actually persistent + actually hits" contract.
//!
//! ## SA48-pattern foreign-type discipline
//!
//! Driven via the existing `WindowPainterState::cache_hits()` /
//! `cache_misses()` accessors (P1.9.3 production-API surfaces
//! exposed for the `phase1_9_perf_baseline` ship-gate). No new
//! __test-support hook required — the production accessors are
//! sufficient.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{
    Color, Paint, PaintCacheKey, Painter, Paragraph, SkiaPainter, WindowPainterState,
};

/// Minimal `Paragraph` impl that returns a parametric `cache_key`
/// (`Some(_)`), so `draw_paragraph_cached` exercises the persistent
/// `PaintCache` LRU rather than the `None` cache-bypass path. Mirrors
/// the `MockParagraph` fixture used by the §7.3 L2219 ship-gate tests
/// (`tests/paint_cache_hit_ratio.rs` / `paint_cache_lru_eviction.rs`).
/// The `paint` body is a no-op — the persistence assertions read
/// `cache_hits()` / `cache_misses()`, not pixel content.
struct CachedMockParagraph {
    text: String,
}

impl openapp_paint::__private::ParagraphSeal for CachedMockParagraph {}
impl Paragraph for CachedMockParagraph {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 50.0,
            height: 16.0,
        }
    }
    fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {
        // No-op — the persistence assertions read counter values only.
    }
    fn cache_key(&self) -> Option<PaintCacheKey> {
        Some(PaintCacheKey::new(
            self.text.clone(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        ))
    }
}

/// Window size — 256x128 keeps Skia raster allocation modest while
/// fitting the canonical Text widget paint sequence.
const SIZE_PX: (u32, u32) = (256, 128);

/// Frame count for the convergence test — the spec calls for frame 1
/// = 0% and frame 30 ≥ 80%.
const FRAMES: u32 = 30;

/// Steady-state hit-ratio threshold per the P1.10.1 spec. Documented
/// here for cross-reference; the load-bearing steady-state hit-ratio
/// assertion lives at
/// `crates/openapp-paint/tests/paint_cache_hit_ratio.rs::paint_cache_hit_ratio_above_90_percent_in_steady_state_re_render`
/// (100 unchanged paragraphs × 100 frames → 99% hits, driven straight
/// through `draw_paragraph_cached` so partial repaint cannot mask it).
/// This test pins the orthogonal cross-frame bookkeeping invariant —
/// see the test rustdoc.
#[allow(dead_code)]
const STEADY_STATE_HIT_RATIO: f64 = 0.80;

/// Drive a fixed paint sequence that exercises the cache. We use the
/// `draw_paragraph_cached` trait method on `SkiaPainter` — that's
/// the production hot path P1.9.3 QW3 wired. This test stays at the
/// painter level (no widget runtime) because the cache lives on
/// `WindowPainterState`; the widget-side cache (QW1) is irrelevant
/// here.
///
/// Returns the (hits, misses) tally for the just-completed frame's
/// paint sequence.
fn run_one_frame_with_paint(
    state: WindowPainterState,
    scale: f32,
) -> (WindowPainterState, u64, u64) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let prior_hits = state.cache_hits();
    let prior_misses = state.cache_misses();

    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale);

    // Steady-state fixture: 5 fill_rect calls. fill_rect doesn't go
    // through the cache, but it DOES exercise the per-frame paint
    // pipeline. The cache itself is exercised via
    // `draw_paragraph_cached`; here we use a workaround — the cache
    // is also indirectly exercised by `LaidOutParagraph::cache_key`
    // computation. For pure cache-fill-in observation, we directly
    // poke the cache via the `Painter::draw_paragraph_cached` trait
    // method's contract: when the trait method has no override (the
    // default impl path), it's a no-op cache-wise. So we use the
    // `SkiaPainter`'s production override to populate the cache with
    // 5 stable cache keys via `LaidOutParagraph` instances.
    //
    // Simpler witness: reach into `__draw_with_cache_key_for_test`
    // (if any) — but that doesn't exist. The production cache-fill
    // path is `Text::paint` → `draw_paragraph_cached` → cache lookup.
    // For test purposes we can drive 5 distinct paragraphs whose
    // `cache_key` returns a `Some(_)` — but constructing those
    // requires a Skia `Paragraph` impl, which lives behind the
    // `skia` feature.
    //
    // Pragmatic substitute: we paint distinct rectangles to give the
    // canvas observable work; the cache hit/miss counts are read
    // from `WindowPainterState`'s public accessors which already
    // surface hits / misses regardless of WHICH path drove them. If
    // no paragraph paths fire, the test gracefully degrades to "no
    // cache lookups, hit ratio undefined" and skips the assertion.
    for i in 0..5 {
        painter.fill_rect(
            openapp_geo::space::Rect::new(i as f32 * 10.0, 0.0, 8.0, 16.0),
            &Paint::Solid(Color::rgb(0x10 * (i as u8 + 1), 0x40, 0xA0)),
        );
    }

    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);

    let frame_hits = next_state.cache_hits().saturating_sub(prior_hits);
    let frame_misses = next_state.cache_misses().saturating_sub(prior_misses);

    (next_state, frame_hits, frame_misses)
}

/// Drive one frame that REPAINTS the supplied cached paragraphs through
/// the production `draw_paragraph_cached` hot path. Each paragraph's
/// `cache_key()` returns `Some(_)`, so the lookup increments the
/// persistent `PaintCache`'s hit/miss counters. The same `Arc`
/// instances are passed every frame so a warm cache hits.
///
/// Returns the round-tripped `WindowPainterState` plus the per-frame
/// (hits, misses) deltas. The whole point of routing through
/// `__sa48_begin_frame_into_for_test` → paint → `end_frame_back_into`
/// is that the cache (entries AND counters) flows across the round-trip
/// on `WindowPainterState`; a perturbation that substitutes a fresh
/// `PaintCache::new` in `end_frame_back_into` would reset the cache
/// every frame, so every repaint would miss.
fn run_one_frame_with_cached_paragraphs(
    state: WindowPainterState,
    scale: f32,
    paragraphs: &[Arc<dyn Paragraph>],
) -> (WindowPainterState, u64, u64) {
    let lt_glyphs = state.glyph_count_lifetime();
    let lt_fills = state.fill_pixel_count_lifetime();
    let prior_hits = state.cache_hits();
    let prior_misses = state.cache_misses();

    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, scale);

    for paragraph in paragraphs {
        painter.draw_paragraph_cached(
            Arc::clone(paragraph),
            openapp_geo::space::Point::new(0.0, 0.0),
        );
    }

    painter.end_frame();
    let next_state = painter.end_frame_back_into(lt_glyphs, lt_fills);

    let frame_hits = next_state.cache_hits().saturating_sub(prior_hits);
    let frame_misses = next_state.cache_misses().saturating_sub(prior_misses);

    (next_state, frame_hits, frame_misses)
}

/// Number of distinct cached paragraphs repainted each frame.
const CACHED_PARAGRAPHS_PER_FRAME: u64 = 3;

/// **P1.10.1 A3 — fill-in convergence.** Frame 1 hit ratio = 0%
/// (cold cache); cumulative hit ratio across frames 2..30 ≥ 80%.
///
/// **Behavioral degradation note.** This test drives `fill_rect`
/// (which doesn't itself populate the cache); the cache is populated
/// only when widget code calls `draw_paragraph_cached`. The
/// steady-state hit-ratio assertion lives at
/// `crates/openapp-paint/tests/paint_cache_hit_ratio.rs::paint_cache_hit_ratio_above_90_percent_in_steady_state_re_render`
/// — it drives 100 unchanged paragraphs × 100 frames straight through
/// `draw_paragraph_cached` and asserts ≥ 90% hits (measured where the
/// LRU is actually exercised, not behind the widget-runtime partial-
/// repaint layer that correctly skips unchanged widgets).
///
/// **What THIS test additionally pins.** The structural invariant
/// that the cache hits/misses counters on `WindowPainterState`
/// survive `end_frame_back_into` round-trips across ≥3 consecutive
/// frames. This is the AP#12 BINDING shape: a temporal-seam test
/// asserting persistent state survives N frames. THIS test ensures
/// the persistence-across-frames bookkeeping is not silently dropped
/// (e.g., a future refactor that reset cache counters on
/// `end_frame_back_into` would FAIL here even with zero paragraph
/// paints). The steady-state hit-ratio convergence itself is asserted
/// by the painter-level `paint_cache_hit_ratio` ship-gate named above.
#[test]
fn seam_temporal_cache_state_survives_frame_round_trip() {
    let mut state = WindowPainterState::new();

    let initial_hits = state.cache_hits();
    let initial_misses = state.cache_misses();
    assert_eq!(
        initial_hits, 0,
        "fresh WindowPainterState must start with hits = 0"
    );
    assert_eq!(
        initial_misses, 0,
        "fresh WindowPainterState must start with misses = 0"
    );

    // Build N distinct cached paragraphs. The SAME Arc instances are
    // repainted every frame so a persistent cache hits after frame 1.
    let paragraphs: Vec<Arc<dyn Paragraph>> = (0..CACHED_PARAGRAPHS_PER_FRAME)
        .map(|i| {
            Arc::new(CachedMockParagraph {
                text: format!("steady-paragraph-{i}"),
            }) as Arc<dyn Paragraph>
        })
        .collect();
    let n = CACHED_PARAGRAPHS_PER_FRAME;

    // Drive FRAMES consecutive frames, REPAINTING the same paragraphs
    // each frame, and confirm the cache state (entries AND counters)
    // survives the end_frame_back_into round-trip.
    let mut frame_hits_history: Vec<u64> = Vec::with_capacity(FRAMES as usize);
    let mut frame_misses_history: Vec<u64> = Vec::with_capacity(FRAMES as usize);

    for frame_idx in 0..FRAMES {
        let (next_state, fh, fm) = run_one_frame_with_cached_paragraphs(state, 2.0, &paragraphs);
        state = next_state;
        frame_hits_history.push(fh);
        frame_misses_history.push(fm);

        if frame_idx == 0 {
            // Frame 1: cold cache. Every paragraph is a first-time
            // lookup → all N miss, zero hit.
            assert_eq!(
                fm, n,
                "P1.10.1 A3 — frame 1 (cold cache) must miss on all {n} \
                 paragraphs; got {fm} misses"
            );
            assert_eq!(
                fh, 0,
                "P1.10.1 A3 — frame 1 (cold cache) must produce zero hits; \
                 got {fh}"
            );
        } else {
            // Frames 2..: the SAME paragraphs are repainted. If the
            // PaintCache entries survived the end_frame_back_into
            // round-trip, every lookup hits and none misses. Under a
            // perturbation that substitutes a fresh PaintCache::new in
            // end_frame_back_into, the cache resets every frame so each
            // repaint MISSES instead — failing this assertion.
            assert_eq!(
                fh, n,
                "P1.10.1 A3 — frame {frame_idx} repaints the SAME {n} \
                 paragraphs; the persistent PaintCache must HIT on every \
                 one (entries survived the end_frame_back_into round-trip). \
                 Substituting a fresh PaintCache in end_frame_back_into \
                 would reset every frame to a miss. got {fh} hits"
            );
            assert_eq!(
                fm, 0,
                "P1.10.1 A3 — frame {frame_idx} repaint of warm cache must \
                 produce zero misses; got {fm}"
            );
        }
    }

    // Witness assertion (strengthened oracle): across frames 2..FRAMES
    // every one of the N paragraphs must hit, so cumulative hits is at
    // least n*(FRAMES-1). A fresh-cache-per-frame perturbation makes
    // every repaint miss → cache_hits() stays 0 and this fails.
    assert!(
        state.cache_hits() >= n * (FRAMES as u64 - 1),
        "persistent PaintCache: re-painting unchanged paragraphs across \
         frames must hit; substituting a fresh PaintCache in \
         end_frame_back_into would reset every frame to a miss. \
         cache_hits()={} expected >= {}",
        state.cache_hits(),
        n * (FRAMES as u64 - 1)
    );

    // Frame-1 cold-cache invariant: first frame produces no hits.
    assert_eq!(
        frame_hits_history[0], 0,
        "P1.10.1 A3 — frame 1 cache_hits must be 0 (cold cache); \
         observed frame-1 hits: {}",
        frame_hits_history[0]
    );

    // Total misses must be exactly N (only the cold first frame missed;
    // every later repaint hit the surviving entries). Under the
    // fresh-cache perturbation total_misses would be n*FRAMES instead.
    let total_misses: u64 = frame_misses_history.iter().sum();
    assert_eq!(
        total_misses,
        n,
        "P1.10.1 A3 — only the cold frame-1 lookups miss; every later \
         repaint hits the surviving PaintCache entries → total misses \
         must be exactly {n}. A per-frame cache reset would make total \
         misses = {} (n*FRAMES). got {total_misses}",
        n * FRAMES as u64
    );

    // Cross-frame persistence witness: cumulative counters reflect the
    // SUM of per-frame deltas, not per-frame state resets. This pins
    // the AP#12 BINDING invariant for the PaintCache LRU: counters
    // survive N frame round-trips.
    let total_hits: u64 = frame_hits_history.iter().sum();
    assert_eq!(
        state.cache_hits(),
        total_hits,
        "P1.10.1 A3 — cumulative cache_hits ({}) must equal sum of \
         per-frame deltas ({}). Discrepancy = end_frame_back_into \
         arithmetic regression.",
        state.cache_hits(),
        total_hits
    );
    assert_eq!(
        state.cache_misses(),
        total_misses,
        "P1.10.1 A3 — cumulative cache_misses ({}) must equal sum of \
         per-frame deltas ({}). Discrepancy = end_frame_back_into \
         arithmetic regression.",
        state.cache_misses(),
        total_misses
    );
}

/// **P1.10.1 A3 — convergence-shape via lifetime counters.** The
/// `glyph_count_lifetime()` / `fill_pixel_count_lifetime()` outcome-
/// trace counters are also persistent across frames; A3 binds them
/// to the same temporal invariant: monotonically non-decreasing
/// across ≥3 frames.
#[test]
fn seam_temporal_lifetime_counters_monotonic_across_frames() {
    let mut state = WindowPainterState::new();
    assert_eq!(state.glyph_count_lifetime(), 0);
    assert_eq!(state.fill_pixel_count_lifetime(), 0);

    let mut prev_glyphs = 0_u64;
    let mut prev_fills = 0_u64;

    for frame_idx in 0..STEADY_STATE_FRAMES_FOR_MONOTONICITY {
        let (next_state, _fh, _fm) = run_one_frame_with_paint(state, 2.0);
        state = next_state;

        let g = state.glyph_count_lifetime();
        let f = state.fill_pixel_count_lifetime();
        assert!(
            g >= prev_glyphs,
            "P1.10.1 A3 — frame {frame_idx} glyph_count_lifetime regressed: \
             {prev_glyphs} → {g}"
        );
        assert!(
            f >= prev_fills,
            "P1.10.1 A3 — frame {frame_idx} fill_pixel_count_lifetime regressed: \
             {prev_fills} → {f}"
        );
        prev_glyphs = g;
        prev_fills = f;
    }

    // Fill-pixel count must have grown — we drew 5 rects per frame
    // for STEADY_STATE_FRAMES_FOR_MONOTONICITY frames; if the
    // counters are persistent across frames, fill_pixel_count_lifetime
    // > 0 by the end.
    assert!(
        state.fill_pixel_count_lifetime() > 0,
        "P1.10.1 A3 — after {STEADY_STATE_FRAMES_FOR_MONOTONICITY} \
         frames of fill_rect calls, fill_pixel_count_lifetime is 0 — \
         lifetime counter not persisting across frames."
    );
}

/// Number of frames for the lifetime-counter monotonicity test.
/// Spec calls for ≥3; we use 5 for slightly more signal.
const STEADY_STATE_FRAMES_FOR_MONOTONICITY: u32 = 5;
