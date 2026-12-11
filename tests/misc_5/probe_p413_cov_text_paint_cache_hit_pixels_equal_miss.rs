//! # P4.13 COVERAGE — text/paint: cache-HIT path renders PIXEL-IDENTICAL
//! glyphs to the cache-MISS path.
//!
//! ## What this probe pins (and why it is NOT a duplicate)
//!
//! `SkiaPainter::draw_paragraph_cached` (skia/painter.rs:1713) has THREE
//! arms keyed on `Paragraph::cache_key()`:
//!
//! 1. `Some(key)` + cache **miss** → paints the supplied paragraph via
//!    `self.draw_paragraph(&*paragraph, origin)`, THEN inserts the `Arc`
//!    under `key` for next-frame reuse.
//! 2. `Some(key)` + cache **hit** → paints via the *cached* entry
//!    (`cached.paint(self, origin)`) and bumps `cache_hits`. **The supplied
//!    paragraph is NOT painted; the cached Arc is.**
//! 3. `None` → cache-bypass; falls through to `draw_paragraph`.
//!
//! Existing coverage:
//!   - `paint_cache_hit_ratio.rs` exercises arm 1/2 but with a
//!     `MockParagraph` whose `paint()` is a **no-op** — it asserts only the
//!     `cache_hits` / `cache_misses` **counters**, never a single pixel.
//!   - `draw_paragraph_cached_none_bypass_equiv.rs` covers **arm 3** only
//!     (cache_key `None`), with a rect-drawing fixture, not real glyphs.
//!
//! Neither asserts that the **cache-HIT arm (#2) produces correct GLYPH
//! PIXELS identical to the MISS arm (#1)**. A regression where the HIT arm
//! skipped, offset, or re-shaped the draw (e.g. painted the *supplied*
//! Arc's stale/blank state instead of the cached entry, or no-op'd because
//! "the cache already has it") would pass both existing tests yet corrupt
//! the screen on every steady-state frame. This probe closes that gap with
//! a real pixel oracle.
//!
//! ## Seam
//!
//! `openapp_text::LaidOutParagraph::from_simple_string` (paragraph.rs:154)
//! is a real, glyph-emitting `Paragraph` whose `cache_key()` returns
//! `Some(..)` (stamped at construction, paragraph.rs:195) — so feeding it
//! to `draw_paragraph_cached` exercises arms 1 then 2. Its `paint()`
//! reaches the Skia canvas via `Painter::skia_scope` and actually rasters
//! glyphs (paragraph.rs:669).
//!
//! ## Method (positive-path correctness witness)
//!
//! Single shared `Arc<dyn Paragraph>` painted into TWO persistent
//! `SkiaPainter`s over equal raster surfaces:
//!
//!   - **Painter A (MISS-only reference):** opaque white fill → paint the
//!     Arc once (cache miss) → drain → read pixels. Asserts `misses == 1`,
//!     `hits == 0` so we KNOW frame A came from the miss arm.
//!   - **Painter B (persistent; MISS then HIT):** opaque white fill →
//!     paint the Arc (miss; fills the cache) → re-fill white (erase the
//!     miss-frame glyph) → paint the SAME Arc again (HIT) → drain → read
//!     pixels. The drained surface therefore carries ONLY the HIT-frame
//!     glyph over white. Asserts `hits` rose by ≥1 across the second paint
//!     (the reuse actually fired).
//!
//! Then: MAE ≈ 0 between A (miss render) and B (hit render) over the full
//! frame, plus a non-blank floor (the HIT frame actually inked glyphs, so
//! the equality is not the degenerate "two blank surfaces" false-green).
//!
//! ## Expected
//!
//! GREEN if the cache-HIT arm renders identically to the MISS arm
//! (correct behavior). If it FAILS — hit-frame glyphs differ from the
//! miss-frame, or the hit frame is blank — that is a NEW pixel-correctness
//! defect in the cache reuse path (kept as an honest RED witness; not
//! fixed, not weakened, not ignored).
//!
//! Font rasterization is host-dependent, but BOTH renders use the SAME
//! glyph source on the SAME host within one process, so a per-pixel
//! equality (MAE ≈ 0) is the correct, host-independent oracle here — we
//! compare a miss-render against a hit-render of the identical paragraph,
//! not against a committed golden.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Paragraph, SkiaPainter};
use openapp_text::LaidOutParagraph;
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

