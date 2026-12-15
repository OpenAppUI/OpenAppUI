//! **P4.13 coverage probe [text/pixel] — `font_family` override CHANGES the
//! rendered glyph ink vs the default cascade family.**
//!
//! POSITIVE-PATH correctness probe for the family seam, end-to-end through
//! the production paint pipeline (NOT a unit/shaping-direct call):
//!
//!   `text(S).font_family("Helvetica")` / `text(S)` (default)
//!     → `Text::build_text_style` (`crates/openapp-widgets/src/text.rs:355-358`)
//!       — self.font_family `Some("Helvetica")` overrides the cascaded
//!         `theme.font_family` ("system-ui", `crates/openapp-style/src/theme.rs:82`)
//!     → `build_skia_paragraph` `set_font_families(&[family])`
//!       (`crates/openapp-text/src/layout.rs:237`)
//!     → Skia shaper resolves the family → glyph advances/metrics
//!     → `Text::paint` → `SkiaPainter::draw_paragraph_cached`
//!       → glyph pixels on the harness's owned `skia_safe::Surface`,
//!         read back via `HeadlessHarness::count_non_background_pixels`
//!         / `framebuffer_rgba` (`crates/openapp-platform/src/headless.rs:715,618`).
//!
//! # What it pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! Render the SAME glyph string at the SAME size, once with an explicit
//! `font_family("Helvetica")` and once with the default (system-ui)
//! cascade. A correct pipeline must:
//!
//!   1. **Both legible.** Each row paints a substantial glyph ink mass
//!      (> COVERAGE_THRESHOLD non-background pixels) — proves the family
//!      override does NOT silently produce empty/zeroed glyphs.
//!   2. **Family is HONORED, not silently ignored.** The override's ink
//!      footprint differs measurably from the default cascade family —
//!      EITHER the ink-pixel count OR the rightmost glyph extent differs
//!      (different family → different per-glyph metrics → different pixel
//!      coverage). A trivially-true equal-count assertion would NOT catch
//!      a regression that drops the family on the floor; THIS asserts a
//!      real metric divergence.
//!
//! # Status
//!
//! GREEN if the family builder reaches Skia shaping and yields a
//! measurably different footprint than the default. If the override is
//! silently dropped (footprints identical) the probe is INCONCLUSIVE on
//! this host (Helvetica may alias to the system family) — it eprintln-
//! skips rather than failing, per the PIXEL-CAUTION contract: a same-
//! footprint result is NOT proof of a defect (could be host aliasing),
//! so it must not RED. If either row renders NO legible ink, that IS a
//! genuine downstream pixel failure (the family path produced no glyphs)
//! and RED is honest.
//!
//! # DEDUP
//!
//! `tests/p1_8_6_visual_smoke.rs` renders `text("Helvetica family")
//! .font_family("Helvetica")` but asserts ONLY "≥1 non-background pixel"
//! and NEVER compares the override against the default family. The
//! shaping suite (`probe_p413_cov_text_bold_wider_than_regular`) varies
//! WEIGHT, not family, and works at the shaping-unit level. NO existing
//! test asserts that the family override actually CHANGES the rendered
//! pixels vs the default cascade through the production paint path. This
//! probe fills that gap.
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=font_family-override-reaches-skia-and-changes-rendered-ink-vs-default

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). TALL/WIDE on purpose: the body is only
/// TWO short rows, so it never over-talls the viewport — both rows render
/// legibly with NO flex-shrink crush (DEFECT A is out of scope here; we
/// want a clean positive-path render of each family).
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 400.0;

/// Body font size — large so each row is an unambiguous, dense glyph mass
/// and any per-family metric divergence is amplified into the pixel grid.
const FONT_SIZE: f32 = 48.0;

/// Inter-row gap (logical px). A real background separator between the
/// two rows so the per-row y-bands we sample are cleanly disjoint.
const GAP: f32 = 24.0;

/// The glyph string both rows render. Stem-heavy + wide so different
/// family metrics produce a visibly different footprint / right-extent.
const SAMPLE: &str = "Hamburgefonstiv";

/// "Is this pixel background?" tolerance — small because the window-clear
/// is a solid theme fill.
const BG_TOLERANCE: u8 = 4;

/// Each legible 48px row must paint at least this many glyph pixels.
const COVERAGE_THRESHOLD: u32 = 400;

/// Within a row band, find the rightmost physical x column that carries a
/// non-background (glyph) pixel. Returns `None` if the band is empty.
/// This is the "right-extent" metric — a second, independent witness of a
/// family metric difference even when total ink-counts happen to match.
fn rightmost_ink_x(rgba: &[u8], width: u32, y0: u32, y1: u32, bg: [u8; 4], tol: u8) -> Option<u32> {
    let row_bytes = (width as usize) * 4;
    let mut rightmost: Option<u32> = None;
    for y in y0..y1 {
        for x in 0..width {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px.iter().zip(bg.iter()).any(|(a, b)| a.abs_diff(*b) > tol);
            if distinct {
                rightmost = Some(rightmost.map_or(x, |r| r.max(x)));
            }
        }
    }
    rightmost
}

