//! **P4.13 COVERAGE probe [text/pixel] — single fits-in-viewport `Text`
//! paints a COHERENT, LOCALIZED glyph mass at its origin while the
//! surrounding margins stay pure background.**
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. POSITIVE-PATH CORRECTNESS — the GREEN single-line
//! BASELINE that the over-tall multi-row OVERLAP probe (T7,
//! `probe_p413_text_pixel_rows`) is the RED contrast to. ONE `Text`,
//! comfortably smaller than the viewport on BOTH axes, is driven through
//! the *production* `HeadlessHarness` runtime and must:
//!   1. paint a BOUNDED glyph MASS (a real coverage count — above a floor,
//!      well below the whole surface: a glyph mass, NOT a fill);
//!   2. keep that ink LOCALIZED — a left margin strip, a right margin
//!      strip, AND a bottom strip below the single line are ALL pure
//!      background (the text does not smear across the surface);
//!   3. place ink in the GLYPH BAND at the laid-out origin (the top band
//!      where a top-anchored single leaf renders carries the ink).
//!
//! The single-leaf, fits-in-viewport case sidesteps DEFECT A (flex-shrink
//! text-height crush) entirely: a single leaf at INFINITY shaping has a
//! summed intrinsic height ≈ one line ≪ the viewport height, so there is
//! no crush and no over-tall overlap. This is the correct baseline.
//!
//! # Seam (re-derived by grep on this worktree — phase4.13-tests)
//!
//!   `WidgetApp::new(Box::new(text(LABEL).font_size(F)))`
//!     → `Text` builder: `text()`          (crates/openapp-widgets/src/text.rs:520)
//!                       `font_size()`      (crates/openapp-widgets/src/text.rs:242)
//!     → `HeadlessHarness::new(app, size)`  (crates/openapp-platform/src/headless.rs:259)
//!       → `HeadlessHarness::tick()`        (headless.rs:486)
//!         → `App::draw(MAIN, &mut SkiaPainter, size)`
//!           → `Runtime::layout` (tight root viewport; single leaf FITS,
//!              no flex-shrink crush) → leaf placed at origin
//!           → `Runtime::paint` → `paint_subtree`
//!             → `Text::paint`              (crates/openapp-widgets/src/text.rs:558-570)
//!               → `with_cached_paragraph(content, theme)` (text.rs:432)
//!                 → `build_paragraph` (text.rs:400; single-line @ INFINITY)
//!               → `draw_paragraph_cached(arc, bounds.origin)`
//!                 (crates/openapp-paint/src/painter.rs:165)
//!             → glyph pixels on the harness's owned `skia_safe::Surface`.
//!       → `framebuffer_rgba` (headless.rs:618) / `pixel_at` (headless.rs:640)
//!         / `count_non_background_pixels` (headless.rs:715)
//!         / `region_has_non_background_pixel` (headless.rs:676).
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! A correctly-laid-out single short label renders a LOCALIZED glyph mass.
//! Each prong fails on a real regression:
//!   - PRONG 1 (bounded coverage) fails if the leaf paints NOTHING
//!     (`< floor`) OR fills/smears the surface (`≥ cap` of the surface):
//!     a glyph mass is neither empty nor a fill.
//!   - PRONG 2 (localization) fails the moment the ink leaves the line and
//!     bleeds into the left/right margins or the area BELOW the single line
//!     (e.g. an over-tall reflow that stamps glyphs across the whole height
//!     — the exact T7 OVERLAP failure mode). Each margin strip MUST be
//!     pure background.
//!   - PRONG 3 (origin band) fails if the top band where a top-anchored
//!     leaf renders carries NO ink — i.e. the glyph mass did not land at
//!     the laid-out origin.
//! None is trivially true: a fill, an empty render, or a vertical smear
//! each break a distinct prong.
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. GREEN if the single-line baseline renders
//! correctly. If it FAILS it has surfaced a NEW bug (the correct single-
//! leaf positive path is broken — smear, empty, or fill) — a VALID RED
//! witness. The probe does NOT weaken assertions, `#[ignore]`, or band-aid
//! to force a status either way.
//!
//! # CI-font caveat (PIXEL-CAUTION compliant)
//!
//! Font rasterization is host-dependent. We assert STRUCTURE / RANGES /
//! coverage / relative-position only — NEVER exact glyph bytes. The
//! coverage band is a generous [floor, cap] range and the margin strips
//! are positioned by FRACTIONS of the surface, so the probe is robust to
//! the host's font face. A host with NO usable font shapes empty glyphs;
//! PRONG 1's floor then makes this an honest "the leaf rendered nothing"
//! RED rather than a silent pass — which is the correct signal.
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! - T7 (`probe_p413_text_pixel_rows`) is the OVER-TALL N=8-row OVERLAP
//!   case (intended RED): it WANTS the smear/overlap. This probe is the
//!   GREEN single-line contrast: it asserts the OPPOSITE (no smear,
//!   localized, bounded).
//! - `probe_p413_cov_text_align_center_centroid` measures the x-CENTROID
//!   of TWO rows (Center vs Start) — alignment position, not single-leaf
//!   localization/coverage-band.
//! - `probe_p413_cov_text_bold_wider_ink_than_regular_pixels` compares
//!   Bold-vs-Regular ink EXTENT across two rows — a relative weight delta,
//!   not a single-leaf localized-mass witness.
//! - `probe_p413_cov_text_hidpi_glyph_extent_scales` compares the ink
//!   bbox EXTENT across scale factors — magnification, not localization +
//!   bounded coverage + margin-purity of ONE leaf.
//! - `crates/openapp-widgets/tests/seam_9/seam_p3_7_10_text_a11y_and_paint.rs`
//!   paints OFFSCREEN via `build_test_painter` (NOT the production
//!   `HeadlessHarness` runtime) and only finds a single dark pixel.
//! - `tests/p1_8_6_visual_smoke.rs` asserts pixel PRESENCE only (no
//!   localization, no bounded-coverage band, no margin-purity).
//! NO existing test is a GREEN production-runtime single-`Text` positive-
//! path coverage+localization witness. This probe fills that exact gap.
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=single-leaf-fits-viewport-paints-localized-bounded-glyph-mass-at-origin

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). Deliberately MUCH larger than the short
/// label on BOTH axes so the single line fits comfortably with wide clear
/// margins on every side — the room the localization prongs need to find
/// pure-background strips around the glyph mass.
const WIN_W: f32 = 640.0;
const WIN_H: f32 = 400.0;

