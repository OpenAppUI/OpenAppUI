//! P4.13 COVERAGE probe — a custom non-black, non-red glyph color
//! (saturated BLUE) survives the full production Runtime paint path and
//! reaches the framebuffer as a blue-dominant glyph pixel.
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. Positive-path CORRECTNESS: prove that an explicit
//! `text("ABC").color(blue)` builder color is packed into the cached
//! `Paragraph`'s fingerprint, drawn by `Skia::set_color`, walked by the
//! production `Runtime::paint`, and rastered to the real
//! `HeadlessHarness` framebuffer as a pixel whose BLUE channel clearly
//! dominates RED and GREEN. The observable is read back through the same
//! `Surface::read_pixels` explicit-RGBA8888 path the golden harness uses.
//!
//! # Seam (re-derived on this worktree — phase4.13-tests)
//!
//!   `text("ABC").color(Color::rgb(20,40,220)).font_size(28)`
//!     → `Text::color` builder       (crates/openapp-widgets/src/text.rs:248)
//!   `WidgetApp::new(Box::new(text(...)))`
//!     → `HeadlessHarness::new(app, size)`   (crates/openapp-platform/src/headless.rs:259)
//!     → `HeadlessHarness::tick()`           (headless.rs:486)
//!       → `App::draw(MAIN, &mut SkiaPainter, size)`
//!         → `Runtime::layout` (tight root viewport) → leaf flex placement
//!         → `Runtime::paint` → `paint_subtree`
//!           → `Text::paint`                 (crates/openapp-widgets/src/text.rs)
//!             → `with_cached_paragraph(content, theme)` — the COLOR is part
//!                of the cache fingerprint (text.rs:433-439), so a cache that
//!                ignored color would return a black paragraph here.
//!             → `build_paragraph` → Skia `set_color` (openapp-text layout.rs:228-234)
//!             → `painter.draw_paragraph_cached(arc, bounds.origin)` →
//!                glyph pixels on the harness's owned `skia_safe::Surface`.
//!       → `framebuffer_rgba` / `pixel_at`  (headless.rs:618 / :640)
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! Scanning the painted region for a glyph pixel whose BLUE channel
//! exceeds RED and GREEN each by a clear delta (≥ 30, to absorb the
//! anti-alias blend toward the background) — and which is itself
//! non-trivially bright — proves the explicit blue color survived BOTH
//! the cache fingerprint AND the full Runtime paint→raster. If the color
//! were dropped (paint falls back to theme/black, or the cache keys only
//! on content and returns a black paragraph), no blue-dominant pixel
//! would exist: every glyph pixel would be ~neutral (R≈G≈B) and the
//! assertion fires RED. So the assertion is not trivially true.
//!
//! A cross-check also confirms the dominant-blue glyph pixel is NOT just
//! the (potentially colored) window background: the background is sampled
//! from a far corner and the witnessed pixel must differ from it.
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. GREEN if the feature works. If it FAILS it has
//! surfaced a NEW bug (custom color lost across the cache fingerprint or
//! the Runtime paint/raster) — a VALID RED witness. The probe does NOT
//! weaken assertions, `#[ignore]`, or band-aid to force a status either
//! way.
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! `crates/openapp-widgets/tests/seam_9/seam_p3_7_10_text_a11y_and_paint.rs`
//! samples a BLACK (dark-pixel) and a RED-dominant glyph, but ONLY via
//! `render_text_with_color` — a DIRECT offscreen Skia surface helper
//! (`build_test_painter` + a hand-built `PaintCtx`), which BYPASSES the
//! production `Runtime` AND the per-window paint cache. It never drives
//! `HeadlessHarness` / `Runtime::paint`, and never tests a BLUE hue. This
//! probe is the missing THIRD hue AND the full-Runtime path (cache
//! fingerprint + `draw_paragraph_cached` LRU + raster). No existing test
//! asserts a blue-dominant glyph pixel through `HeadlessHarness`.
//!
//! # Anchors (re-derived by grep on this worktree)
//!
//! - `Text::color` builder: crates/openapp-widgets/src/text.rs:248.
//! - color packed into the cache fingerprint: text.rs:433-439
//!   (`with_cached_paragraph`).
//! - Skia `set_color`: crates/openapp-text/src/layout.rs:228-234.
//! - `HeadlessHarness`: crates/openapp-platform/src/headless.rs:196;
//!   `new` (:259), `tick` (:486), `framebuffer_rgba` (:618),
//!   `pixel_at` (:640).
//! - `Color::rgb`: crates/openapp-paint/src/color.rs:13.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). Comfortably large so the single short
/// label paints a dense glyph band well clear of the corners, and there
/// is no flex-shrink height crush (one line ≪ the viewport height).
const WIN_W: f32 = 400.0;
const WIN_H: f32 = 160.0;

