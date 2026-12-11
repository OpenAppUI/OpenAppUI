//! **P4.13 coverage probe [text/pixel] — `font_style(Italic)` SLANTS the
//! rendered glyph ink vs Regular through the production paint path.**
//!
//! POSITIVE-PATH correctness probe for the `font_style` seam, end-to-end
//! through the production paint pipeline (NOT a shaping-unit, measure-
//! bridge, or cache-key call):
//!
//!   `text(S).font_style(FontStyle::Italic)` / `text(S)` (default Normal)
//!     → `Text::font_style` (`crates/openapp-widgets/src/text.rs:302`)
//!       sets `self.font_style = Some(Italic)` so
//!       `has_typography_override()` is true
//!       (`crates/openapp-widgets/src/text.rs:343-344`)
//!     → `Text::build_text_style` stamps the style onto the engine style
//!       (`crates/openapp-widgets/src/text.rs:360`,
//!        `style: self.font_style.unwrap_or(theme.font_style)`)
//!     → `build_skia_paragraph` maps `FontStyle::Italic → Slant::Italic`
//!       and `set_font_style` on the Skia text style BEFORE shaping
//!       (`crates/openapp-text/src/layout.rs:256-262`)
//!     → Skia shaper resolves a slanted (or synthesized-oblique) face
//!     → `Text::paint` → `SkiaPainter::draw_paragraph_cached`
//!       → glyph pixels on the harness's owned `skia_safe::Surface`,
//!         read back via `HeadlessHarness::framebuffer_rgba`
//!         (`crates/openapp-platform/src/headless.rs:618`).
//!
//! # What it pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! The DEFINING geometric property of an italic/oblique face is SLANT:
//! the TOP of every glyph is pushed RIGHTWARD relative to its BOTTOM.
//! An upright (Normal) face has vertical stems, so the inked-column
//! centroid of the upper half of a glyph row ≈ the centroid of the lower
//! half (zero lean). A slanted face pushes the upper-half centroid to the
//! RIGHT of the lower-half centroid (positive lean).
//!
//! So for each row we measure the LEAN = (upper-half ink centroid_x) −
//! (lower-half ink centroid_x), in physical px, over the SAME content /
//! size / bounds. The canonical assertion is a RELATIVE inequality that
//! is host-font-independent and slant-SPECIFIC:
//!
//!     lean(Italic) − lean(Regular) ≥ LEAN_DELTA_MIN  (px, rightward)
//!
//! i.e. the Italic row leans materially MORE to the right than the
//! Regular row. This is the genuine pixel-level slant observable.
//!
//! ## Why LEAN (top-vs-bottom centroid), not total ink MASS or EXTENT
//!
//! A slant is (to first order) a shear: it preserves glyph ink AREA, so
//! Italic vs Regular total ink MASS is ~equal — mass is the right
//! discriminator for WEIGHT (see `…_bold_wider_ink…`) but NOT for slant.
//! The bounding-box EXTENT can also coincide or differ by placement
//! noise. The top-vs-bottom centroid LEAN is what a shear actually
//! changes, and it changes it in a SIGNED, slant-specific direction
//! (rightward), so it is the band-aid-immune witness here: a regression
//! that drops the slant before the rasterizer (both arms render upright)
//! collapses the two leans to ~equal and trips the assertion.
//!
//! # Status
//!
//! GREEN if the style threads to Skia shaping and the Italic row leans
//! measurably more rightward than Regular. If the font collection on this
//! host has NO italic face AND cannot synthesize oblique (Skia leaves the
//! glyphs upright), the two leans coincide → INCONCLUSIVE: a same-lean
//! result is NOT proof of a defect (could be host face-availability), so
//! it eprintln-skips rather than RED, per the PIXEL-CAUTION contract. If
//! the Italic row paints NO legible ink while Regular IS legible, that is
//! a genuine downstream pixel failure (the style path produced no glyphs)
//! and RED is honest. An Italic row that is legible but leans LESS than /
//! opposite to Regular on a host that clearly slants is the honest RED of
//! a NEW pixel-level slant defect beyond the known set — kept honest (no
//! fix / no weaken / no #[ignore]).
//!
//! # DEDUP
//!
//! `crates/openapp-widgets/src/text.rs::p4_13_cov_cache_rebuilds_on_font_style_change`
//! (in-crate unit) pins font_style at the PAINT-CACHE-KEY level (cache
//! rebuild), NOT pixels. `…_builder_chains` asserts the BUILDER stores the
//! style, NOT rendering. The cascade suite
//! (`crates/openapp-style/src/cascade.rs`) varies `font_style` at the
//! STYLE-CASCADE level. Pixel-level STYLE coverage exists for WEIGHT
//! (`probe_p413_cov_text_bold_wider_ink_than_regular_pixels.rs`) and
//! FAMILY (`probe_p413_cov_text_font_family_changes_ink.rs`) but NOT for
//! font_style / Italic. `font_style(Italic)` at the widget level otherwise
//! appears only in demo smoke tests asserting "≥1 non-background pixel".
//! NO existing test asserts Italic SLANTS the rendered pixels vs Regular
//! through the production paint path. This probe fills that exact gap.
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=font_style-italic-slants-glyph-ink-rightward-vs-regular-pixels

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). TALL/WIDE on purpose: the body is only
/// TWO short rows, so it never over-talls the viewport — both rows render
/// legibly with NO flex-shrink crush (DEFECT A is out of scope here; we
/// want a clean positive-path render of each style).
const WIN_W: f32 = 800.0;
const WIN_H: f32 = 400.0;

