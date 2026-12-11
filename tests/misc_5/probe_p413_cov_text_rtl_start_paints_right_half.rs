//! P4.13 COVERAGE probe — a pure-RTL (Arabic) `Text` with the default
//! `Start` alignment paints its glyph ink on the RIGHT side of its box,
//! whereas a Latin `Start` run paints on the LEFT. This is the bidi
//! base-direction PAINT-ORDER observable read back at the PIXEL.
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. Positive-path CORRECTNESS. For a left-to-right script,
//! the `Start` edge is the LEFT edge of the box, so a short Latin word in
//! a wide box inks the left portion. For a right-to-left script (Arabic /
//! Hebrew), the `Start` edge is the RIGHT edge, so a short RTL word with
//! the SAME `Start` alignment must ink the RIGHT portion. The observable
//! is the **x-centroid of the non-background (glyph) pixels** in each
//! Text's row band, read back through the production paint/raster pipeline
//! via `HeadlessHarness` — the same readback the sibling Center-centroid
//! probe uses (`tests/probe_p413_cov_text_align_center_centroid.rs`).
//!
//! # Seam (re-derived by grep on this worktree — phase4.13-tests)
//!
//!   `WidgetApp::new(Box::new(column().align(AlignItems::Stretch)
//!        .child(text(LATIN).font_size(..).text_align(Start))   // row 0
//!        .child(text(ARABIC).font_size(..).text_align(Start))))` // row 1
//!     → `HeadlessHarness::tick_n(2)` (crates/openapp-platform/src/headless.rs:553)
//!       → `App::draw` → `Runtime::layout` (tight root viewport; the
//!          column's EXPLICIT `AlignItems::Stretch` pins each child's
//!          cross-axis box to the parent max — `flex_helper.rs:470` →
//!          `width: parent_c.max.width` — so each Text's bounds IS the
//!          full window width. NOTE: the DEFAULT `column()` uses
//!          `AlignItems::Start` (`column.rs:102`), which gives a
//!          CONTENT-width box; without the explicit Stretch the short
//!          Arabic run's box would be ~content-wide and the
//!          alignment-within-box observable below would be untestable
//!          (the cross-axis-stretch DEFAULT is a Phase-4.15 / `p5i18n-20`
//!          concern). Setting Stretch here is a witness-PREMISE fix, not
//!          an assertion change — the prong-2/3 right-bias assertions are
//!          unchanged and still pin the BiDi base direction.)
//!       → `Runtime::paint` → `paint_subtree`
//!         → `Text::paint` (crates/openapp-widgets/src/text.rs:558-570)
//!           — NOTE the align field is dropped at paint:
//!             `let _ = self.align;` (text.rs:547, "honoured at paint
//!             origin; Phase 2 uses real bidi-aware align")
//!           → `with_cached_paragraph(content, theme)` (text.rs:432)
//!             → `build_paragraph` (text.rs:400; shapes single-line @
//!               `f32::INFINITY`, no align/base-direction applied)
//!           → `painter.draw_paragraph_cached(arc, bounds.origin)` (text.rs:569)
//!         → glyph pixels on the harness's owned `skia_safe::Surface`,
//!           read back via `framebuffer_rgba` (headless.rs:618).
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! Both rows use the SAME `Start` alignment in the SAME wide bounds. The
//! ONLY difference is the script's base direction. So:
//!
//!   1. **Latin Start inks the LEFT.** `centroid_x(Latin)` sits in the
//!      left portion of the wide box (well left of mid-x).
//!   2. **RTL Start inks the RIGHT.** `centroid_x(Arabic)` sits in the
//!      right portion (well right of mid-x) — the RTL `Start` edge is the
//!      right edge.
//!   3. **RTL is strictly right of Latin.** `centroid_x(Arabic)` >
//!      `centroid_x(Latin)` by a clear margin — base direction ACTUALLY
//!      moved the ink across the box.
//!
//! Prong 2 / prong 3 FAIL if the paint pipeline ignores base direction
//! and inks the RTL run at the bounds origin (the LEFT) exactly like the
//! Latin run — i.e. both centroids coincide on the left. None of the
//! assertions is trivially true: prong 1 alone would pass for an
//! all-left layout, but prongs 2+3 require the RTL run to be displaced
//! to the right.
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. GREEN if RTL base-direction `Start` alignment is
//! honored at paint (RTL inks right, Latin inks left). If the RTL run
//! inks the LEFT like LTR, that is a VALID RED witness that RTL
//! base-direction alignment is NOT applied at paint (consistent with the
//! dropped-align seam `let _ = self.align;` at text.rs:547 and the
//! origin-only draw `draw_paragraph_cached(arc, bounds.origin)`). The
//! probe does NOT weaken, `#[ignore]`, or band-aid to force GREEN either
//! way. Either outcome is a legitimate committed probe.
//!
//! # CI-portability guard
//!
//! Arabic rendering depends on a host RTL font (Skia's default FontMgr
//! resolves it through the fallback chain). If the Arabic row produces
//! ~no ink on a host with no Arabic-covering font (the `.notdef` box may
//! itself be ~0 ink), the direction assertion is meaningless. The probe
//! therefore SKIPs prongs 2+3 (with a printed note) when the Arabic
//! band's ink mass is below a small threshold — mirroring the
//! `notdef`/zero-width host guards in
//! `crates/openapp-text/tests/probe_2/probe_p413_cov_text_rtl_caret_decreasing_x.rs`.
//! The Latin prong (1) always runs.
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! - `tests/probe_p413_cov_text_align_center_centroid.rs` — pixel
//!   centroid, but Latin-only Center-vs-Start; no RTL, no base-direction.
//! - `crates/openapp-text/tests/probe_2/probe_p413_cov_text_rtl_caret_decreasing_x.rs`
//!   — RTL, but at the GEOMETRY/caret seam (`caret_rect` x-direction),
//!   NOT the pixel paint/raster pipeline.
//! - `crates/openapp-widgets/tests/seam_9/seam_edge_c15_multi_script_font_fallback.rs`
//!   & `crates/openapp-text/tests/misc_3/font_fallback_multi_script.rs` —
//!   multi-script SHAPING (notdef count, no-crash), not pixel paint-order
//!   or alignment direction.
//! - `tests/probe_p413_text_pixel_rows.rs` (T7) — Latin vertical row
//!   coverage/overlap, not horizontal bidi bias.
//! NO existing test exercises RTL alignment or any RTL paint at the pixel.
//! This probe is unique.
//!
//! # Anchors (re-derived by grep on this worktree)
//!
//! - `text` builder: crates/openapp-widgets/src/text.rs:520.
//! - `text_align` builder: text.rs:259; align dropped at paint: text.rs:547.
//! - `Text::paint`: text.rs:558-570; `build_paragraph`: text.rs:400;
//!   `draw_paragraph_cached(arc, origin)`: crates/openapp-paint/src/painter.rs.
//! - `TextAlign` / `text` / `column` / `WidgetApp` / `Size` via
//!   `openapp::prelude::*` (crates/openapp/src/lib.rs:530,538,887,900).
//! - `HeadlessHarness::{new,tick_n,physical_size,pixel_at,framebuffer_rgba}`:
//!   crates/openapp-platform/src/headless.rs:259,553,327,640,618.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp_layout::AlignItems; // explicit cross-axis Stretch → full-width Text box
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). Deliberately WIDE so a short word — with
/// either base direction — has plenty of horizontal room: Latin Start at
/// the far left vs RTL Start at the far right are well separated across
/// the box. TALL enough that two short single-line rows fit comfortably
/// with no flex-shrink crush.
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 200.0;

