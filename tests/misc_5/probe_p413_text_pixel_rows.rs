//! P4.13 probe T7 — end-to-end TEXT pixels through the production runtime.
//!
//! # Seam
//!
//! The full text pipeline, unit → pixel, exercised through the
//! production-shape in-process harness:
//!
//!   `WidgetApp::new_once(Box::new(column().gap(G).child(text(..))...))`
//!     → `HeadlessHarness::tick()`
//!       → `App::draw(MAIN, &mut SkiaPainter, size)`
//!         → `Runtime::layout` (tight root viewport `BoxConstraints{min==max==viewport}`,
//!            `crates/openapp-widget/src/runtime.rs` ~:5477)
//!         → `Runtime::paint` → `paint_subtree` recursive `children()` walk
//!           → `Text::paint` → `SkiaPainter::draw_paragraph_cached`
//!             → glyph pixels on the harness's owned `skia_safe::Surface`.
//!
//! The pixel observable is read back via the harness's
//! `count_non_background_pixels` / `region_has_non_background_pixel`
//! (the same `Surface::read_pixels` path that
//! `SkiaPainter::non_clear_pixel_count_for_test`
//! (`crates/openapp-paint/src/skia/painter.rs:608`) uses), against the
//! App-supplied window-clear (theme background) the harness pre-clears
//! to each tick (`crates/openapp-platform/src/headless.rs:486-496`).
//!
//! # What it pins (the TRUE observable; band-aid-immune)
//!
//! A multi-line text body — a `Column` (with a real inter-row `gap`) of
//! `N` legible `Text` rows whose summed intrinsic height (`N*row_h +
//! (N-1)*gap`) OVER-TALLS the window viewport — must render:
//!
//!   1. **Coverage.** Thousands of non-background (glyph) pixels across
//!      the frame — `N` rows of legible text at `FONT_SIZE` paint a
//!      large dark-pixel mass.
//!   2. **Glyph bands at the oracle-derived row positions.** For the
//!      first `PROBE_ROWS` rows, the glyph band centered on each row's
//!      correct y (`i*pitch + row_h/2`) contains glyph pixels.
//!   3. **CLEAR inter-row separators (no overlap).** The central strip
//!      of each inter-row `gap` region — which is PURE BACKGROUND in a
//!      correct pipeline because the gap carries no glyphs — must be
//!      free of glyph pixels. If adjacent rows overlap (the crush stacks
//!      them), the would-be gap fills with glyphs and this fails.
//!
//! # Intended status: RED (witnesses DEFECT A + amplifier)
//!
//! Under the TIGHT root viewport `BoxConstraints{min==max==viewport}`,
//! an over-tall `Column` of intrinsic-height leaves triggers Taffy's
//! DEFAULT `flex_shrink = 1.0` on the leaves (DEFECT A —
//! `leaf_style_from_constraints`, `crates/openapp-layout/src/layout_ctx.rs`
//! ~:62-71): the leaves are proportionally shrunk toward 0, the shrunk
//! height re-feeds and `measure_text`'s `constraints.constrain`
//! (`crates/openapp-layout/src/measure.rs` ~:154) LOSSILY clamps the
//! true (oracle) height down — body rows collapse to a few px of pitch
//! and stack/overlap. The amplifier (`Text::paint` shapes single-line
//! at `f32::INFINITY` with NO per-widget clip — `crates/openapp-widgets/
//! src/text.rs` ~:558-570) then paints full glyph blocks over the
//! crushed pitch, so the inter-row gaps fill with glyph ink (overlap).
//!
//! Result at HEAD: the probed rows collapse together — the inter-row
//! separator strips that are PURE BACKGROUND in a correct pipeline
//! instead carry glyph ink. The assertions fail at a GENUINE downstream
//! pixel observable (a measured non-background region), never at a
//! compile/setup/precondition error. A correct pipeline (preserving the
//! shaping oracle's per-row height + the gap through to placement) makes
//! every assertion GREEN.
//!
//! # Why GREEN is genuinely achievable (not a forced-fail)
//!
//! The probed observables use a real inter-row `gap` of `GAP` logical
//! px. A correct pipeline places row `i` at `y = i*(row_h+gap)`; the
//! glyph ink lives in `[i*pitch, i*pitch+row_h]` and the gap region
//! `[i*pitch+row_h, (i+1)*pitch]` is BACKGROUND. The separator strip we
//! sample is the CENTRAL `gap - 2*GAP_MARGIN` slice of that gap region —
//! strictly inside the background-only gap, so a correct pipeline yields
//! a clear strip. The crush eliminates the gap (rows overlap) → the
//! strip carries glyphs → RED.
//!
//! # Anchors
//!
//! Re-derived on this worktree (phase4.13-tests @ Phase 4.12):
//! - tight root viewport: `crates/openapp-widget/src/runtime.rs`
//!   `BoxConstraints { min: viewport, max: viewport }` (~:5477).
//! - `HeadlessHarness`: `crates/openapp-platform/src/headless.rs:196`,
//!   `count_non_background_pixels` (:715), `region_has_non_background_pixel`
//!   (:676), pre-clear to `App::clear_color(MAIN)` in `tick` (:486-496).
//! - `non_clear_pixel_count_for_test`: `crates/openapp-paint/src/skia/
//!   painter.rs:608`.
//! - shaping oracle: `openapp_text::TextLayoutEngine::layout(..).intrinsic_size()`
//!   (`crates/openapp-text/src/layout.rs:127`, `paragraph.rs:635`).
//! - Column `gap`: `crates/openapp-widgets/src/column.rs:151`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::paint::Paragraph; // `intrinsic_size()` is a trait method on LaidOutParagraph
use openapp::prelude::*;
use openapp_text::{TextLayoutEngine, TextStyle};
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). Deliberately SHORT (height) so the
/// multi-row body's summed intrinsic height OVER-TALLS the viewport,
/// forcing the tight-root-constraint flex-shrink crush (DEFECT A).
const WIN_W: f32 = 480.0;
const WIN_H: f32 = 160.0;

