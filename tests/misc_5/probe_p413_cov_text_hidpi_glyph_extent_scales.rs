//! P4.13 COVERAGE probe — Hi-DPI: a single `Text` painted through the
//! production runtime at `scale_factor = 2.0` has its GLYPH INK physical
//! extent ~2× the same `Text` at `scale_factor = 1.0`.
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. Positive-path CORRECTNESS: prove that the per-frame
//! `canvas.scale(scale, scale)` applied at `begin_frame_into` actually
//! MAGNIFIES the rasterized glyph — not merely doubles the framebuffer
//! dimensions. A pipeline that doubled only the surface size but failed
//! to scale the canvas (or that drew the paragraph at logical metrics
//! into the bigger surface) would leave the glyph ink the SAME physical
//! size at both scales (ratio ~1.0); a correct pipeline magnifies the
//! ink ~2× (ratio ~2.0).
//!
//! The observable is the **physical bounding box of the glyph (non-
//! background) pixels** — its width and height — measured at scale 1.0
//! and again at scale 2.0, both read back through the real paint/raster
//! pipeline via `HeadlessHarness`. The assertion is on the RELATIVE
//! ratio of the extents, so it is host-font-independent (we never assert
//! a specific glyph size, only that doubling the scale ~doubles the ink).
//!
//! # Seam (re-derived on this worktree — phase4.13-tests)
//!
//!   `WidgetApp::new(Box::new(text(LABEL).font_size(F)))`
//!     → `HeadlessHarness::with_scale_factor(app, size, scale)`
//!         (crates/openapp-platform/src/headless.rs:267 — physical surface
//!          sized `(size.w * scale, size.h * scale)`)
//!     → `HeadlessHarness::tick()`  (headless.rs:486)
//!       → `App::draw(MAIN, &mut SkiaPainter, logical_size)`
//!         → `SkiaPainter` begin-frame `canvas.scale(scale, scale)`
//!            (crates/openapp-paint/src/skia/painter.rs:866 — the once-per
//!             -frame logical→physical magnification)
//!         → `Runtime::layout` (tight LOGICAL root viewport) → flex
//!         → `Runtime::paint` → `paint_subtree` → `Text::paint`
//!            (crates/openapp-widgets/src/text.rs:558) →
//!            `draw_paragraph_cached(arc, bounds.origin)` — the paragraph
//!            is shaped at LOGICAL metrics and the canvas scale magnifies
//!            the raster.
//!       → glyph pixels on the harness's owned `skia_safe::Surface`
//!         (physical px), read back via `framebuffer_rgba` (headless.rs:618).
//!
//! NOTE on the harness scale path: the app is constructed with the SAME
//! logical `size` at both scales; only the harness `scale_factor` and the
//! physical surface differ. Per headless `tick` (headless.rs:486-540) the
//! production `SkiaPainter` is built over the (scaled) surface and the
//! per-frame `canvas.scale` is what magnifies the ink — exactly the
//! production `begin_frame_into` contract (painter.rs:866). This is the
//! same construction `tests/v23_todo_macos_edge_cases.rs` Observation 11
//! uses, but THAT test never measures glyph ink — see DEDUP.
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! Render the SAME `Text` twice, once per scale, and measure the glyph
//! ink bounding-box extent (max_x − min_x, max_y − min_y of non-background
//! pixels) in PHYSICAL px each time. Assert:
//!
//!   1. **Horizontal ink doubles.** `extent_x@2.0 / extent_x@1.0 ∈
//!      [1.7, 2.3]`.
//!   2. **Vertical ink doubles.** `extent_y@2.0 / extent_y@1.0 ∈
//!      [1.7, 2.3]`.
//!
//! Both would FAIL if the pipeline doubled only the framebuffer but did
//! not magnify the glyph (ratio ~1.0), OR if the glyph were drawn at
//! physical-but-unscaled metrics. Neither assertion is trivially true:
//! they pin a SPECIFIC ~2× relationship between two independent renders.
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. If hi-DPI glyph magnification works, it is GREEN.
//! If it FAILS, it has surfaced a NEW bug (the canvas scale doesn't reach
//! the rasterized glyph) — a VALID RED witness. The probe does NOT weaken
//! its bands, `#[ignore]`, or band-aid to force GREEN. Either outcome is a
//! legitimate committed probe.
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! `tests/v23_todo_macos_edge_cases.rs` Observation 11 builds a
//! `with_scale_factor(2.0)` harness but asserts ONLY (a) physical
//! framebuffer doubling and (b) the theme-cascade BACKGROUND color at
//! doubled coords — it never measures glyph ink. Probe T8
//! (`crates/openapp-paint/tests/misc_2/probe_p413_scale_single_application.rs`)
//! and `seam_temporal_scale_factor_lifecycle.rs` assert the canvas MATRIX
//! scale value, with no glyphs rendered. `probe_p413_cov_text_align_center
//! _centroid.rs` measures an ink CENTROID but only at scale 1.0, single
//! scale. NO existing test measures glyph-ink EXTENT across two scales or
//! asserts the extent RATIO. This probe is unique.
//!
//! # Anchors (re-derived by grep on this worktree)
//!
//! - `HeadlessHarness::with_scale_factor`: headless.rs:267;
//!   `framebuffer_rgba`: :618; `physical_size`: :327; `pixel_at`: :640;
//!   per-frame theme pre-clear in `tick`: :486-496.
//! - per-frame `canvas.scale(scale, scale)`: openapp-paint
//!   skia/painter.rs:866 (begin-frame magnification).
//! - `Text::paint` → `draw_paragraph_cached(arc, origin)`:
//!   crates/openapp-widgets/src/text.rs:558.
//! - `text()` builder + `font_size`: text.rs (builder surface);
//!   reachable via `openapp::prelude::*`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (LOGICAL px). The same logical size is used at both
/// scales — only the harness `scale_factor` (and thus the physical
/// surface) differs. Wide + tall enough that a single short label paints
/// well inside the frame at BOTH scales (at scale 2.0 the physical frame
/// is 2× this, and the magnified glyph must still fit).
const WIN_W: f32 = 400.0;
const WIN_H: f32 = 160.0;

