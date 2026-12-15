//! **P4.13 coverage probe [text/pixel] — Bold paints HEAVIER glyph INK than
//! Regular at the PAINTED-pixel level (not just shaped/measured metrics).**
//!
//! POSITIVE-PATH correctness probe for the `font_weight` seam, end-to-end
//! through the production paint pipeline (NOT a shaping-unit or measure-
//! bridge call):
//!
//!   `text(S).font_weight(Bold)` / `text(S).font_weight(Regular)`
//!     → `Text::font_weight` (`crates/openapp-widgets/src/text.rs:282`)
//!       sets the typography override so `has_typography_override()` is
//!       true → `Text::build_text_style` stamps `weight`
//!       (`crates/openapp-widgets/src/text.rs:351-363`, line 359)
//!     → `build_skia_paragraph` maps the weight to a Skia `Weight`
//!       (`Weight::BOLD` vs `Weight::NORMAL`, `crates/openapp-text/src/
//!       layout.rs:244-262`) before shaping
//!     → `Text::paint` → `SkiaPainter::draw_paragraph_cached`
//!       → glyph pixels on the harness's owned `skia_safe::Surface`,
//!         read back via `HeadlessHarness::framebuffer_rgba` /
//!         `count_non_background_pixels`
//!         (`crates/openapp-platform/src/headless.rs:618,715`).
//!
//! # What it pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! Render the SAME glyph string at the SAME size into IDENTICAL bounds
//! (same column, width, gap), once Bold and once Regular. For each row's
//! glyph band, count the GLYPH-INK MASS = number of non-background pixels.
//! A correct pipeline that threads the weight all the way to the
//! rasterizer must paint the Bold row with a STRICTLY HEAVIER ink mass
//! than the Regular row — heavier stems lay down materially more dark
//! pixels in the SAME band for the SAME glyphs. This would FAIL the
//! instant the weight were dropped before the rasterizer (e.g. both arms
//! collapse to `NORMAL`, or the paint path shapes at the default weight):
//! the two ink masses collapse to ~equal. That is the exact thread this
//! probe pins, at the PIXEL level no other probe reaches.
//!
//! ## Why ink-MASS, not ink-EXTENT (bounding-box width)
//!
//! This probe originally asserted the horizontal ink EXTENT
//! (`max_x − min_x`). On this host that proved to be the WRONG
//! discriminator: at this content/size both weights shape to the SAME
//! outer glyph edges, so the ink bounding box is byte-identical
//! (Bold span `(4, 635)` == Regular span `(4, 635)`, extent 631px both)
//! EVEN THOUGH Bold lays down 2.6× the ink (≈18142 vs ≈6965 non-bg
//! pixels). The bbox width is governed by glyph PLACEMENT (first/last
//! glyph edges), which can coincide across weights; it is NOT a reliable
//! weight discriminator. The ink MASS within the band IS — heavier stems
//! fill more interior pixels — so the probe asserts on mass, the genuine
//! pixel-level weight observable. (The extent is still computed and
//! reported as secondary context.)
//!
//! # Status
//!
//! GREEN if weight reaches the rasterizer and the Bold row paints a
//! heavier ink mass. If Bold does NOT paint a heavier mass than Regular
//! on a host where BOTH rows are legible, the probe is an HONEST RED
//! witness of a NEW pixel-level weight defect beyond the known set — kept
//! honest (no fix / no weaken / no #[ignore]).
//!
//! # CI-font caveat (PIXEL-CAUTION compliant)
//!
//! Font rasterization is host-dependent. We do NOT assert exact glyph
//! bytes — only a RELATIVE, host-font-independent inequality (Bold mass >
//! Regular mass). On a host with no real system font the shaper emits
//! zero / empty glyphs; the comparison is meaningless there, so we guard
//! with a precondition that BOTH rows render a legible ink mass (>
//! `COVERAGE_THRESHOLD`). If a row is not legible the probe cannot witness
//! the seam (return early with an explanatory message — NOT a skip of the
//! canonical assertion on a normal host). A Bold mass that is NOT heavier
//! on a host where Regular IS legible is the honest RED.
//!
//! # DEDUP
//!
//! `probe_p413_cov_text_bold_wider_than_regular` (openapp-text) compares
//! Bold-vs-Regular at the SHAPING-UNIT level (`intrinsic_size().width`).
//! `probe_p413_cov_text_weight_measure_width` (openapp-widgets) compares
//! Bold-vs-Regular at the MEASURE-BRIDGE level (`Text::layout` width).
//! Probe T6 (`probe_p413_text_paint_divergence`) uses Bold ONLY to force
//! the typography path and asserts measure/paint HEIGHT divergence — it
//! never compares Bold-vs-Regular at the pixel level. `p1_8_6_visual_smoke`
//! renders Bold but asserts only "≥1 non-background pixel". NO existing
//! test asserts Bold paints a HEAVIER ink footprint than Regular through
//! the production paint path. This probe fills that exact gap (pixel-level
//! Bold-vs-Regular ink mass).
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=font_weight-bold-paints-heavier-glyph-ink-than-regular-pixels

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). TALL/WIDE on purpose: the body is only
/// TWO short rows, so it never over-talls the viewport — both rows render
/// legibly with NO flex-shrink crush (DEFECT A is out of scope here; we
/// want a clean positive-path render of each weight).
const WIN_W: f32 = 800.0;
const WIN_H: f32 = 400.0;

