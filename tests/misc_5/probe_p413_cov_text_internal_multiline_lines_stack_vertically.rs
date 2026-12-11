//! **P4.13 COVERAGE probe [text/pixel] — ONE `Text` widget's INTERNAL
//! multi-line content (embedded `\n`) stacks line 2 in a strictly LOWER
//! pixel row-band than line 1, with a CLEAR background separator between
//! them, through the production `Runtime`.**
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. POSITIVE-PATH CORRECTNESS. A SINGLE `text("Line one\n
//! Line two")` leaf — one widget, no Column, no siblings, no inter-row
//! `gap` — is driven through the *production* `HeadlessHarness` runtime
//! and must paint TWO vertically-separated glyph bands WITHIN that one
//! widget's bounds: line 1's ink in an upper row-band, line 2's ink in a
//! strictly LOWER row-band, with a pure-background separator row between.
//!
//! This is exactly the seam where the "single-line @ `f32::INFINITY`
//! shaping + origin-only blit" path (DEFECT A's amplifier in
//! `crates/openapp-widgets/src/text.rs`) would COLLAPSE the widget's
//! internal line stacking: if `Text::paint` shapes the content as a
//! single logical line (ignoring the `\n`, or laying the second line out
//! at the same y as the first), both "lines" land in ONE row-band and
//! the lower-band / separator assertions trip.
//!
//! # Why GREEN is genuinely achievable (NOT a forced-fail)
//!
//! The window is TALL and the single leaf's two-line intrinsic height
//! (≈ `2*line_h`, derived from the shaping oracle) is ≪ the viewport
//! height — so there is NO over-tall Column, NO flex-shrink crush
//! (DEFECT A's *layout* trigger is absent: a single leaf that fits has
//! `flex_shrink` slack to spare). A correct pipeline that preserves the
//! shaping oracle's per-line stacking through `Text::paint` paints two
//! separated bands → GREEN. The probe therefore isolates the *paint*-side
//! collapse (the amplifier), not the layout-side crush.
//!
//! # Seam (re-derived by grep on this worktree — phase4.13-tests)
//!
//!   `WidgetApp::new_once(Box::new(text("Line one\nLine two").font_size(F)))`
//!     → `Text` builder: `text()`        (crates/openapp-widgets/src/text.rs:520)
//!                       `font_size()`    (crates/openapp-widgets/src/text.rs:242)
//!     → `HeadlessHarness::new(app, size)` (crates/openapp-platform/src/headless.rs:259)
//!       → `HeadlessHarness::tick()`       (headless.rs:486)
//!         → `App::draw(MAIN, &mut SkiaPainter, size)`
//!           → `Runtime::layout` (tight root viewport; single leaf FITS,
//!              no flex-shrink crush) → leaf placed at the origin
//!           → `Runtime::paint` → `paint_subtree`
//!             → `Text::paint`             (crates/openapp-widgets/src/text.rs:558-570)
//!               → `with_cached_paragraph(content, theme)` (text.rs:432)
//!                 → `build_paragraph` (text.rs:400; single-line @ INFINITY)
//!               → `draw_paragraph_cached(arc, bounds.origin)`
//!                 (crates/openapp-paint/src/painter.rs:165)
//!             → glyph pixels on the harness's owned `skia_safe::Surface`.
//!
//! The pixel observable is read back via `framebuffer_rgba`
//! (headless.rs:618) / `region_has_non_background_pixel` (:676) against
//! the App-supplied window-clear (theme background) the harness pre-clears
//! each tick (:486-496). The shaping oracle is
//! `openapp_text::TextLayoutEngine::layout(..)` (layout.rs:127), queried
//! for `line_count()` (paragraph.rs:521) + `intrinsic_size().height`
//! (paragraph.rs:635) — the *truth* the pipeline must preserve.
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! After discovering the contiguous ink row-bands from the framebuffer:
//!   1. **TWO distinct bands.** At least two separate horizontal ink
//!      bands exist (separated by ≥1 pure-background row). A single-line
//!      collapse produces ONE band → fails.
//!   2. **Strict vertical ordering.** `min_inked_y(lower band) >
//!      max_inked_y(upper band)` — the lower line's ink is strictly below
//!      the upper line's ink, with a clear gap (`min_lower > max_upper`).
//!   3. **A pure-background SEPARATOR row** exists between the two bands
//!      (the band-discovery guarantees ≥1 zero-ink row between them).
//!   4. **Both bands carry real ink** (each above a per-band floor — not
//!      a stray-pixel artifact), and the two-band span fits within the
//!      oracle's two-line intrinsic height region near the origin (so we
//!      are reading ONE widget's internal lines, not unrelated ink).
//!
//! None is trivially true: a single-line collapse (both lines on one
//! row-band) fails #1/#2/#3; an empty render fails #4; a vertical smear
//! that fills every row (no separator) fails #1/#3.
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. GREEN if internal multi-line shaping reaches
//! paint and stacks lines vertically. If it FAILS it has surfaced the
//! paint-side internal-line-stacking collapse (DEFECT A's amplifier at
//! the pixel level) — a VALID, HONEST RED witness. The probe does NOT
//! weaken assertions, `#[ignore]`, or band-aid to force a status.
//!
//! # CI-font caveat (PIXEL-CAUTION compliant)
//!
//! Font rasterization is host-dependent. We assert STRUCTURE (two bands,
//! their vertical ORDER, a clear separator) and per-band ink FLOORS —
//! never exact glyph bytes. A host with NO usable font shapes empty
//! glyphs: the oracle's `intrinsic_size().height` / `line_count()`
//! precondition (≈ two lines, count == 2) then makes this an honest
//! "shaping produced no multi-line geometry on this host" INCONCLUSIVE
//! skip rather than a false RED.
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! - T7 (`probe_p413_text_pixel_rows`) stacks `N` SEPARATE single-line
//!   `Text` widgets in a `Column` with a real inter-row `gap` (over-tall,
//!   intended RED for the *layout* crush). This probe drives ONE Text
//!   widget's INTERNAL `\n`-separated lines — no Column, no gap, no
//!   over-tall trigger — isolating the *paint*-side stacking.
//! - `probe_p413_cov_text_single_leaf_localized_glyph_mass` asserts ONE
//!   SINGLE-LINE leaf paints a localized SHORT band (caps band height at
//!   one line). This probe asserts the OPPOSITE structure for a TWO-line
//!   leaf: two SEPARATED bands.
//! - the openapp-text shaping probes assert `line_count` / `height` /
//!   caret-y-step at the UNIT level (no framebuffer). NO probe drives ONE
//!   Text widget's internal multi-line lines to the framebuffer and
//!   asserts vertical line separation. This probe fills that exact gap.
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=one-text-widget-internal-multiline-lines-stack-vertically-at-pixels

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::paint::Paragraph; // `intrinsic_size()` is a trait method on LaidOutParagraph
use openapp::prelude::*;
use openapp_text::{TextLayoutEngine, TextStyle};
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). WIDE so each line fits comfortably on
/// its own logical line (no accidental wrap of either label), and TALL so
/// the single leaf's two-line intrinsic height (≈ 2 lines) is ≪ the
/// viewport height — NO over-tall Column, NO flex-shrink crush. This is
/// what makes GREEN genuinely achievable (the probe isolates the paint
/// collapse, not the layout crush).
const WIN_W: f32 = 640.0;
const WIN_H: f32 = 400.0;