/// Surface size (px). Generous so the short label paints a dense glyph
/// band well clear of the edges and the opaque-white clear is unambiguous.
const W: i32 = 256;
const H: i32 = 96;

/// Font size — thick enough that interior (fully-inked) glyph pixels exist
/// and the ink band is large enough to make a HIT-vs-MISS divergence
/// glaring under the MAE compare.
const FONT_SIZE: f32 = 40.0;

/// Dense, solid uppercase letters give an easily detected, near-black ink
/// band over the white clear.
const LABEL: &str = "OPEN";

/// Paint origin (px). Pulled in from the top-left so the laid-out single
/// line sits comfortably inside the surface.
const ORIGIN: openapp_geo::space::Point<openapp_geo::space::Committed> =
    openapp_geo::space::Point::new(16.0, 16.0);

/// Opaque white background. Solid + opaque so the drained surface is
/// fully-defined (no premultiplied-alpha ambiguity in the compare) and the
/// near-black glyph ink contrasts hard against it.
fn white() -> Paint {
    Paint::Solid(Color::rgba(255, 255, 255, 255))
}

/// Allocate a fresh opaque raster surface of `W`×`H`.
fn fresh_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    surfaces::raster(&info, None, None).expect("raster surface allocation")
}

/// Build the single shared, glyph-emitting paragraph. `from_simple_string`
/// stamps a `Some(cache_key)` so `draw_paragraph_cached` takes the
/// cache-aware (miss → hit) arms, not the `None` bypass arm.
fn build_paragraph() -> Arc<dyn Paragraph> {
    let para = LaidOutParagraph::from_simple_string(
        LABEL,
        FONT_SIZE,
        Color::rgb(0x10, 0x10, 0x10),
        openapp_geo::LayoutDirection::Ltr,
    );
    // Fixture self-check: the cache-aware arm only engages when the key is
    // Some. If this ever regresses to None the probe would silently test
    // the wrong arm — assert it up front.
    assert!(
        para.cache_key().is_some(),
        "fixture invariant: from_simple_string must stamp a Some(cache_key) \
         so draw_paragraph_cached exercises the miss→hit arms (not the None bypass)"
    );
    #[allow(clippy::arc_with_non_send_sync)]
    let arc: Arc<dyn Paragraph> = Arc::new(para);
    arc
}

/// Read a test-mode painter's surface back as canonical RGBA8 bytes.
/// Reads counters BEFORE draining (drain consumes the painter).
fn drain_to_rgba(painter: SkiaPainter<'static>) -> Vec<u8> {
    let mut surface =
        drain_test_painter(painter).expect("test-mode painter must yield its surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "surface readback (RGBA8888) must succeed");
    rgba
}

/// Count pixels whose RGB is meaningfully darker than the white clear —
/// i.e. glyph ink. A pixel counts as ink if any channel dips below 220.
fn ink_pixel_count(rgba: &[u8]) -> usize {
    rgba.chunks_exact(4)
        .filter(|px| px[0] < 220 || px[1] < 220 || px[2] < 220)
        .count()
}

/// Mean absolute per-channel error between two equal-length RGBA buffers,
/// over the full frame, in [0, 255].
fn mae(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len(), "buffers must be the same length");
    let sum: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| (x as i32 - y as i32).unsigned_abs() as u64)
        .sum();
    sum as f64 / a.len() as f64
}

/// Max absolute per-channel delta between two equal-length RGBA buffers.
fn max_channel_delta(a: &[u8], b: &[u8]) -> u8 {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| (x as i32 - y as i32).unsigned_abs() as u8)
        .max()
        .unwrap_or(0)
}