/// Body font size — large so each row is an unambiguous, dense glyph mass
/// and the per-weight stroke-mass delta is amplified into the pixel grid.
const FONT_SIZE: f32 = 64.0;

/// Inter-row gap (logical px). A real background separator between the two
/// rows so the per-row y-bands we sample are cleanly disjoint.
const GAP: f32 = 32.0;

/// The glyph string both rows render. Stem-heavy + wide (no spaces → no
/// wrap opportunity) so the cumulative Bold stroke-mass delta is well
/// above sub-pixel AA noise.
const SAMPLE: &str = "MMMMWWWWHHHH";

/// "Is this pixel background?" tolerance — small because the window-clear
/// is a solid theme fill.
const BG_TOLERANCE: u8 = 4;

/// Each legible row must paint at least this many glyph pixels for the
/// mass comparison to be meaningful (legibility precondition).
const COVERAGE_THRESHOLD: u32 = 400;

/// Minimum RELATIVE margin by which Bold's ink mass must exceed Regular's:
/// Bold must paint at least +12% more non-background pixels. A real
/// Bold/Regular stroke-weight delta on 12 wide glyphs @ 64px is far larger
/// (observed ≈2.6×); 12% is comfortably above AA / per-row placement
/// jitter yet still fails hard if the weight is dropped (masses collapse
/// to ~equal).
const MASS_RATIO_MARGIN: f64 = 0.12;

/// Within a physical y-band, return `(min_x, max_x)` of the columns that
/// carry a non-background (glyph) pixel — the horizontal ink-extent
/// endpoints. Returns `None` if the band is empty. SECONDARY context only
/// (see module docs: extent is NOT the weight discriminator).
fn ink_x_span(
    rgba: &[u8],
    width: u32,
    y0: u32,
    y1: u32,
    bg: [u8; 4],
    tol: u8,
) -> Option<(u32, u32)> {
    let row_bytes = (width as usize) * 4;
    let mut min_x: Option<u32> = None;
    let mut max_x: Option<u32> = None;
    for y in y0..y1 {
        for x in 0..width {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px.iter().zip(bg.iter()).any(|(a, b)| a.abs_diff(*b) > tol);
            if distinct {
                min_x = Some(min_x.map_or(x, |m| m.min(x)));
                max_x = Some(max_x.map_or(x, |m| m.max(x)));
            }
        }
    }
    match (min_x, max_x) {
        (Some(lo), Some(hi)) => Some((lo, hi)),
        _ => None,
    }
}