/// Body font size — large enough that each line paints a dense,
/// easily-detected glyph band and the inter-line leading is a clear,
/// resolvable background gap at scale_factor 1.0.
const FONT_SIZE: f32 = 32.0;

/// The two-line content: ONE Text widget, two lines separated by an
/// embedded newline. Distinct, multi-character, all-caps-heavy strings so
/// EACH line independently paints a dense, detectable glyph band.
const LINE1: &str = "AAAAAAA UPPER LINE";
const LINE2: &str = "BBBBBBB LOWER LINE";
fn two_line_content() -> String {
    format!("{LINE1}\n{LINE2}")
}

/// "Is this pixel the (theme) background?" tolerance — small because the
/// window-clear is a solid theme fill.
const BG_TOLERANCE: u8 = 6;

/// Per-row threshold: a physical row counts as an "ink row" if it carries
/// more than this many non-background pixels. A few stray AA pixels do not
/// make a row an ink row; a glyph band lights up dozens+.
const ROW_INK_THRESHOLD: u32 = 4;

/// A contiguous run of ink rows (a glyph band): inclusive `[y0, y1]` plus
/// its total ink.
#[derive(Debug, Clone, Copy)]
struct Band {
    y0: u32,
    y1: u32,
    ink: u64,
}

/// Count non-background pixels in physical row `y` across `[0, w)`.
fn row_ink(rgba: &[u8], w: u32, y: u32, bg: [u8; 4], tol: u8) -> u32 {
    let row_bytes = (w as usize) * 4;
    let base = (y as usize) * row_bytes;
    let mut n = 0u32;
    for x in 0..w as usize {
        let off = base + x * 4;
        let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
        let distinct = px
            .iter()
            .zip(bg.iter())
            .any(|(a, b)| (*a as i16 - *b as i16).unsigned_abs() > tol as u16);
        if distinct {
            n += 1;
        }
    }
    n
}