/// Body font size — large enough that the glyph ink is a dense, robustly
/// measurable bbox at scale 1.0 (so the ratio at scale 2.0 is meaningful).
const FONT_SIZE: f32 = 32.0;

/// A short all-caps label: wide, dense, no descenders dominating, so the
/// ink bbox is stable and the horizontal extent is substantial.
const LABEL: &str = "WIDE GLYPHS";

/// Background tolerance — the window-clear is a solid theme fill.
const BG_TOLERANCE: u8 = 6;

/// Lower/upper bands for the "did it ~double?" ratio. Generous enough to
/// absorb sub-pixel AA/hinting differences between the 1× and 2× rasters
/// (anti-aliased edges add a fractional ink pixel at each extreme), tight
/// enough that a ratio of ~1.0 (no magnification) or ~4.0 (double-applied
/// scale) clearly FAILS.
const RATIO_LO: f32 = 1.7;
const RATIO_HI: f32 = 2.3;

/// Render `LABEL` once at `scale` and return the glyph-ink bounding-box
/// extent in PHYSICAL px as `(extent_x, extent_y, ink_pixel_count)`.
/// Returns `None` if no glyph pixels were found at all.
fn glyph_ink_extent_at_scale(scale: f32) -> Option<(u32, u32, u64)> {
    let app = WidgetApp::new(|| WidgetApp::root(text(LABEL).font_size(FONT_SIZE)));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: WIN_W,
            height: WIN_H,
        };
        let __w606_mount_scale = scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };

    // First frame has registration-time side effects; the second is
    // steady-state paint.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    let (pw, ph) = harness.physical_size();
    // Sample the theme background from a far corner the text never reaches
    // (short single label near the top-left of a wide/tall frame).
    let bg = harness.pixel_at(pw - 2, ph - 2);
    let rgba = harness.framebuffer_rgba();

    let row_bytes = (pw as usize) * 4;
    let mut min_x = u32::MAX;
    let mut max_x = 0u32;
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    let mut count: u64 = 0;
    for y in 0..ph {
        for x in 0..pw {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px
                .iter()
                .zip(bg.iter())
                .any(|(a, b)| (*a as i16 - *b as i16).unsigned_abs() > BG_TOLERANCE as u16);
            if distinct {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                count += 1;
            }
        }
    }
    if count == 0 {
        return None;
    }
    // Extent is inclusive-span + 1 (a single ink pixel has extent 1).
    Some((max_x - min_x + 1, max_y - min_y + 1, count))
}