/// Body font size — large enough that the glyph strokes are several
/// pixels thick, so interior (fully-inked) pixels exist that carry the
/// glyph color undiluted by anti-alias edge blending.
const FONT_SIZE: f32 = 28.0;

/// The label. Three solid uppercase letters give a dense, easily
/// detected ink band.
const LABEL: &str = "ABC";

/// The explicit glyph color: a SATURATED BLUE — clearly distinct from
/// black (the theme default), from red (the existing offscreen-helper
/// override hue), and from any plausible window background. Low R/G,
/// high B.
const GLYPH_R: u8 = 20;
const GLYPH_G: u8 = 40;
const GLYPH_B: u8 = 220;

/// Minimum per-channel margin by which the BLUE channel must exceed both
/// RED and GREEN for a pixel to count as "blue-dominant". 30 absorbs the
/// anti-alias blend toward the background while staying far above
/// readback noise.
const DOMINANCE_DELTA: i32 = 30;

/// A glyph pixel's blue channel must be at least this bright to count —
/// rules out a near-background pixel that is only marginally blue-tinted.
const BLUE_FLOOR: u8 = 60;

/// Tolerance for "is this pixel the (theme) background?" — small because
/// the window-clear is a solid fill.
const BG_TOLERANCE: i32 = 8;