/// Discover the contiguous ink bands in physical rows `[y_lo, y_hi)`. A
/// band is a maximal run of consecutive rows each carrying `>
/// ROW_INK_THRESHOLD` ink. Bands are separated by ≥1 pure-background
/// (≤ threshold) row, so consecutive returned bands GUARANTEE a clear
/// separator row between them.
fn discover_bands(rgba: &[u8], w: u32, y_lo: u32, y_hi: u32, bg: [u8; 4], tol: u8) -> Vec<Band> {
    let mut bands = Vec::new();
    let mut cur: Option<Band> = None;
    for y in y_lo..y_hi {
        let ink = row_ink(rgba, w, y, bg, tol);
        if ink > ROW_INK_THRESHOLD {
            match cur.as_mut() {
                Some(b) => {
                    b.y1 = y;
                    b.ink += ink as u64;
                }
                None => {
                    cur = Some(Band {
                        y0: y,
                        y1: y,
                        ink: ink as u64,
                    })
                }
            }
        } else if let Some(b) = cur.take() {
            bands.push(b);
        }
    }
    if let Some(b) = cur.take() {
        bands.push(b);
    }
    bands
}

#[test]
fn one_text_widget_internal_multiline_lines_stack_vertically() {
    on_main(|| {
        // ── Shaping oracle: the TRUE two-line geometry (the reference
        //    truth the pipeline must preserve). A correct multi-line shape
        //    of the `\n`-joined content yields line_count == 2 and a
        //    two-line height. This is also the CI-font guard: a host with
        //    no usable font produces a degenerate (zero/one-line) oracle,
        //    in which case the multi-line observable cannot exist and we
        //    INCONCLUSIVE-skip rather than RED.
        let style = TextStyle::plain(FONT_SIZE, Color::rgba(0, 0, 0, 0xFF));
        let content = two_line_content();
        let (oracle_lines, oracle_h, line1_h) = {
            let engine = TextLayoutEngine::new();
            // Shape at the full window width: each label fits on one line,
            // so the only line breaks are the explicit `\n` → exactly two
            // lines.
            let p = engine.layout(&content, &style, WIN_W, openapp_geo::LayoutDirection::Ltr);
            let lines = p.line_count();
            let h = p.intrinsic_size().height;
            // One-line height for band-span sanity (a single label alone).
            let one = engine
                .layout(LINE1, &style, WIN_W, openapp_geo::LayoutDirection::Ltr)
                .intrinsic_size()
                .height;
            (lines, h, one)
        };

        // CI-font INCONCLUSIVE guard (NOT a defect): if the oracle does
        // not produce a genuine two-line geometry on this host, the
        // multi-line pixel observable cannot exist — skip honestly.
        if oracle_lines < 2 || oracle_h < line1_h * 1.5 || line1_h <= 0.0 {
            eprintln!(
                "[cov:internal-multiline — INCONCLUSIVE] shaping oracle did not produce a \
                 two-line geometry on this host (line_count={oracle_lines}, \
                 two_line_height={oracle_h}, one_line_height={line1_h}). The host likely has \
                 no usable font (empty glyph shaping), so the internal-multiline pixel \
                 observable cannot be witnessed. Skipping (NOT a defect) per PIXEL-CAUTION."
            );
            return;
        }
        assert_eq!(
            oracle_lines, 2,
            "[cov:internal-multiline PRECONDITION] the `\\n`-joined content must shape to \
             EXACTLY two lines at width {WIN_W} (the explicit newline is the only break); \
             got {oracle_lines}. (Setup invariant — the oracle is the reference truth.)"
        );

        // ── Production-shape body: a SINGLE Text leaf carrying the
        //    two-line content. No Column, no siblings, no inter-row gap.
        //    The root tight viewport places this one leaf at the top-left
        //    origin; its two-line intrinsic height (≈ oracle_h) ≪ WIN_H, so
        //    there is NO flex-shrink crush.
        let app =
            WidgetApp::new_once(|| WidgetApp::root(text(content.clone()).font_size(FONT_SIZE)));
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
        // farthest point from a top-left-anchored two-line leaf.
        let bg = harness.pixel_at(pw - 2, ph - 2);
        let rgba = harness.framebuffer_rgba();

        // ── Scan window: the upper region where a top-anchored two-line
        //    leaf renders. The two-line span sits near the origin; scan a
        //    generous window of 3× the oracle two-line height (capped at
        //    the surface) so we capture both bands plus inter-line leading
        //    but exclude unrelated lower-surface noise.
        let scan_h = ((oracle_h * 3.0) as u32).clamp(1, ph);
        let y_hi = scan_h.min(ph);

        // ── Discover the contiguous ink bands in the scan window. ────────
        let bands = discover_bands(&rgba, pw, 0, y_hi, bg, BG_TOLERANCE);

        // ── ASSERT 1: at least TWO distinct ink bands. ───────────────────
        //
        // `discover_bands` only starts a new band after a pure-background
        // (≤ ROW_INK_THRESHOLD) row, so two returned bands GUARANTEE a
        // clear separator row between them. A single-line collapse (both
        // lines on one row-band) yields ONE band → fails here.
        assert!(
            bands.len() >= 2,
            "[cov:internal-multiline — line stacking COLLAPSED] expected ≥2 separated ink \
             bands (one per line of the `\\n`-joined content) within the top {y_hi}px of the \
             {pw}x{ph} surface, found {} band(s): {bands:?}. A single band means the TWO \
             internal lines collapsed onto ONE pixel row-band — the paint-side \
             single-line@INFINITY + origin-only blit (DEFECT A amplifier, text.rs) did NOT \
             stack the second line below the first. Oracle: line_count={oracle_lines}, \
             two_line_height={oracle_h}px, one_line_height={line1_h}px. bg={bg:?}.",
            bands.len(),
        );

        // The first two bands are line 1 (upper) and line 2 (lower).
        let upper = bands[0];
        let lower = bands[1];

        // ── ASSERT 2: each band carries REAL ink (not a stray artifact). ─
        //
        // A per-band floor: a legible line of all-caps text at 32px paints
        // well over this. This rules out a noise band masquerading as a
        // line (which would make a 1-line collapse look like 2 bands).
        const BAND_INK_FLOOR: u64 = 80;
        assert!(
            upper.ink >= BAND_INK_FLOOR && lower.ink >= BAND_INK_FLOOR,
            "[cov:internal-multiline — a band is not a real line] both ink bands must carry a \
             legible glyph mass (≥ {BAND_INK_FLOOR}px each); got upper.ink={} \
             lower.ink={}. A below-floor band is a stray-pixel artifact, not a rendered \
             line. upper={upper:?} lower={lower:?}.",
            upper.ink,
            lower.ink,
        );

        // ── ASSERT 3: STRICT vertical ordering with a clear gap. ─────────
        //
        // The lower line's ink must start strictly BELOW where the upper
        // line's ink ends. `discover_bands` already guarantees ≥1 clear
        // row between them; assert the strict inequality explicitly as the
        // load-bearing correctness observable.
        assert!(
            lower.y0 > upper.y1,
            "[cov:internal-multiline — lower line not below upper] line 2's ink band must \
             start (min_inked_y={}) strictly BELOW line 1's ink band end \
             (max_inked_y={}). If they overlap or invert, the second internal line did NOT \
             stack vertically below the first. upper={upper:?} lower={lower:?}.",
            lower.y0,
            upper.y1,
        );

        // ── ASSERT 4: a pure-BACKGROUND separator row exists between. ────
        //
        // Re-confirm independently of band discovery: the central row of
        // the inter-band gap must be ≤ ROW_INK_THRESHOLD (a clear line). A
        // smear that fills every row (no separator) fails here.
        let sep_y = (upper.y1 + lower.y0) / 2;
        let sep_ink = row_ink(&rgba, pw, sep_y, bg, BG_TOLERANCE);
        assert!(
            sep_ink <= ROW_INK_THRESHOLD,
            "[cov:internal-multiline — no clear separator] the inter-line separator row \
             y={sep_y} (midpoint between upper band end {} and lower band start {}) must be \
             pure background (≤ {ROW_INK_THRESHOLD} ink px), but carries {sep_ink} ink px — \
             the two lines are not separated by clear leading (vertical smear / overlap). \
             upper={upper:?} lower={lower:?}.",
            upper.y1,
            lower.y0,
        );

        // ── ASSERT 5: the two-band span is consistent with the oracle's
        //    two-line geometry near the origin (we are reading ONE widget's
        //    internal lines, not unrelated ink). The combined band span
        //    (upper.y0 .. lower.y1) must fit within the oracle two-line
        //    height plus a generous slack, anchored near the top.
        let combined_span = lower.y1.saturating_sub(upper.y0) + 1;
        let span_cap = (oracle_h * 2.2) as u32; // generous: leading + AA halo
        assert!(
            upper.y0 < (oracle_h as u32).max(1) && combined_span <= span_cap.max(1),
            "[cov:internal-multiline — bands not the leaf's two lines] the two glyph bands \
             must be the single leaf's two internal lines near the origin: upper band start \
             y={} should be in the first line's region (< oracle one-frame top ~{}px) and \
             the combined span {combined_span}px should be ≤ {span_cap}px (≈ oracle two-line \
             height {oracle_h}px + leading slack). A span far larger witnesses an over-tall \
             reflow stamping unrelated ink. upper={upper:?} lower={lower:?}.",
            upper.y0,
            oracle_h as u32,
        );

        eprintln!(
            "[cov:internal-multiline — GREEN] one Text widget's two internal lines stacked \
             vertically: upper band y[{},{}] ink={}, separator row y={} ink={}, lower band \
             y[{},{}] ink={} (strictly below); oracle line_count={oracle_lines}, \
             two_line_height={oracle_h}px; surface {pw}x{ph}, bg={bg:?}.",
            upper.y0, upper.y1, upper.ink, sep_y, sep_ink, lower.y0, lower.y1, lower.ink,
        );
    });
}