#[test]
fn hidpi_scale_two_doubles_glyph_ink_extent() {
    on_main(|| {
        // ── Render the SAME Text at both scales. ─────────────────────
        let (ex1, ey1, n1) = glyph_ink_extent_at_scale(1.0).expect(
            "[probe cov:hidpi PRECONDITION] no glyph ink at scale 1.0 — the Text \
             painted nothing. Window {WIN_W}x{WIN_H}, font {FONT_SIZE}, label {LABEL:?}. \
             (Setup invariant: the text must render at all.)",
        );
        let (ex2, ey2, n2) = glyph_ink_extent_at_scale(2.0).expect(
            "[probe cov:hidpi PRECONDITION] no glyph ink at scale 2.0 — the Text \
             painted nothing at the doubled physical surface. (Setup invariant.)",
        );

        // PRECONDITION (setup invariant — not the witnessed observable):
        // both renders carry a non-trivial ink mass and a non-degenerate
        // bbox, so the extent ratios are statistically meaningful.
        assert!(
            n1 >= 30 && n2 >= 30,
            "[probe cov:hidpi PRECONDITION] glyph ink masses too small to measure \
             reliably (n@1.0={n1}, n@2.0={n2}); the label {LABEL:?} must paint a dense \
             band at both scales. (Setup invariant.)"
        );
        assert!(
            ex1 >= 4 && ey1 >= 4,
            "[probe cov:hidpi PRECONDITION] scale-1.0 ink bbox is degenerate \
             ({ex1}x{ey1}px); cannot form a meaningful ratio. (Setup invariant.)"
        );

        let ratio_x = ex2 as f32 / ex1 as f32;
        let ratio_y = ey2 as f32 / ey1 as f32;

        // ── PRONG 1: horizontal ink extent ~doubles. ─────────────────
        //
        // The per-frame canvas.scale(2,2) must magnify the rasterized
        // glyph horizontally ~2×. A ratio near 1.0 means the scale never
        // reached the glyph (only the framebuffer doubled); a ratio near
        // 4.0 means the scale was applied twice.
        assert!(
            (RATIO_LO..=RATIO_HI).contains(&ratio_x),
            "[probe cov:hidpi — horizontal glyph ink did NOT scale ~2×] \
             extent_x@2.0 / extent_x@1.0 = {ex2}/{ex1} = {ratio_x:.3}, outside \
             [{RATIO_LO}, {RATIO_HI}]. A ratio ≈ 1.0 means the per-frame \
             canvas.scale(2,2) (openapp-paint skia/painter.rs:866) magnified only the \
             framebuffer dims but NOT the rasterized glyph — the paragraph was drawn at \
             logical metrics into a doubled surface. A ratio ≈ 4.0 means the scale was \
             applied twice. ink@1.0={ex1}x{ey1} ({n1}px), ink@2.0={ex2}x{ey2} ({n2}px).",
        );

        // ── PRONG 2: vertical ink extent ~doubles. ───────────────────
        assert!(
            (RATIO_LO..=RATIO_HI).contains(&ratio_y),
            "[probe cov:hidpi — vertical glyph ink did NOT scale ~2×] \
             extent_y@2.0 / extent_y@1.0 = {ey2}/{ey1} = {ratio_y:.3}, outside \
             [{RATIO_LO}, {RATIO_HI}]. The glyph's physical HEIGHT must double when \
             scale_factor goes 1.0→2.0; a ratio ≈ 1.0 witnesses that the canvas scale did \
             not reach the rasterized glyph height. ink@1.0={ex1}x{ey1} ({n1}px), \
             ink@2.0={ex2}x{ey2} ({n2}px).",
        );
    });
}