/// Body font size — large enough to paint a dense, easily-detected glyph
/// band whose centroid is well defined.
const FONT_SIZE: f32 = 28.0;

/// A SHORT Latin word (relative to the wide window) so its Start-aligned
/// ink sits clearly in the LEFT portion. "HI" matches the sibling
/// centroid probe's label.
const LATIN: &str = "HI";

/// A SHORT pure-RTL (Arabic) word: "مرحبا" (marhaba / "hello"). Pure RTL
/// — every codepoint is in the Arabic block (U+0627..U+064A), so the
/// run's base direction is unambiguously right-to-left. If RTL Start is
/// honored, its ink lands in the RIGHT portion of the wide box.
const ARABIC: &str = "مرحبا";

/// Tolerance for "is this pixel the (theme) background?" — small because
/// the window-clear is a solid fill.
const BG_TOLERANCE: u8 = 6;

/// Minimum glyph-pixel mass for an RTL band to be considered "actually
/// rendered" on this host. Below this we cannot trust the direction
/// observable (no Arabic-covering font; the `.notdef` box may itself be
/// near-empty) and SKIP prongs 2+3.
const RTL_INK_FLOOR: u64 = 8;

/// Compute the x-centroid (and pixel count) of non-background pixels in
/// the physical band `[0, w) × [y0, y1)`. Returns `None` if empty.
fn band_centroid_x(
    rgba: &[u8],
    width: u32,
    y0: u32,
    y1: u32,
    bg: [u8; 4],
    tol: u8,
) -> Option<(f32, u64)> {
    let row_bytes = (width as usize) * 4;
    let mut sum_x: u64 = 0;
    let mut count: u64 = 0;
    for y in y0..y1 {
        for x in 0..width {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px
                .iter()
                .zip(bg.iter())
                .any(|(a, b)| (*a as i16 - *b as i16).unsigned_abs() > tol as u16);
            if distinct {
                sum_x += x as u64;
                count += 1;
            }
        }
    }
    if count == 0 {
        None
    } else {
        Some((sum_x as f32 / count as f32, count))
    }
}