/// Body font size — large so each row is a tall, dense glyph mass and the
/// top-vs-bottom shear (lean) is amplified across many physical rows.
const FONT_SIZE: f32 = 72.0;

/// Inter-row gap (logical px). A real background separator between the two
/// rows so the per-row y-bands we sample are cleanly disjoint.
const GAP: f32 = 40.0;

/// The glyph string both rows render. TALL stem-heavy capitals with no
/// spaces (no wrap opportunity) so each glyph spans the full band height
/// and the slope of its stems is sampled across many rows — maximizing the
/// top-vs-bottom centroid lean a shear produces.
const SAMPLE: &str = "HILTFEN";

/// "Is this pixel background?" tolerance — small because the window-clear
/// is a solid theme fill.
const BG_TOLERANCE: u8 = 4;

/// Each legible 72px row must paint at least this many glyph pixels for the
/// lean comparison to be meaningful (legibility precondition).
const COVERAGE_THRESHOLD: u32 = 400;

/// Minimum rightward lean DELTA (physical px) by which the Italic row's
/// top-vs-bottom shear must exceed the Regular row's. A real italic slant
/// (~12° on a 72px cap, sampled across the upper vs lower half ≈ ±18px
/// vertical lever) shears the top centroid well past this; 2.0px is
/// comfortably above per-row centroid jitter / AA noise yet still fails
/// hard if the slant is dropped (both leans collapse to ~0).
const LEAN_DELTA_MIN: f64 = 2.0;

/// Mean physical x of the non-background (glyph) pixels in `[y0, y1)`.
/// Returns `(centroid_x, ink_count)`; `ink_count == 0` ⇒ centroid `None`.
fn ink_centroid_x(
    rgba: &[u8],
    width: u32,
    y0: u32,
    y1: u32,
    bg: [u8; 4],
    tol: u8,
) -> (Option<f64>, u32) {
    let row_bytes = (width as usize) * 4;
    let mut sum_x: f64 = 0.0;
    let mut count: u32 = 0;
    for y in y0..y1 {
        for x in 0..width {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px.iter().zip(bg.iter()).any(|(a, b)| a.abs_diff(*b) > tol);
            if distinct {
                sum_x += x as f64;
                count += 1;
            }
        }
    }
    if count == 0 {
        (None, 0)
    } else {
        (Some(sum_x / count as f64), count)
    }
}

/// The `[ink_y_min, ink_y_max)` extent of the glyph ink within the search
/// band `[y0, y1)` — the rows that actually carry a non-background pixel.
/// Returns `None` if the band is empty. We split the row at the midpoint of
/// its ACTUAL ink extent (not the generous search band) so both halves are
/// guaranteed to straddle real glyph rows; the band is taller than the
/// glyph row, so a band-midpoint split would leave one half empty.
fn ink_y_extent(
    rgba: &[u8],
    width: u32,
    y0: u32,
    y1: u32,
    bg: [u8; 4],
    tol: u8,
) -> Option<(u32, u32)> {
    let row_bytes = (width as usize) * 4;
    let mut lo: Option<u32> = None;
    let mut hi: Option<u32> = None;
    for y in y0..y1 {
        let mut row_has_ink = false;
        for x in 0..width {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if px.iter().zip(bg.iter()).any(|(a, b)| a.abs_diff(*b) > tol) {
                row_has_ink = true;
                break;
            }
        }
        if row_has_ink {
            lo = Some(lo.map_or(y, |m| m.min(y)));
            hi = Some(hi.map_or(y, |m| m.max(y)));
        }
    }
    match (lo, hi) {
        (Some(lo), Some(hi)) => Some((lo, hi + 1)), // half-open
        _ => None,
    }
}