// P4.13 cov text/pixel: font_weight(Bold) paints a heavier glyph-ink mass than Regular through the production paint path
#[test]
fn bold_paints_heavier_ink_mass_than_regular_at_pixel_level() {
    on_main(|| {
        // ── Production-shape body: two rows of the SAME text/size, the
        //    first Bold, the second Regular. Identical bounds (same
        //    column, same width, same gap) so the ONLY variable is weight.
        let body = || {
            WidgetApp::root(
                column()
                    .gap(GAP)
                    .child(
                        text(SAMPLE)
                            .font_size(FONT_SIZE)
                            .font_weight(FontWeight::Bold),
                    )
                    .child(
                        text(SAMPLE)
                            .font_size(FONT_SIZE)
                            .font_weight(FontWeight::Regular),
                    ),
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

        // ── Row y-bands. The column places row 0 (Bold) at the top, then
        //    row 1 (Regular) after row 0's height + GAP. We don't depend on
        //    exact glyph height: each band is one generous glyph-row tall
        //    and the two are separated by the gap so they stay disjoint.
        let band_h = (FONT_SIZE * 1.4) as u32; // generous single-row band
        let gap_px = GAP as u32;
        let bold_y0 = 0u32;
        let bold_y1 = band_h.min(ph);
        let reg_y0 = (band_h + gap_px).min(ph);
        let reg_y1 = (band_h + gap_px + band_h).min(ph);

        // Precondition: the two bands are disjoint and on-surface.
        assert!(
            bold_y1 <= reg_y0 && reg_y1 <= ph && bold_y1 > bold_y0 && reg_y1 > reg_y0,
            "[cov bold-ink PRECONDITION] row bands must be disjoint + on-surface: \
             bold=[{bold_y0},{bold_y1}) regular=[{reg_y0},{reg_y1}) ph={ph}. \
             (Setup invariant.)"
        );

        // ── Glyph-ink MASS per band (the canonical discriminator).
        let bold_mass =
            harness.count_non_background_pixels(0, bold_y0, pw, bold_y1, bg, BG_TOLERANCE);
        let reg_mass = harness.count_non_background_pixels(0, reg_y0, pw, reg_y1, bg, BG_TOLERANCE);

        // ── Legibility precondition: both rows paint a substantial glyph
        //    mass. A near-zero count means no glyphs reached the surface
        //    (host has no usable font), so the mass comparison would be
        //    meaningless — return early with an explanatory message rather
        //    than fail. On a normal developer / release-gate host both rows
        //    ARE legible and the canonical assertion runs.
        if bold_mass <= COVERAGE_THRESHOLD || reg_mass <= COVERAGE_THRESHOLD {
            eprintln!(
                "[cov bold-ink — INCONCLUSIVE] a row did not render a legible glyph \
                 mass on this host (bold_mass={bold_mass}, regular_mass={reg_mass}; \
                 threshold={COVERAGE_THRESHOLD}). text='{SAMPLE}' @ {FONT_SIZE}px. The \
                 host font collection likely lacks a usable face, so the Bold-vs-Regular \
                 ink-mass comparison cannot be witnessed here. Re-run on a host with \
                 real system fonts. (NOT a defect — per the PIXEL-CAUTION contract.)"
            );
            return;
        }

        // ── Secondary context only: horizontal ink extents (bounding-box
        //    width) per band. NOT the weight discriminator (see module
        //    docs — both weights can shape to the same outer glyph edges),
        //    reported purely to make the result self-explaining.
        let fb = harness.framebuffer_rgba();
        let bold_span = ink_x_span(&fb, pw, bold_y0, bold_y1, bg, BG_TOLERANCE);
        let reg_span = ink_x_span(&fb, pw, reg_y0, reg_y1, bg, BG_TOLERANCE);

        // CANONICAL ASSERTION: the Bold row's painted INK MASS must exceed
        // the Regular row's by at least MASS_RATIO_MARGIN (relative). Both
        // rows render the SAME content/size into the SAME column bounds, so
        // the only variable is weight — heavier stems lay down materially
        // more dark pixels for the SAME glyphs.
        //
        // FAILS (RED — NEW pixel-level bug) if the weight is dropped before
        // the rasterizer (e.g. paint shapes at the default weight, or both
        // arms map to NORMAL): the two masses collapse to ~equal and the
        // ratio falls below the margin. GREEN if the weight reaches the
        // rasterizer. Band-aid-immune: a no-op "fix" that equalizes the
        // weights cannot satisfy this.
        let required = (reg_mass as f64) * (1.0 + MASS_RATIO_MARGIN);
        assert!(
            (bold_mass as f64) > required,
            "[cov bold-ink — honored] Bold glyph-ink MASS ({bold_mass} non-bg px) must \
             exceed Regular ({reg_mass} non-bg px) by ≥ {pct}% (≥ {required:.0} px) at the \
             PAINTED-pixel level for the SAME content/size/bounds (text='{SAMPLE}' @ \
             {FONT_SIZE}px, Bold band y=[{bold_y0},{bold_y1}), Regular band \
             y=[{reg_y0},{reg_y1}); ink extents bold={bold_span:?} regular={reg_span:?}). \
             Both rows ARE legible, so an equal/lighter Bold mass means the weight did NOT \
             reach the rasterizer: Text::font_weight → build_text_style (text.rs:351-363) \
             → build_skia_paragraph weight map (layout.rs:244-262) → draw_paragraph_cached. \
             The shaping-unit and measure-bridge probes pin the metric; THIS pins the \
             painted pixels.",
            pct = (MASS_RATIO_MARGIN * 100.0) as i32,
        );

        let ratio = (bold_mass as f64) / (reg_mass as f64);
        eprintln!(
            "[cov bold-ink — GREEN] Bold paints heavier ink: bold_mass={bold_mass} \
             > regular_mass={reg_mass} (ratio={ratio:.2}×, required ≥ \
             {req:.2}×); ink extents bold={bold_span:?} regular={reg_span:?} \
             (extent is NOT the weight discriminator — see module docs).",
            req = 1.0 + MASS_RATIO_MARGIN,
        );
    });
}