#[test]
fn rtl_start_text_inks_right_half_vs_latin_start_left() {
    on_main(|| {
        // ── Build the production-shape body + harness. ───────────────
        //
        // Row 0: a SHORT Latin word, Start-aligned.
        // Row 1: a SHORT Arabic word, Start-aligned (the SAME alignment).
        // `align(AlignItems::Stretch)` pins each child's cross-axis box to
        // the parent max (`flex_helper.rs:470` → `width: parent_c.max.width`),
        // so each Text's bounds IS the full window width — the horizontal
        // room each base direction needs to land its ink on its OWN start
        // edge (Latin → left, RTL → right). The DEFAULT `column()` uses
        // `AlignItems::Start` (content-width box); the cross-axis-stretch
        // DEFAULT is a Phase-4.15 / `p5i18n-20` concern, so the box width is
        // requested EXPLICITLY here. This is a premise fix only — the
        // right-bias assertions (prongs 2/3) are unchanged.
        // w5-105a (owner ruling): a label starts where its WINDOW starts —
        // the right-to-left row is read in a right-to-left window (where an
        // Arabic interface shows it), the Latin row in a left-to-right one,
        // and the right-to-left row in a left-to-right window now inks LEFT
        // (the ruled arm below).
        let render = |dir: openapp_geo::LayoutDirection| {
            let col = || {
                WidgetApp::root(
                    column()
                        .align(AlignItems::Stretch)
                        .child(
                            text(LATIN)
                                .font_size(FONT_SIZE)
                                .text_align(TextAlign::Start),
                        )
                        .child(
                            text(ARABIC)
                                .font_size(FONT_SIZE)
                                .text_align(TextAlign::Start),
                        ),
                )
            };
            let app = WidgetApp::new(col);
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: WIN_W,
                    height: WIN_H,
                };
                // api-deref-removal: the window opens with its direction (its config).
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .window_config(openapp::WindowConfig::default().layout_direction(dir))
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
            let mid_x = (pw as f32) / 2.0;

            // Sample the theme background from a far corner the text never
            // reaches (short rows; plenty of empty space top-right).
            let bg = harness.pixel_at(pw - 2, 1);

            let rgba = harness.framebuffer_rgba();

            // ── Locate the two row bands by scanning for glyph-bearing rows. ─
            //
            // Find every row that contains ANY glyph pixel, then split the
            // glyph-bearing rows at the largest internal vertical gap. The two
            // short single-line rows are vertically disjoint in a non-crushed
            // column, so the upper band is row 0 (Latin) and the lower band is
            // row 1 (Arabic). This matches the sibling centroid probe's
            // row-finding so it is robust to host-specific font metrics +
            // flex placement.
            let row_bytes = (pw as usize) * 4;
            let mut glyph_rows: Vec<u32> = Vec::new();
            for y in 0..ph {
                let mut row_has_glyph = false;
                for x in 0..pw {
                    let off = (y as usize) * row_bytes + (x as usize) * 4;
                    let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
                    let distinct = px
                        .iter()
                        .zip(bg.iter())
                        .any(|(a, b)| (*a as i16 - *b as i16).unsigned_abs() > BG_TOLERANCE as u16);
                    if distinct {
                        row_has_glyph = true;
                        break;
                    }
                }
                if row_has_glyph {
                    glyph_rows.push(y);
                }
            }

            // PRECONDITION (setup invariant — not the witnessed observable):
            // the Latin row at minimum must paint *some* ink, and there must
            // be a vertical gap separating the two rows so we can split them.
            // (If the Arabic row produces no ink, the upper Latin band still
            // populates `glyph_rows`; the gap-split then yields a degenerate
            // lower band that the RTL_INK_FLOOR guard handles below.)
            assert!(
                !glyph_rows.is_empty(),
                "[probe cov:text_rtl PRECONDITION] no glyph pixels found anywhere — \
                 even the Latin row {LATIN:?} painted nothing. Window {WIN_W}x{WIN_H}, \
                 font {FONT_SIZE}, bg {bg:?}. (Setup invariant: the text must render at all.)"
            );

            let top = *glyph_rows.first().unwrap();
            let bottom = *glyph_rows.last().unwrap();
            // Largest internal vertical gap (run of non-glyph rows) between
            // consecutive glyph rows — the inter-row separator.
            let mut split_after = top;
            let mut best_gap = 0u32;
            for w in glyph_rows.windows(2) {
                let gap = w[1] - w[0];
                if gap > best_gap {
                    best_gap = gap;
                    split_after = w[0];
                }
            }
            assert!(
                best_gap >= 2,
                "[probe cov:text_rtl PRECONDITION] the two single-line rows are not \
                 vertically separable (largest internal gap = {best_gap}px between glyph \
                 rows spanning [{top}, {bottom}]). The two rows may have collapsed onto \
                 each other (flex-shrink crush?), or the Arabic row produced no ink at all \
                 (then there is only ONE band). Widen WIN_H or lower FONT_SIZE. (Setup \
                 invariant — not the witnessed observable.) glyph_rows={glyph_rows:?}"
            );

            // Upper band = Latin (row 0): [top, split_after]. Lower band =
            // Arabic (row 1): (split_after, bottom].
            let latin_y0 = top;
            let latin_y1 = split_after + 1;
            let arabic_y0 = split_after + best_gap;
            let arabic_y1 = bottom + 1;
            (
                rgba, pw, ph, bg, mid_x, latin_y0, latin_y1, arabic_y0, arabic_y1,
            )
        };
        let (rgba, pw, ph, bg, mid_x, latin_y0, latin_y1, ltr_arabic_y0, ltr_arabic_y1) =
            render(openapp_geo::LayoutDirection::Ltr);
        let (rgba_rtl, _, _, bg_rtl, _, _, _, arabic_y0, arabic_y1) =
            render(openapp_geo::LayoutDirection::Rtl);

        let (latin_cx, latin_n) = band_centroid_x(&rgba, pw, latin_y0, latin_y1, bg, BG_TOLERANCE)
            .expect(
                "[probe cov:text_rtl PRECONDITION] upper (Latin) band has no glyph pixels \
                 after row split — band partition is wrong.",
            );

        // PRECONDITION: the Latin band carries a non-trivial ink mass so
        // its centroid is statistically meaningful.
        assert!(
            latin_n >= RTL_INK_FLOOR,
            "[probe cov:text_rtl PRECONDITION] Latin band ink mass too small to centroid \
             (latin_n={latin_n}); the label {LATIN:?} must paint a dense band. \
             (Setup invariant.)"
        );

        // ── PRONG 1: Latin Start ink-centroid clearly LEFT of mid-x. ──
        //
        // The LTR Start edge is the LEFT edge: a short Latin word in a
        // wide box inks the left portion (left ~40%). This is the contrast
        // baseline and always runs (host-portable: Latin is universally
        // covered).
        let latin_upper_bound = (pw as f32) * 0.40;
        assert!(
            latin_cx < latin_upper_bound,
            "[probe cov:text_rtl — Latin NOT left-biased] x-centroid of the Latin Start \
             Text's glyph ink ({latin_cx:.1}px) must sit in the LEFT portion of the wide \
             box (< {latin_upper_bound:.1}px = 40% of width {pw}), got {latin_cx:.1}px. \
             A LTR Start run should ink at the left (bounds origin). If it is centered / \
             right-shifted the contrast baseline is broken — investigate flex cross-axis \
             placement of the row's bounds.origin. latin band y=[{latin_y0},{latin_y1}), \
             ink mass {latin_n}px, window {pw}x{ph}.",
        );

        // ── RULED ARM (w5-105a): the right-to-left row in a LEFT-to-right window
        // starts where that window starts — its ink sits in the LEFT portion. ──
        if let Some((cx, n)) =
            band_centroid_x(&rgba, pw, ltr_arabic_y0, ltr_arabic_y1, bg, BG_TOLERANCE)
        {
            if n >= RTL_INK_FLOOR {
                assert!(
                    cx < (pw as f32) * 0.40,
                    "[probe cov:text_rtl — ruled arm] the right-to-left row ({:?}) in a LEFT-to-right window \
                     must ink the LEFT portion (< 40% of width {pw}) — a label starts where its \
                     window starts (w5-105a); got x-centroid {cx:.1}px",
                    ARABIC
                );
            }
        }

        // ── RTL band: read its ink mass; apply the host-font guard. ───
        let arabic = band_centroid_x(&rgba_rtl, pw, arabic_y0, arabic_y1, bg_rtl, BG_TOLERANCE);
        let (arabic_cx, arabic_n) = match arabic {
            Some(v) => v,
            None => {
                eprintln!(
                    "[probe cov:text_rtl SKIP prongs 2+3] the Arabic band \
                     y=[{arabic_y0},{arabic_y1}) has ZERO glyph pixels — no Arabic-covering \
                     font on this host. The Latin prong (1) passed; the RTL direction \
                     observable is not testable here. (CI-portability guard.)"
                );
                return;
            }
        };
        if arabic_n < RTL_INK_FLOOR {
            eprintln!(
                "[probe cov:text_rtl SKIP prongs 2+3] the Arabic band painted only \
                 {arabic_n}px (< floor {RTL_INK_FLOOR}) — likely no Arabic-covering font on \
                 this host (near-empty `.notdef`). The Latin prong (1) passed; the RTL \
                 direction observable is not testable here. (CI-portability guard.) \
                 arabic band y=[{arabic_y0},{arabic_y1}), window {pw}x{ph}."
            );
            return;
        }

        // ── PRONG 2: RTL Start ink-centroid clearly RIGHT of mid-x. ───
        //
        // The RTL Start edge is the RIGHT edge: a short Arabic word with
        // the SAME Start alignment must ink the RIGHT portion (right
        // ~40%, i.e. centroid > 60% of width). This is the load-bearing
        // bidi paint-order witness.
        let arabic_lower_bound = (pw as f32) * 0.60;
        assert!(
            arabic_cx > arabic_lower_bound,
            "[probe cov:text_rtl — RTL Start NOT right-biased] x-centroid of the Arabic \
             ({ARABIC:?}) Start Text's glyph ink ({arabic_cx:.1}px) must sit in the RIGHT \
             portion of the wide box (> {arabic_lower_bound:.1}px = 60% of width {pw}), got \
             {arabic_cx:.1}px. For a pure-RTL run the Start edge is the RIGHT edge, so the \
             ink belongs on the right. RTL ink at/near the LEFT (like LTR) witnesses that \
             RTL BASE-DIRECTION alignment is NOT applied at paint: `Text::paint` drops the \
             align field (`let _ = self.align;` text.rs:547), `build_paragraph` shapes \
             single-line @ INFINITY with no base direction (text.rs:400), and \
             `draw_paragraph_cached(arc, bounds.origin)` (text.rs:569) draws at the LEFT \
             origin regardless of script. arabic band y=[{arabic_y0},{arabic_y1}), ink \
             mass {arabic_n}px, latin_cx={latin_cx:.1}, mid_x={mid_x:.1}, window {pw}x{ph}.",
        );

        // ── PRONG 3: RTL centroid STRICTLY right of Latin centroid. ───
        //
        // Base direction ACTUALLY moved the ink across the box: with the
        // SAME Start alignment, RTL > Latin by a clear margin (≥ 20% of
        // width). If base direction were ignored, both runs would ink at
        // the same left origin and the centroids would coincide → fails.
        let dir_margin = (pw as f32) * 0.20;
        assert!(
            arabic_cx > latin_cx + dir_margin,
            "[probe cov:text_rtl — base direction did NOT move ink] Arabic Start centroid \
             ({arabic_cx:.1}px) must be strictly RIGHT of Latin Start centroid \
             ({latin_cx:.1}px) by ≥ {dir_margin:.1}px (20% of width {pw}), got Δ={:.1}px. \
             With identical Start alignment, coinciding centroids witness that the paint \
             pipeline ignores script base direction — both runs ink at `bounds.origin` \
             (the LEFT). See text.rs:547 (`let _ = self.align;`) + text.rs:569 \
             (`draw_paragraph_cached(arc, bounds.origin)`). arabic ink {arabic_n}px, \
             latin ink {latin_n}px, window {pw}x{ph}.",
            arabic_cx - latin_cx,
        );
    });
}