/// **P4.13 cov — cache-HIT pixels equal cache-MISS pixels.**
///
/// The cache reuse (arm #2 of `draw_paragraph_cached`) must render the
/// same glyphs as the first-render miss (arm #1). Positive-path
/// correctness witness for the HIT path.
#[test]
fn paint_cache_hit_renders_pixel_identical_glyphs_to_miss() {
    let para = build_paragraph();

    // ── Painter A: MISS-only reference render. ───────────────────────
    let mut painter_a = build_test_painter(fresh_surface());
    painter_a.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &white(),
    );
    painter_a.draw_paragraph_cached(Arc::clone(&para), ORIGIN);
    // This painter has done exactly one cache lookup: a miss.
    assert_eq!(
        painter_a.cache_misses(),
        1,
        "reference painter A must record exactly one cache MISS (got hits={} misses={})",
        painter_a.cache_hits(),
        painter_a.cache_misses(),
    );
    assert_eq!(
        painter_a.cache_hits(),
        0,
        "reference painter A must record ZERO cache hits — frame A is the pure MISS render"
    );
    let rgba_miss = drain_to_rgba(painter_a);

    // ── Painter B: MISS (fill cache) then HIT (reuse) on one painter. ─
    let mut painter_b = build_test_painter(fresh_surface());

    // Frame 1: white clear + paint → cache MISS (populates the LRU).
    painter_b.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &white(),
    );
    painter_b.draw_paragraph_cached(Arc::clone(&para), ORIGIN);
    let hits_after_miss = painter_b.cache_hits();
    let misses_after_miss = painter_b.cache_misses();
    assert_eq!(
        misses_after_miss, 1,
        "painter B frame 1 must be a cache MISS that fills the LRU"
    );
    assert_eq!(
        hits_after_miss, 0,
        "painter B frame 1 must not register a hit"
    );

    // Frame 2: re-clear (erase the miss-frame glyph so the drained
    // surface carries ONLY the hit-frame draw), then paint the SAME Arc
    // → cache HIT (arm #2 paints via the cached entry).
    painter_b.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &white(),
    );
    painter_b.draw_paragraph_cached(Arc::clone(&para), ORIGIN);
    let hits_after_hit = painter_b.cache_hits();

    // The reuse must actually have fired: cache_hits rose across frame 2.
    assert!(
        hits_after_hit > hits_after_miss,
        "the cache-HIT arm must fire on the second paint of the same paragraph \
         (cache_hits {hits_after_miss} → {hits_after_hit}); if it did not rise, the \
         hit path never executed and this probe is not exercising the seam"
    );

    let rgba_hit = drain_to_rgba(painter_b);

    // ── Non-blank floor: both renders actually inked glyphs. ─────────
    let miss_ink = ink_pixel_count(&rgba_miss);
    let hit_ink = ink_pixel_count(&rgba_hit);
    assert!(
        miss_ink > 0,
        "MISS render must contain glyph ink (got {miss_ink} ink pixels) — \
         otherwise the equality below is a degenerate blank-vs-blank false-green"
    );
    assert!(
        hit_ink > 0,
        "HIT render must contain glyph ink (got {hit_ink} ink pixels); a blank \
         hit frame would mean the cache-HIT arm skipped the draw"
    );

    // ── Pixel-correctness oracle: HIT == MISS. ───────────────────────
    // Same glyph source, same host, same process: a correct HIT arm
    // reproduces the MISS render bit-for-bit (Skia text rasterization is
    // deterministic for an identical laid-out paragraph). We assert a hard
    // MAE≈0 AND a tight max-channel ceiling so a real divergence (skipped
    // draw, wrong origin, stale Arc) cannot hide under an averaged-out MAE.
    let frame_mae = mae(&rgba_miss, &rgba_hit);
    let frame_max = max_channel_delta(&rgba_miss, &rgba_hit);
    assert!(
        frame_mae <= 0.01,
        "cache-HIT render must be pixel-identical to the cache-MISS render \
         (MAE over {W}×{H} = {frame_mae}, max channel delta = {frame_max}, \
         miss_ink={miss_ink} hit_ink={hit_ink}). A nonzero MAE means the cached \
         Arc reuse corrupted/offset/skipped the glyph draw on the hit frame."
    );
    assert!(
        frame_max == 0,
        "cache-HIT render must be byte-exact vs MISS (max channel delta = {frame_max}); \
         any per-pixel difference is a hit-path corruption witness"
    );
}