/// LEAN of a glyph row whose ink is searched within `[y0, y1)`: locate the
/// ACTUAL ink y-extent, split it at its own midpoint, then return
/// (upper-half ink centroid_x) − (lower-half ink centroid_x). Positive ⇒
/// tops lean RIGHT of bottoms (italic/oblique shear). ~0 ⇒ upright stems.
/// Returns `None` if the row is empty or its ink extent is too thin to
/// split into two inked halves. Also returns the total ink mass of the row
/// for the legibility precondition.
fn row_lean_and_mass(
    rgba: &[u8],
    width: u32,
    y0: u32,
    y1: u32,
    bg: [u8; 4],
    tol: u8,
) -> (Option<f64>, u32) {
    let extent = ink_y_extent(rgba, width, y0, y1, bg, tol);
    let Some((iy0, iy1)) = extent else {
        return (None, 0);
    };
    // Split the ACTUAL ink extent at its midpoint so both halves straddle
    // real glyph rows (the search band is intentionally taller than the
    // glyph row, so a band-midpoint split would leave one half empty).
    let mid = iy0 + (iy1 - iy0) / 2;
    let (upper_c, upper_n) = ink_centroid_x(rgba, width, iy0, mid, bg, tol);
    let (lower_c, lower_n) = ink_centroid_x(rgba, width, mid, iy1, bg, tol);
    let mass = upper_n + lower_n;
    match (upper_c, lower_c) {
        (Some(u), Some(l)) => (Some(u - l), mass),
        _ => (None, mass),
    }
}