#[test]
fn text_blue_color_reaches_pixels_through_runtime() {
    on_main(|| {
        // ── Build the production-shape body + harness. ───────────────
        let widget = || {
            WidgetApp::root(
                text(LABEL)
                    .font_size(FONT_SIZE)
                    .color(Color::rgb(GLYPH_R, GLYPH_G, GLYPH_B)),
            )
        };
        let app = WidgetApp::new(widget);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIN_W,
                height: WIN_H,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Drive a couple frames: the first carries registration-time
        // side-effects + the first cache MISS (the closure runs,
        // packing the blue color into the cached Paragraph); the second
        // is the steady-state paint exercising the cache HIT path.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();

        // Sample the theme background from a far corner the short single
        // line of text never reaches (top-right corner).
        let bg = harness.pixel_at(pw - 2, 1);

        let rgba = harness.framebuffer_rgba();
        let row_bytes = (pw as usize) * 4;

        // ── Scan the whole framebuffer for a blue-dominant glyph pixel. ─
        //
        // We track diagnostics (the most-blue-dominant sample seen) so a
        // RED failure names exactly what arrived — distinguishing "color
        // dropped to black/neutral" from "color partially applied".
        let mut found: Option<[u8; 4]> = None;
        let mut best_blue_margin = i32::MIN; // max over min(b-r, b-g)
        let mut best_sample = [0u8, 0u8, 0u8, 0u8];

        for y in 0..ph {
            for x in 0..pw {
                let off = (y as usize) * row_bytes + (x as usize) * 4;
                let r = rgba[off] as i32;
                let g = rgba[off + 1] as i32;
                let b = rgba[off + 2] as i32;
                let a = rgba[off + 3];

                // Distinct from the background on some channel — i.e. an
                // actual painted glyph pixel, not the cleared backdrop.
                let distinct = (r - bg[0] as i32).abs() > BG_TOLERANCE
                    || (g - bg[1] as i32).abs() > BG_TOLERANCE
                    || (b - bg[2] as i32).abs() > BG_TOLERANCE;

                let blue_margin = (b - r).min(b - g);
                if blue_margin > best_blue_margin {
                    best_blue_margin = blue_margin;
                    best_sample = [r as u8, g as u8, b as u8, a];
                }

                // Blue-dominant: B exceeds R AND G each by ≥ DELTA, B is
                // non-trivially bright, AND the pixel is a painted glyph
                // (distinct from the background).
                if distinct
                    && (b - r) >= DOMINANCE_DELTA
                    && (b - g) >= DOMINANCE_DELTA
                    && (b as u8) >= BLUE_FLOOR
                {
                    found = Some([r as u8, g as u8, b as u8, a]);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }

        let px = found.unwrap_or_else(|| {
            panic!(
                "[probe cov:text_color_blue — blue NOT reached] no blue-dominant glyph \
                 pixel found anywhere in the {pw}x{ph} framebuffer. The explicit \
                 .color(rgb({GLYPH_R},{GLYPH_G},{GLYPH_B})) did NOT survive the full \
                 production path. Most blue-leaning sample seen was (r,g,b,a)={best_sample:?} \
                 with min(b-r,b-g)={best_blue_margin} (need ≥{DOMINANCE_DELTA}); background \
                 corner = {bg:?}. \
                 If best margin ≈ 0 (r≈g≈b), the glyph painted NEUTRAL (black/theme) — the \
                 color was dropped EITHER by the cache fingerprint (text.rs:433-439, if it \
                 keyed on content only and returned a black Paragraph) OR by Text::paint \
                 falling back to theme color OR by Skia set_color (openapp-text \
                 layout.rs:228-234) never receiving it. If best margin is positive but \
                 below {DOMINANCE_DELTA}, the color is partially applied (likely an \
                 anti-alias-only trace) — investigate the cached-Paragraph color packing."
            )
        });

        // ── Cross-check: the witnessed pixel is genuinely a GLYPH, not
        //    the background. (Redundant with `distinct` above, but pins
        //    the contract explicitly so a future bg color that happened
        //    to be blue can't masquerade as a glyph hit.) ─────────────
        let differs_from_bg = (px[0] as i32 - bg[0] as i32).abs() > BG_TOLERANCE
            || (px[1] as i32 - bg[1] as i32).abs() > BG_TOLERANCE
            || (px[2] as i32 - bg[2] as i32).abs() > BG_TOLERANCE;
        assert!(
            differs_from_bg,
            "[probe cov:text_color_blue] the blue-dominant pixel {px:?} must differ from \
             the window background {bg:?} — i.e. it is a painted GLYPH pixel, not a blue \
             backdrop. If they coincide, the witness is sampling the window-clear, not the \
             text ink."
        );

        // ── The load-bearing assertion: BLUE dominates R and G. ──────
        let b_minus_r = px[2] as i32 - px[0] as i32;
        let b_minus_g = px[2] as i32 - px[1] as i32;
        assert!(
            b_minus_r >= DOMINANCE_DELTA && b_minus_g >= DOMINANCE_DELTA && px[2] >= BLUE_FLOOR,
            "[probe cov:text_color_blue] the painted glyph pixel {px:?} must be \
             blue-dominant: B−R={b_minus_r} and B−G={b_minus_g} must each be \
             ≥{DOMINANCE_DELTA}, and B={} must be ≥{BLUE_FLOOR}. This proves the explicit \
             .color(blue) traversed the cache fingerprint + Runtime paint + raster to the \
             real framebuffer (vs a neutral black/theme fallback).",
            px[2]
        );
    });
}
