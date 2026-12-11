//! P4.13 COVERAGE probe — `text_align` Center moves the painted ink
//! mass toward the horizontal center of the Text's bounds.
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. Positive-path CORRECTNESS: prove that a `Center`-aligned
//! `Text` paints its glyph ink near the horizontal mid-line of its (wide)
//! bounds, whereas an otherwise-identical `Start`-aligned `Text` paints
//! its ink in the left portion. The observable is the **x-centroid of the
//! non-background (glyph) pixels** in each Text's row band, read back
//! through the production paint/raster pipeline via `HeadlessHarness`.
//!
//! # Seam (re-derived on this worktree — phase4.13-tests)
//!
//!   `WidgetApp::new(Box::new(column().child(text(short).text_align(Center))
//!                                    .child(text(short).text_align(Start))))`
//!     → `HeadlessHarness::tick()`  (crates/openapp-platform/src/headless.rs:486)
//!       → `App::draw(MAIN, &mut SkiaPainter, size)`
//!         → `Runtime::layout` (tight root viewport) → flex column
//!            (each child stretches to the full window width on the cross
//!            axis → each Text's bounds is the full window width)
//!         → `Runtime::paint` → `paint_subtree`
//!           → `Text::paint`  (crates/openapp-widgets/src/text.rs:558-570)
//!             → `with_cached_paragraph(content, theme)` (text.rs:432)
//!               → `build_paragraph` (text.rs:400; shapes single-line @ INFINITY)
//!             → `painter.draw_paragraph_cached(arc, bounds.origin)` (text.rs:569)
//!           → glyph pixels on the harness's owned `skia_safe::Surface`.
//!
//! The pixel observable is read back via the harness's
//! `framebuffer_rgba` (the same `Surface::read_pixels` explicit-RGBA8888
//! path the golden harness uses), against the App-supplied window-clear
//! (theme background) the harness pre-clears each tick (headless.rs:486-496).
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! For a Center Text whose short label sits in a WIDE bounds (the full
//! window width), the painted ink mass MUST be centered: the x-centroid
//! of the glyph pixels in that Text's row band must land near the window
//! mid-line. For an otherwise-identical Start Text, the ink mass sits in
//! the LEFT portion: its centroid is well left of mid-x. Concretely:
//!
//!   1. **Center is centered.** `centroid_x(Center)` within ±15% of the
//!      window mid-x.
//!   2. **Start is left-biased.** `centroid_x(Start)` clearly left of
//!      mid-x (in the left ~40% of the window).
//!   3. **Center is strictly right of Start.** `centroid_x(Center)` >
//!      `centroid_x(Start)` by a clear margin — the alignment ACTUALLY
//!      shifted the ink.
//!
//! These would all FAIL if Center alignment regressed (e.g. Center
//! rendered identically to Start at the bounds origin): the centroids
//! would coincide and #1/#3 would break. So none of the assertions is
//! trivially true.
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! This is a POSITIVE-PATH probe. If the feature works, it is GREEN. If
//! it FAILS, it has surfaced a NEW bug (Center alignment not honored in
//! the paint/raster pipeline) — a VALID RED witness. The probe does NOT
//! weaken its assertions, `#[ignore]`, or band-aid to force GREEN either
//! way. Either outcome is a legitimate committed probe.
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! `crates/openapp-widgets/tests/seam_9/seam_p3_7_10_text_a11y_and_paint.rs`
//! samples glyph color / dark pixels but only for the DEFAULT Start
//! alignment via `render_text_with_color` (no align variation, no
//! centroid). `tests/p1_8_6_visual_smoke.rs` renders a Centered text with
//! pixel-PRESENCE only. NO existing test computes a pixel centroid or
//! compares Center-vs-Start ink position. This probe is unique.
//!
//! # Anchors (re-derived by grep on this worktree)
//!
//! - `text_align` builder: crates/openapp-widgets/src/text.rs:259.
//! - `TextAlign::{Start,Center,End}`: re-export at text.rs:70 (from
//!   openapp_style); reachable via `openapp::prelude::TextAlign`.
//! - `Text::paint`: text.rs:558-570; `with_cached_paragraph`: text.rs:432;
//!   `build_paragraph`: text.rs:400; `draw_paragraph_cached(arc, origin)`:
//!   crates/openapp-paint/src/painter.rs:165.
//! - `HeadlessHarness`: crates/openapp-platform/src/headless.rs:196;
//!   `framebuffer_rgba` (:618), `pixel_at` (:640), pre-clear in `tick`
//!   (:486-496).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). Deliberately WIDE so a Center-aligned
/// short label has plenty of room to shift its ink mass toward mid-x
/// (vs a Start label pinned to the left). TALL enough that two short
/// rows fit comfortably with no flex-shrink crush (the body's summed
/// intrinsic height is ~2 lines ≪ the viewport height).
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 200.0;

/// Body font size — large enough that the short label paints a dense,
/// easily-detected glyph band whose centroid is well-defined.
const FONT_SIZE: f32 = 28.0;

/// A SHORT label (relative to the wide window) so that aligning it
/// Center vs Start produces a clearly different ink x-position. A long
/// label that fills the width would make Start and Center coincide.
const LABEL: &str = "HI";

/// Tolerance for "is this pixel the (theme) background?" — small because
/// the window-clear is a solid fill.
const BG_TOLERANCE: u8 = 6;

/// Compute the x-centroid (and pixel count) of non-background pixels in
/// the physical band `[0, w) × [y0, y1)`. Returns `None` if the band has
/// no glyph pixels.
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
            // Non-background on any channel beyond tolerance.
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
fn text_align_center_ink_centroid_near_mid_x_vs_start_left() {
    on_main(|| {
        // ── Build the production-shape body + harness. ───────────────
        //
        // Row 0: a SHORT label, Center-aligned, in a wide bounds.
        // Row 1: the SAME short label, Start-aligned (the default; set
        //        explicitly for clarity), in the same wide bounds.
        // A flex column stretches each child to the full window width on
        // the cross axis, so each Text's bounds IS the full window width
        // — the room a Center alignment needs to shift the ink to mid-x.
        // `AlignItems::Stretch` so each child's cross-axis (width) bounds is
        // the full window width — the room a Center alignment needs to shift
        // its ink to mid-x. `column()` defaults to `AlignItems::Start`
        // (column.rs:102), which would size each child to its INTRINSIC width
        // (the short label), collapsing the Center/Start ink positions and
        // making PRONG 1 + PRONG 3 unsatisfiable.
        let col = || {
            WidgetApp::root(
                column()
                    .align(AlignItems::Stretch)
                    .child(
                        text(LABEL)
                            .font_size(FONT_SIZE)
                            .text_align(TextAlign::Center),
                    )
                    .child(
                        text(LABEL)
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
        let mid_x = (pw as f32) / 2.0;

        // Sample the theme background from a far corner the text never
        // reaches (short rows, plenty of empty space top-right).
        let bg = harness.pixel_at(pw - 2, 1);

        let rgba = harness.framebuffer_rgba();

        // ── Locate the two row bands by scanning for glyph-bearing rows. ─
        //
        // Rather than hard-code per-row y (which depends on host font
        // metrics + flex placement), find every row that contains a
        // glyph pixel, then split the glyph-bearing rows into the upper
        // half (Center row) and lower half (Start row). The two short
        // single-line rows are vertically disjoint in a non-crushed
        // column, so the upper band is the Center text and the lower band
        // is the Start text.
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
        // both rows must paint *some* ink, and there must be a vertical
        // gap separating the two single-line rows so we can split them.
        assert!(
            !glyph_rows.is_empty(),
            "[probe cov:text_align PRECONDITION] no glyph pixels found anywhere — \
             the two Text rows painted nothing. Window {WIN_W}x{WIN_H}, font {FONT_SIZE}, \
             label {LABEL:?}, bg {bg:?}. (Setup invariant: the text must render at all.)"
        );

        let top = *glyph_rows.first().unwrap();
        let bottom = *glyph_rows.last().unwrap();
        // Find the largest internal vertical gap (run of non-glyph rows)
        // between consecutive glyph rows — the inter-row separator.
        let mut split_after = top; // y after which the lower band begins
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
            "[probe cov:text_align PRECONDITION] the two single-line rows are not \
             vertically separable (largest internal gap = {best_gap}px between glyph \
             rows spanning [{top}, {bottom}]). The two rows may have collapsed onto each \
             other; widen WIN_H or lower FONT_SIZE. (Setup invariant — not the witnessed \
             observable.) glyph_rows={glyph_rows:?}"
        );

        // Upper band = Center row: [top, split_after]. Lower band = Start
        // row: (split_after, bottom]. Add 1px inclusivity at the bottom.
        let center_y0 = top;
        let center_y1 = split_after + 1;
        let start_y0 = split_after + best_gap; // first glyph row of the lower band
        let start_y1 = bottom + 1;

        let (center_cx, center_n) =
            band_centroid_x(&rgba, pw, center_y0, center_y1, bg, BG_TOLERANCE).expect(
                "[probe cov:text_align PRECONDITION] upper (Center) band has no glyph pixels \
                 after row split — band partition is wrong.",
            );
        let (start_cx, start_n) = band_centroid_x(&rgba, pw, start_y0, start_y1, bg, BG_TOLERANCE)
            .expect(
                "[probe cov:text_align PRECONDITION] lower (Start) band has no glyph pixels \
                 after row split — band partition is wrong.",
            );

        // PRECONDITION: both bands carry a non-trivial ink mass so the
        // centroids are statistically meaningful.
        assert!(
            center_n >= 8 && start_n >= 8,
            "[probe cov:text_align PRECONDITION] band ink masses too small to centroid \
             (center_n={center_n}, start_n={start_n}); the label {LABEL:?} must paint a \
             dense band. (Setup invariant.)"
        );

        // ── PRONG 1: Center ink-centroid near the window mid-line. ───
        //
        // A correctly Center-aligned short label in a wide bounds lands
        // its ink mass near mid-x. Allow ±15% of the window width.
        let center_tol = (pw as f32) * 0.15;
        assert!(
            (center_cx - mid_x).abs() <= center_tol,
            "[probe cov:text_align — Center NOT centered] x-centroid of the Center Text's \
             glyph ink ({center_cx:.1}px) must be within ±{center_tol:.1}px of the window \
             mid-line ({mid_x:.1}px), got |Δ|={:.1}px. A Center label whose ink stays at the \
             LEFT (near the bounds origin) means the paint pipeline DROPPED the alignment: \
             `Text::paint` (text.rs:558-570) shapes via `build_paragraph` (text.rs:400, which \
             does NOT reference self.align) and draws at `bounds.origin` via \
             `draw_paragraph_cached(arc, origin)` — no box width, no align offset. \
             center band y=[{center_y0},{center_y1}), ink mass {center_n}px, window {pw}x{ph}.",
            (center_cx - mid_x).abs(),
        );

        // ── PRONG 2: Start ink-centroid clearly LEFT of mid-x. ───────
        //
        // The default Start alignment pins the short label's ink to the
        // left portion of the wide bounds. Its centroid sits well left of
        // mid-x (in the left ~40%). This is the contrast baseline.
        let start_upper_bound = (pw as f32) * 0.40;
        assert!(
            start_cx < start_upper_bound,
            "[probe cov:text_align — Start NOT left-biased] x-centroid of the Start Text's \
             glyph ink ({start_cx:.1}px) must sit in the left portion of the wide bounds \
             (< {start_upper_bound:.1}px = 40% of width {pw}), got {start_cx:.1}px. If the \
             Start label's ink is centered/right-shifted, the contrast baseline is broken — \
             investigate flex cross-axis placement of the row's bounds.origin.",
        );

        // ── PRONG 3: Center centroid STRICTLY right of Start centroid. ─
        //
        // The alignment ACTUALLY shifted the ink: Center > Start by a
        // clear margin (≥ 10% of width). If Center alignment were dropped,
        // both rows would paint identical glyphs at the same bounds.origin
        // and the centroids would coincide → this fails.
        let shift_margin = (pw as f32) * 0.10;
        assert!(
            center_cx > start_cx + shift_margin,
            "[probe cov:text_align — alignment did NOT shift ink] Center centroid \
             ({center_cx:.1}px) must be strictly right of Start centroid ({start_cx:.1}px) \
             by ≥ {shift_margin:.1}px (10% of width {pw}), got Δ={:.1}px. Coinciding \
             centroids witness that `Text::paint` renders Center identically to Start: the \
             align field is dropped (`let _ = self.align;` at text.rs:547) and the cached \
             paragraph is drawn at `bounds.origin` with no alignment offset.",
            center_cx - start_cx,
        );
    });
}