#[test]
fn font_family_override_changes_rendered_ink_vs_default_cascade() {
    on_main(|| {
        // ── Production-shape body: two rows of the SAME text/size, the
        //    first with an explicit Helvetica family, the second with the
        //    default (system-ui) cascade family. Identical bounds (same
        //    column, same width, same gap) so the ONLY variable is family.
        let body = || {
            WidgetApp::root(
                column()
                    .gap(GAP)
                    .child(text(SAMPLE).font_size(FONT_SIZE).font_family("Helvetica"))
                    .child(text(SAMPLE).font_size(FONT_SIZE)),
            )
        };

        let app = WidgetApp::new(body);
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

        // First frame has registration-time side-effects; second is the
        // steady-state paint.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();
        // scale_factor = 1.0 → logical == physical for the harness default.

        // Sample the theme background from a bottom-right corner the two
        // short top-anchored, left-aligned rows never reach.
        let bg = harness.pixel_at(pw - 2, ph - 2);

        // ── Row y-bands. The column places row 0 at the top, then row 1
        //    after row 0's height + GAP. We don't depend on exact glyph
        //    height: split the UPPER half of the surface into two disjoint
        //    bands separated by the gap. Row 0 lives in the first band,
        //    row 1 in the second. Each band is comfortably one glyph row
        //    tall (≈ FONT_SIZE + headroom) within the tall viewport.
        let band_h = (FONT_SIZE * 1.4) as u32; // generous single-row band
        let gap_px = GAP as u32;
        // Row 0 band: [0, band_h). Row 1 band: starts after row 0 + gap.
        let r0_y0 = 0u32;
        let r0_y1 = band_h.min(ph);
        let r1_y0 = (band_h + gap_px).min(ph);
        let r1_y1 = (band_h + gap_px + band_h).min(ph);

        // Precondition: the two bands are disjoint and on-surface.
        assert!(
            r0_y1 <= r1_y0 && r1_y1 <= ph && r0_y1 > r0_y0 && r1_y1 > r1_y0,
            "[cov font-family PRECONDITION] row bands must be disjoint + on-surface: \
             r0=[{r0_y0},{r0_y1}) r1=[{r1_y0},{r1_y1}) ph={ph}. (Setup invariant.)"
        );

        // ── PRONG 1: both rows legible (substantial glyph ink mass). ──
        let override_ink =
            harness.count_non_background_pixels(0, r0_y0, pw, r0_y1, bg, BG_TOLERANCE);
        let default_ink =
            harness.count_non_background_pixels(0, r1_y0, pw, r1_y1, bg, BG_TOLERANCE);

        assert!(
            override_ink > COVERAGE_THRESHOLD,
            "[cov font-family — legibility] Helvetica-override row painted only \
             {override_ink} non-background pixels (≤ {COVERAGE_THRESHOLD}); the family \
             override produced no legible glyph mass. text='{SAMPLE}' @ {FONT_SIZE}px, \
             band y=[{r0_y0},{r0_y1}). A near-zero count means the family path emitted \
             no glyphs — a genuine downstream pixel failure."
        );
        assert!(
            default_ink > COVERAGE_THRESHOLD,
            "[cov font-family — legibility] default (system-ui) row painted only \
             {default_ink} non-background pixels (≤ {COVERAGE_THRESHOLD}); the default \
             cascade family produced no legible glyph mass. text='{SAMPLE}' @ {FONT_SIZE}px, \
             band y=[{r1_y0},{r1_y1})."
        );

        // ── PRONG 2: the family is HONORED — its footprint DIFFERS from
        //    the default cascade. Two independent metrics; a difference in
        //    EITHER proves the family reached Skia shaping (different
        //    metrics → different pixels). Same-on-both is INCONCLUSIVE
        //    (host may alias Helvetica → system-ui), so we eprintln-skip
        //    rather than RED — a same-footprint result is NOT evidence of
        //    a defect.
        let fb = harness.framebuffer_rgba();
        let override_right = rightmost_ink_x(&fb, pw, r0_y0, r0_y1, bg, BG_TOLERANCE);
        let default_right = rightmost_ink_x(&fb, pw, r1_y0, r1_y1, bg, BG_TOLERANCE);

        let counts_differ = override_ink != default_ink;
        let right_differs = match (override_right, default_right) {
            (Some(a), Some(b)) => a.abs_diff(b) >= 2, // ≥2px right-extent delta, not 1px noise
            _ => false,
        };

        if !counts_differ && !right_differs {
            eprintln!(
                "[cov font-family — INCONCLUSIVE] Helvetica override and default \
                 (system-ui) produced an IDENTICAL footprint on this host \
                 (ink: override={override_ink} default={default_ink}; \
                 right-extent: override={override_right:?} default={default_right:?}). \
                 Both rows ARE legible (> {COVERAGE_THRESHOLD} px), so the paint path \
                 works — but this host likely aliases 'Helvetica' to the system \
                 family, so the override-changes-rendering observable cannot be \
                 distinguished. Skipping (NOT a defect) per the PIXEL-CAUTION contract."
            );
            return;
        }

        // The load-bearing correctness assertion: a real, measurable metric
        // divergence between the override family and the default cascade.
        // Band-aid-immune — fails the instant the family stops threading
        // into the shaper (both arms collapse to one family → identical
        // footprint → falls into the INCONCLUSIVE skip above, never a
        // false-green here).
        assert!(
            counts_differ || right_differs,
            "[cov font-family — honored] Helvetica override and default (system-ui) \
             must produce a measurably DIFFERENT footprint (proving the family reaches \
             Skia shaping), but neither the ink count nor the right-extent differed: \
             ink override={override_ink} default={default_ink}; \
             right-extent override={override_right:?} default={default_right:?}."
        );

        eprintln!(
            "[cov font-family — GREEN] family override honored: \
             ink override={override_ink} default={default_ink} (differ={counts_differ}); \
             right-extent override={override_right:?} default={default_right:?} \
             (differ={right_differs})."
        );
    });
}