/// Body font size. Large enough that one row is unambiguously legible
/// (a fat glyph mass per row) and so the per-row pitch the CORRECT
/// pipeline produces is comfortably > a few px.
const FONT_SIZE: f32 = 24.0;

/// Inter-row gap (logical px). Gives a CORRECT pipeline a real
/// background separator between rows so the no-overlap assertion is
/// genuinely satisfiable when the pipeline is fixed.
const GAP: f32 = 16.0;

/// Number of text rows. `N*row_h + (N-1)*gap` (≈ 8*24 + 7*16 = 304px)
/// must exceed `WIN_H` (160px) so the column is over-tall and Taffy
/// proportionally shrinks the leaves.
const N_ROWS: usize = 8;

/// The per-row strings. Distinct, multi-character, all-caps-heavy so
/// each row paints a dense, easily-detected glyph band.
fn row_label(i: usize) -> String {
    format!("ROW {i:02} BODY LINE WITH LEGIBLE TEXT")
}

/// Tolerance for "is this pixel the (theme) background?" — small because
/// the window-clear is a solid fill.
const BG_TOLERANCE: u8 = 4;

#[test]
fn text_pixel_rows_render_thousands_of_pixels_in_separated_rows() {
    on_main(|| {
        // ── Shaping oracle: the TRUE per-row height (no defect). ─────
        //
        // This is the load-bearing reference: the pipeline MUST preserve
        // this per-row height through to placement. We use it to derive
        // the expected row pitch / y-bands.
        let style = TextStyle::plain(FONT_SIZE, Color::rgba(0, 0, 0, 0xFF));
        let oracle = {
            let engine = TextLayoutEngine::new();
            // Shape one representative row at the column's content width.
            // A single label fits on one line, so the oracle height ≈
            // one line (~font_size).
            let p = engine.layout(
                &row_label(0),
                &style,
                WIN_W,
                openapp_geo::LayoutDirection::Ltr,
            );
            p.intrinsic_size()
        };
        let row_h = oracle.height;
        assert!(
            row_h >= FONT_SIZE * 0.8,
            "[probe T7 PRECONDITION] shaping oracle row height {row_h} is implausibly \
             small for font_size {FONT_SIZE}; the oracle is the reference truth and must be \
             ~one line. (Setup invariant — not the witnessed observable.)"
        );
        // Per-row pitch a CORRECT pipeline produces: row height + gap.
        let pitch = row_h + GAP;

        // ── Build the production-shape body + harness. ───────────────
        //
        // A Column (with a real inter-row gap) of N legible Text rows.
        // Summed intrinsic height (N*row_h + (N-1)*gap ≈ 304px)
        // OVER-TALLS the 160px viewport → tight-root flex-shrink crush.
        let col = openapp_widget::build_arena::paint_build(|| {
            let mut col = column().gap(GAP);
            for i in 0..N_ROWS {
                col = col.child(text(row_label(i)).font_size(FONT_SIZE));
            }
            col
        });
        let app = WidgetApp::new_once(|| WidgetApp::root(col));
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

        // Drive a couple frames (first frame has registration-time
        // side-effects; the second is the steady-state paint).
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();
        // scale_factor = 1.0 → logical == physical for the harness default.

        // Sample the theme background from a top-right corner the body
        // text never reaches (rows are left-aligned, short labels).
        let bg = harness.pixel_at(pw - 2, 1);

        // ── PRONG A: coverage — thousands of glyph pixels. ───────────
        //
        // N legible rows of dense text MUST paint a large non-background
        // mass. A correct pipeline yields many thousands; the DEFECT-A
        // crush collapses this toward ~0.
        let total_non_bg = harness.count_non_background_pixels(0, 0, pw, ph, bg, BG_TOLERANCE);
        const COVERAGE_THRESHOLD: u32 = 3_000;
        assert!(
            total_non_bg > COVERAGE_THRESHOLD,
            "[probe T7 — DEFECT A coverage] expected > {COVERAGE_THRESHOLD} non-background \
             (glyph) pixels for a {N_ROWS}-row legible text body at font_size {FONT_SIZE}, \
             got {total_non_bg}. A collapse toward 0 witnesses the flex-shrink crush \
             (over-tall Column under the tight root viewport BoxConstraints{{min==max==viewport}} \
             → leaves proportionally shrunk → measure_text.constrain clamps the true row height \
             down). Shaping-oracle per-row height (the truth) = {row_h}px; pitch = {pitch}px; \
             viewport = {WIN_W}x{WIN_H}.",
        );

        // ── Probe geometry (oracle-derived; the CORRECT placement). ──
        //
        // Probe the first PROBE_ROWS rows (where a correct pipeline lands
        // the top rows; under the crush everything collapses into a thin
        // overlapping mass near the top). PROBE_ROWS rows fit within the
        // viewport even though the full body over-talls it: the upper
        // rows are the ones a correct pipeline places before clipping.
        const PROBE_ROWS: usize = 3;
        // Glyph band: a vertical window inside each row's glyph box,
        // centered on the row. row i glyph box = [i*pitch, i*pitch+row_h].
        let glyph_half_band = (row_h * 0.30).max(3.0);
        let row_center = |i: usize| -> f32 { (i as f32) * pitch + row_h * 0.5 };
        // Separator strip: the CENTRAL slice of the inter-row gap region.
        // gap region for (i, i+1) = [i*pitch+row_h, (i+1)*pitch]. The
        // central slice (minus a margin at each edge) is PURE BACKGROUND
        // in a correct pipeline.
        const GAP_MARGIN: f32 = 4.0;

        // Sanity: a correct pipeline's first PROBE_ROWS rows fit within
        // the viewport (so the bands/separators we sample are on-surface).
        let last_probe_bottom = (PROBE_ROWS as f32) * pitch;
        assert!(
            last_probe_bottom <= WIN_H + 1.0,
            "[probe T7 PRECONDITION] {PROBE_ROWS} oracle-placed rows (bottom at \
             {last_probe_bottom}px) must fit within the {WIN_H}px viewport so the sampled \
             bands/separators are on-surface. (Setup invariant.)"
        );

        // ── PRONG B: each probed row band contains glyphs. ───────────
        let mut band_has_glyphs = [false; PROBE_ROWS];
        for (i, slot) in band_has_glyphs.iter_mut().enumerate() {
            let c = row_center(i);
            let y0 = (c - glyph_half_band).max(0.0) as u32;
            let y1 = ((c + glyph_half_band) as u32).min(ph);
            *slot = harness.region_has_non_background_pixel(0, y0, pw, y1, bg, BG_TOLERANCE);
        }
        let bands_with_glyphs = band_has_glyphs.iter().filter(|b| **b).count();
        assert_eq!(
            bands_with_glyphs, PROBE_ROWS,
            "[probe T7 — DEFECT A separation] expected all {PROBE_ROWS} probed row bands \
             (each centered on the oracle-derived row y = i*{pitch} + {row_h}/2) to contain \
             glyph pixels, got {bands_with_glyphs}. Missing upper-row bands witness the \
             crush: rows collapse into a thin overlapping mass instead of occupying their \
             true per-row pitch. band_has_glyphs={band_has_glyphs:?}.",
        );

        // ── PRONG C: inter-row separators are CLEAR (no overlap). ────
        //
        // The central slice of each inter-row gap region is PURE
        // BACKGROUND in a correct pipeline. If adjacent rows overlap
        // (the crush + amplifier), the gap fills with glyph ink.
        let mut separators_clear = 0usize;
        for i in 0..(PROBE_ROWS - 1) {
            // gap region between row i and row i+1.
            let gap_lo = (i as f32) * pitch + row_h + GAP_MARGIN;
            let gap_hi = ((i + 1) as f32) * pitch - GAP_MARGIN;
            assert!(
                gap_hi > gap_lo,
                "[probe T7 PRECONDITION] inter-row gap strip is degenerate \
                 (gap={GAP}, margin={GAP_MARGIN}); widen GAP. (Setup invariant.)"
            );
            let y0 = gap_lo as u32;
            let y1 = (gap_hi as u32).min(ph);
            let gap_has_glyphs =
                harness.region_has_non_background_pixel(0, y0, pw, y1, bg, BG_TOLERANCE);
            if !gap_has_glyphs {
                separators_clear += 1;
            }
        }
        assert_eq!(
            separators_clear,
            PROBE_ROWS - 1,
            "[probe T7 — DEFECT A overlap] expected all {} inter-row separator strips \
             (the central, background-only slice of each gap region between adjacent \
             oracle-placed rows) to be CLEAR of glyphs, got {separators_clear} clear. \
             A non-clear separator means adjacent rows OVERLAP — the crush eliminates the \
             {GAP}px gap (over-tall Column shrunk under the tight root viewport) and the \
             amplifier (Text::paint shapes single-line at f32::INFINITY with no per-widget \
             clip) paints full glyph blocks over the crushed pitch. \
             row_h={row_h}px, pitch={pitch}px, glyph_half_band={glyph_half_band}px.",
            PROBE_ROWS - 1,
        );
    });
}
