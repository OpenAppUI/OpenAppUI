//! **C1 (runtime-effect fill) — compile-once caching persists ACROSS frames
//! (GradientCache precedent).**
//!
//! The whole point of the [`openapp_paint::EffectCache`] is that an SkSL source
//! compiles ONCE and is reused — not just across the many rects of one frame,
//! but across frames, exactly like `GradientCache` (moved in/out of the
//! per-frame painter via `WindowPainterState`). This drives two consecutive
//! persistent test frames against ONE `WindowPainterState` and asserts:
//!   - frame 1 MISSES (compiles) → `miss_count == 1`, `hit_count == 0`, one
//!     cached entry;
//!   - frame 2 HITS (reuses) → `hit_count == 1`, still one cached entry, miss
//!     count unchanged.
//!
//! **Band-aid immunity.** If the effect cache were rebuilt per frame (not
//! carried on `WindowPainterState`), frame 2 would MISS again — `hit_count`
//! would stay 0 and `miss_count` would be 2 — failing both assertions.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, EffectParams, Painter, SkiaPainter, WindowPainterState};

const SKSL: &str = "half4 main(float2 c) { return half4(1.0, 0.0, 0.0, 1.0); }";

fn effect_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(4.0, 4.0),
        size: Size {
            width: 40.0,
            height: 40.0,
        },
    }
}

fn params() -> EffectParams {
    // No uniforms (uniform_size == 0), so the effect always builds.
    EffectParams::new(SKSL, vec![], Color::rgba(0x80, 0x80, 0x80, 0xFF))
}

#[test]
fn effect_source_compiles_once_and_hits_next_frame() {
    let mut state = WindowPainterState::for_test_raster((64, 64));

    // ── Frame 1: first use → compile (miss) ──────────────────────────────────
    {
        let mut painter: SkiaPainter<'static> =
            SkiaPainter::begin_test_frame_into(state, (64, 64), 1.0, Color::rgba(0, 0, 0, 0xFF));
        painter.fill_rect_effect(effect_rect(), &params());
        state = painter.end_test_frame_into();
    }
    assert_eq!(
        state.effect_cache().miss_count(),
        1,
        "frame 1 must MISS (compile the SkSL once)"
    );
    assert_eq!(state.effect_cache().hit_count(), 0, "frame 1 must not hit");
    assert_eq!(
        state.effect_cache().len(),
        1,
        "the compiled effect must be cached"
    );

    // ── Frame 2: same source → cache HIT, no recompile ───────────────────────
    {
        let mut painter: SkiaPainter<'static> =
            SkiaPainter::begin_test_frame_into(state, (64, 64), 1.0, Color::rgba(0, 0, 0, 0xFF));
        painter.fill_rect_effect(effect_rect(), &params());
        state = painter.end_test_frame_into();
    }
    assert_eq!(
        state.effect_cache().hit_count(),
        1,
        "frame 2 must HIT the cache carried across frames on WindowPainterState"
    );
    assert_eq!(
        state.effect_cache().miss_count(),
        1,
        "frame 2 must NOT recompile — miss count stays at 1"
    );
    assert_eq!(
        state.effect_cache().len(),
        1,
        "still exactly one cached effect"
    );
}