/// Body font size — large enough that the single line paints a dense,
/// easily-detected glyph mass, yet one line at this size is ≪ WIN_H so the
/// bottom strip below the line is comfortably clear.
const FONT_SIZE: f32 = 32.0;

/// A SHORT label (relative to the wide window) so that the glyph mass
/// occupies only the left-center of the top band — leaving a clear left
/// margin, a wide clear right margin, and a tall clear bottom strip.
const LABEL: &str = "Hello";

/// "Is this pixel the (theme) background?" tolerance — small because the
/// window-clear is a solid theme fill.
const BG_TOLERANCE: u8 = 6;

#[test]
fn single_text_paints_localized_bounded_glyph_mass_at_origin() {
    on_main(|| {
        // ── Production-shape body: a SINGLE Text leaf, no flex container,
        //    no siblings. The root tight viewport places this one leaf at
        //    the top-left origin; its summed intrinsic height ≈ one line ≪
        //    WIN_H, so there is NO flex-shrink crush (DEFECT A avoided).
        let app = WidgetApp::new(|| WidgetApp::root(text(LABEL).font_size(FONT_SIZE)));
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

        // First frame has registration-time side-effects; the second is
        // the steady-state paint.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();
        // scale_factor = 1.0 → logical == physical for the harness default.

        // Sample the theme background from the bottom-right corner — the
        // farthest point from a short top-left-anchored single line.
        let bg = harness.pixel_at(pw - 2, ph - 2);

        // ── Locate the glyph ink bounding box (min/max x,y) + total ink
        //    count by scanning the whole framebuffer once.
        let rgba = harness.framebuffer_rgba();
        let row_bytes = (pw as usize) * 4;
        let mut min_x = u32::MAX;
        let mut max_x = 0u32;
        let mut min_y = u32::MAX;
        let mut max_y = 0u32;
        let mut ink: u64 = 0;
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
                    ink += 1;
                }
            }
        }

        let surface_px = (pw as u64) * (ph as u64);

        // ── PRONG 1: BOUNDED COVERAGE — a glyph MASS, not empty, not a
        //    fill. The single line @ 32px must paint at least a floor of
        //    ink (a real, legible mass) but far less than a cap fraction of
        //    the surface (a single short line cannot plausibly cover even a
        //    fifth of a 640×400 frame). An empty render (host has no font,
        //    or paint dropped the leaf) trips the floor; a fill/smear trips
        //    the cap.
        const COVERAGE_FLOOR: u64 = 60; // a few legible glyphs of ink
        let coverage_cap = surface_px / 5; // ≪ a fill; a short line is tiny
        assert!(
            ink >= COVERAGE_FLOOR && ink < coverage_cap,
            "[probe cov:single-leaf — coverage NOT a bounded glyph mass] the single \
             Text({LABEL:?} @ {FONT_SIZE}px) painted ink={ink}px, expected a glyph mass in \
             [{COVERAGE_FLOOR}, {coverage_cap}) on a {pw}x{ph} surface ({surface_px}px). \
             ink < floor ⇒ the leaf rendered nothing (paint dropped the single Text, or the \
             host has no usable font); ink ≥ cap ⇒ the text smeared/filled the surface \
             instead of painting a localized line. ink bbox = x[{min_x},{max_x}] \
             y[{min_y},{max_y}], bg={bg:?}.",
        );

        // From here ink > 0, so the bbox is valid.
        assert!(
            min_x <= max_x && min_y <= max_y,
            "[probe cov:single-leaf PRECONDITION] degenerate ink bbox after PRONG 1 \
             (x[{min_x},{max_x}] y[{min_y},{max_y}]) — internal contradiction."
        );

        // ── PRONG 2: LOCALIZATION — the ink stays in a localized band; the
        //    margins are PURE background. Three independent strips:
        //
        //   (a) LEFT margin: the first 2px columns (the leaf is laid out at
        //       the origin with the engine's own left inset, so the very
        //       first columns of the surface are clear background to the
        //       left of any glyph). Use a thin strip at x∈[0,2).
        //   (b) RIGHT margin: a wide strip on the far right — a SHORT label
        //       in a wide window cannot reach the right edge. Strip is the
        //       right 30% of the width.
        //   (c) BOTTOM strip: the lower 40% of the height — a single line
        //       at the top cannot reach there. The over-tall T7 smear is
        //       exactly what would light this strip up.
        //
        //   Each strip MUST be entirely background; ANY non-background
        //   pixel there witnesses a smear (the failure mode T7 is RED for).

        // (a) LEFT margin strip — thin column at the surface's left edge.
        let left_strip_x1 = 2u32.min(pw);
        let left_dirty =
            harness.region_has_non_background_pixel(0, 0, left_strip_x1, ph, bg, BG_TOLERANCE);
        assert!(
            !left_dirty,
            "[probe cov:single-leaf — LEFT margin not clear] the left edge strip \
             x[0,{left_strip_x1}) y[0,{ph}) must be pure background, but it carries \
             non-background ink — the glyph mass bleeds to the very left edge instead of \
             sitting localized after the engine's left inset. ink bbox x[{min_x},{max_x}] \
             y[{min_y},{max_y}], bg={bg:?}."
        );

        // (b) RIGHT margin strip — far right 30% of the width.
        let right_strip_x0 = ((pw as f32) * 0.70) as u32;
        let right_dirty =
            harness.region_has_non_background_pixel(right_strip_x0, 0, pw, ph, bg, BG_TOLERANCE);
        assert!(
            !right_dirty,
            "[probe cov:single-leaf — RIGHT margin not clear] the right strip \
             x[{right_strip_x0},{pw}) y[0,{ph}) (far 30% of width) must be pure background \
             for a SHORT label {LABEL:?} in a wide {pw}px window, but it carries ink — the \
             text smears across the width instead of staying localized. ink bbox \
             x[{min_x},{max_x}] y[{min_y},{max_y}], bg={bg:?}."
        );

        // (c) BOTTOM strip — lower 40% of the height, well below a single
        //     top-anchored line. This is the prong that catches an
        //     over-tall vertical smear (the T7 OVERLAP failure mode).
        let bottom_strip_y0 = ((ph as f32) * 0.60) as u32;
        let bottom_dirty =
            harness.region_has_non_background_pixel(0, bottom_strip_y0, pw, ph, bg, BG_TOLERANCE);
        assert!(
            !bottom_dirty,
            "[probe cov:single-leaf — BOTTOM strip not clear] the lower strip \
             x[0,{pw}) y[{bottom_strip_y0},{ph}) (bottom 40% of height) must be pure \
             background below a single top-anchored line, but it carries ink — the single \
             line smeared down the surface (the over-tall T7 OVERLAP failure mode), or the \
             leaf was placed far below origin. ink bbox x[{min_x},{max_x}] \
             y[{min_y},{max_y}], bg={bg:?}."
        );

        // ── PRONG 3: the GLYPH BAND at the laid-out ORIGIN carries ink.
        //    A top-anchored single leaf renders in the TOP band of the
        //    surface. Assert the band [min_y, max_y] — the ink's own
        //    vertical span — (i) sits in the UPPER portion of the surface
        //    (the laid-out origin region, top 60%, complement of the
        //    cleared bottom strip) and (ii) is SHORT: a single line, not a
        //    vertical smear. A line at 32px occupies ~one line-height; cap
        //    the band height generously at 2.5× the font size.
        assert!(
            max_y < bottom_strip_y0,
            "[probe cov:single-leaf — ink not at origin band] the glyph band ends at \
             y={max_y}, which must sit ABOVE the cleared bottom strip start \
             y={bottom_strip_y0} (i.e. the ink is in the top {} of the surface where a \
             top-anchored leaf is laid out). If the band reaches lower, the leaf did not \
             render at the origin. ink bbox x[{min_x},{max_x}] y[{min_y},{max_y}].",
            "60%",
        );

        let band_h = max_y - min_y + 1;
        let single_line_cap = (FONT_SIZE * 2.5) as u32;
        assert!(
            band_h <= single_line_cap,
            "[probe cov:single-leaf — band not single-line] the glyph band is {band_h}px \
             tall (y[{min_y},{max_y}]), exceeding the single-line cap {single_line_cap}px \
             (2.5× font {FONT_SIZE}px). A single short label must paint ONE line band, not a \
             tall vertical smear — a taller band witnesses an over-tall reflow/overlap \
             (DEFECT A / T7 mode) reaching even the single-leaf positive path. ink bbox \
             x[{min_x},{max_x}], ink={ink}px."
        );

        // The origin band itself carries the ink mass (sanity: the ink
        // count restricted to the discovered band equals the total ink —
        // i.e. ALL ink is inside the band, the band is where the glyphs
        // are). Re-count within [min_y, max_y] and assert it equals the
        // whole — confirms the band IS the glyph band, not an artifact.
        let band_ink =
            harness.count_non_background_pixels(0, min_y, pw, max_y + 1, bg, BG_TOLERANCE) as u64;
        assert_eq!(
            band_ink, ink,
            "[probe cov:single-leaf — band/ink mismatch] all {ink}px of ink must lie within \
             the discovered glyph band y[{min_y},{max_y}] (band_ink={band_ink}). A mismatch \
             means ink exists outside its own bbox band — an internal contradiction in the \
             scan."
        );

        eprintln!(
            "[probe cov:single-leaf — GREEN] localized bounded glyph mass: ink={ink}px \
             in [{COVERAGE_FLOOR},{coverage_cap}); band y[{min_y},{max_y}] (h={band_h}px ≤ \
             {single_line_cap}px) x[{min_x},{max_x}]; left/right/bottom margins clear; \
             surface {pw}x{ph}, bg={bg:?}."
        );
    });
}