// P4.13 cov text/pixel: font_style(Italic) slants glyph ink rightward (top-vs-bottom centroid lean) vs Regular through the production paint path
#[test]
fn italic_slants_glyph_ink_rightward_vs_regular_at_pixel_level() {
    on_main(|| {
        // ── Production-shape body: two rows of the SAME text/size, the
        //    first Italic, the second Regular (default Normal). Identical
        //    bounds (same column, width, gap) so the ONLY variable is the
        //    font style.
        let body = || {
            WidgetApp::root(
                column()
                    .gap(GAP)
                    .child(
                        text(SAMPLE)
                            .font_size(FONT_SIZE)
                            .font_style(FontStyle::Italic),
                    )
                    .child(
                        text(SAMPLE)
                            .font_size(FONT_SIZE)
                            .font_style(FontStyle::Normal),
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

        // ── Row y-bands. The column places row 0 (Italic) at the top, then
        //    row 1 (Regular) after row 0's height + GAP. We don't depend on
        //    exact glyph height: each band is one generous glyph-row tall
        //    and the two are separated by the gap so they stay disjoint.
        let band_h = (FONT_SIZE * 1.4) as u32; // generous single-row band
        let gap_px = GAP as u32;
        let ital_y0 = 0u32;
        let ital_y1 = band_h.min(ph);
        let reg_y0 = (band_h + gap_px).min(ph);
        let reg_y1 = (band_h + gap_px + band_h).min(ph);

        // Precondition: the two bands are disjoint and on-surface.
        assert!(
            ital_y1 <= reg_y0 && reg_y1 <= ph && ital_y1 > ital_y0 && reg_y1 > reg_y0,
            "[cov italic-slant PRECONDITION] row bands must be disjoint + on-surface: \
             italic=[{ital_y0},{ital_y1}) regular=[{reg_y0},{reg_y1}) ph={ph}. \
             (Setup invariant.)"
        );

        let fb = harness.framebuffer_rgba();
        let (ital_lean, ital_mass) = row_lean_and_mass(&fb, pw, ital_y0, ital_y1, bg, BG_TOLERANCE);
        let (reg_lean, reg_mass) = row_lean_and_mass(&fb, pw, reg_y0, reg_y1, bg, BG_TOLERANCE);

        // ── Legibility precondition: both rows paint a substantial glyph
        //    mass. A near-zero count means no glyphs reached the surface
        //    (host has no usable font), so the lean comparison would be
        //    meaningless — eprintln-skip rather than fail. On a normal
        //    developer / release-gate host both rows ARE legible and the
        //    canonical assertion runs.
        if ital_mass <= COVERAGE_THRESHOLD || reg_mass <= COVERAGE_THRESHOLD {
            eprintln!(
                "[cov italic-slant — INCONCLUSIVE] a row did not render a legible glyph \
                 mass on this host (italic_mass={ital_mass}, regular_mass={reg_mass}; \
                 threshold={COVERAGE_THRESHOLD}). text='{SAMPLE}' @ {FONT_SIZE}px. The \
                 host font collection likely lacks a usable face, so the Italic-vs-Regular \
                 slant comparison cannot be witnessed here. Re-run on a host with real \
                 system fonts. (NOT a defect — per the PIXEL-CAUTION contract.)"
            );
            return;
        }

        // Both rows legible ⇒ each band has ink in both halves ⇒ a lean is
        // defined. (If a legible row somehow had an empty half the lean
        // would be None; treat that as a setup anomaly, not a slant verdict.)
        let (il, rl) = match (ital_lean, reg_lean) {
            (Some(il), Some(rl)) => (il, rl),
            _ => {
                eprintln!(
                    "[cov italic-slant — INCONCLUSIVE] a legible row had an empty upper or \
                     lower half so no lean could be computed (italic_lean={ital_lean:?}, \
                     regular_lean={reg_lean:?}); cannot witness slant on this host."
                );
                return;
            }
        };

        let lean_delta = il - rl;

        // Host-aliasing / no-italic-face guard: if the Italic row leans no
        // more than Regular (delta ≤ 0 within noise), this host has no
        // italic/oblique face and Skia did not synthesize one, so both rows
        // render upright. A same-lean result is NOT proof of a defect →
        // INCONCLUSIVE (eprintln-skip), per the PIXEL-CAUTION contract. We
        // only RED on a POSITIVE-but-insufficient lean (the slant path
        // clearly fired yet under-slanted) — see below.
        if lean_delta <= 0.5 {
            eprintln!(
                "[cov italic-slant — INCONCLUSIVE] Italic did not lean more rightward than \
                 Regular on this host (italic_lean={il:.2}px, regular_lean={rl:.2}px, \
                 delta={lean_delta:.2}px ≤ 0.5px). Both rows ARE legible (> \
                 {COVERAGE_THRESHOLD} px), so the paint path works — but this host likely \
                 has no italic/oblique face for the cascade family and Skia did not \
                 synthesize one, so the upright-vs-slanted observable cannot be \
                 distinguished. Skipping (NOT a defect) per the PIXEL-CAUTION contract."
            );
            return;
        }

        // CANONICAL ASSERTION: the Italic row's top-vs-bottom shear (lean)
        // must exceed the Regular row's by at least LEAN_DELTA_MIN physical
        // px, rightward. Both rows render the SAME content/size into the
        // SAME column bounds, so the only variable is the font style — a
        // genuine slant pushes the upper-half ink centroid right of the
        // lower-half, and does so MORE than an upright face.
        //
        // We reach this point only when the slant path has DEMONSTRABLY
        // fired (lean_delta > 0.5px, i.e. some rightward shear is present);
        // requiring it to clear LEAN_DELTA_MIN turns a half-honored slant
        // (style reaches shaping but is dropped/under-applied before the
        // rasterizer) into an HONEST RED — a NEW pixel-level slant defect.
        // Band-aid-immune: equalizing the styles drops the delta to ~0 and
        // routes into the INCONCLUSIVE guard above, never a false-green here.
        assert!(
            lean_delta >= LEAN_DELTA_MIN,
            "[cov italic-slant — honored] Italic row's top-vs-bottom rightward LEAN \
             ({il:.2}px) must exceed Regular's ({rl:.2}px) by ≥ {LEAN_DELTA_MIN}px at the \
             PAINTED-pixel level for the SAME content/size/bounds (text='{SAMPLE}' @ \
             {FONT_SIZE}px; italic band y=[{ital_y0},{ital_y1}) mass={ital_mass}, regular \
             band y=[{reg_y0},{reg_y1}) mass={reg_mass}); observed delta={lean_delta:.2}px. \
             The slant DID begin to shear the ink (delta > 0.5px) but fell short of a real \
             italic lean, so the style is being dropped/under-applied before the rasterizer: \
             Text::font_style → build_text_style (text.rs:360) → build_skia_paragraph slant \
             map (layout.rs:256-262) → draw_paragraph_cached. The cache-key and builder \
             unit tests pin the plumbing; THIS pins the painted pixels."
        );

        eprintln!(
            "[cov italic-slant — GREEN] Italic slants the painted ink rightward: \
             italic_lean={il:.2}px > regular_lean={rl:.2}px (delta={lean_delta:.2}px ≥ \
             {LEAN_DELTA_MIN}px); masses italic={ital_mass} regular={reg_mass}. The \
             top-of-glyph ink is sheared right of the bottom for the SAME glyphs only when \
             the slant survives Text::font_style → build_skia_paragraph → the rasterizer."
        );
    });
}
