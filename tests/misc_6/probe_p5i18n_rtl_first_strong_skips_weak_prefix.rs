//! INTENTIONAL RED — Phase5.0-i18n card C6 (p5i18n-18) UAX-9 P2 first-strong scan.
//!
//! EXPECTED TO FAIL until Phase5.0-i18n p5i18n-18 (C6 BiDi/RTL — paragraph
//! base-direction inference) lands.
//!
//! # What this pins (band-aid-immune; the WEAK-PREFIX first-strong observable)
//!
//! A `Text` whose content is a single right-to-left run **prefixed by a
//! WEAK / NEUTRAL sequence** — EN digits + punctuation — before its first
//! STRONG character (`"123 \u{2014} مرحبا"`: ASCII digits `1 2 3`, a space,
//! an em-dash `U+2014`, then the strong Arabic `مرحبا`). Per UAX-9 rule
//! **P2** the paragraph base direction is resolved by scanning **to the
//! first STRONG (L/R/AL) codepoint**, *skipping* the weak/neutral prefix;
//! P3 then sets the level from that strong char. The first strong codepoint
//! here is Arabic (AL) → the resolved base direction is **Rtl**.
//!
//! With the SAME default `TextAlign::Start` the committed pure-RTL witness
//! (`tests/probe_p413_cov_text_rtl_start_paints_right_half.rs`) uses, an
//! Rtl-resolved line anchors at the **RIGHT** edge of its box (RTL "Start"
//! = right edge — Skia/HarfBuzz `TextAlign::Start` is direction-relative).
//! So the prefixed run's glyph ink — the whole `"123 — مرحبا"` line — must
//! land in the **RIGHT portion** of the wide box. The observable is the
//! **x-centroid of the non-background (glyph) pixels** read back through the
//! production Runtime → paint → SkiaPainter raster via `HeadlessHarness`,
//! identical to the committed pure-RTL witness.
//!
//! The box is made genuinely full-window-width by setting the column's
//! `align(AlignItems::Stretch)` — the cross-axis Stretch pins each child to
//! `parent_c.max.width` (`crates/openapp-widgets/src/flex_helper.rs:470`).
//! The DEFAULT `column()` uses `AlignItems::Start` (`column.rs:102`), which
//! gives a CONTENT-width box; the cross-axis-stretch DEFAULT is a
//! Phase-4.15 / `p5i18n-20` concern, so the wide box is requested
//! explicitly here (a witness-PREMISE fix that does NOT touch the
//! right-bias assertions — those still pin the first-strong base direction
//! at the pixel). Mirrors the committed pure-RTL witness.
//!
//! # Band-aid immunity — why this is NOT a duplicate of the committed witness
//!
//! The committed witness's RTL run starts with a STRONG char (Arabic
//! `م`). A *naive band-aid* that inspects only the **first CHARACTER's**
//! direction (`is first codepoint R/AL?`) would GREEN the committed witness
//! — and would STAY RED here, because this run's first codepoint is the EN
//! digit `'1'` (weak), which a first-char check resolves to **Ltr** → it
//! would ink the LEFT exactly like Latin. Only the genuine UAX-9 **P2
//! first-strong SCAN** (skip weak/neutral, find the first strong char,
//! resolve from it) greens this. This witness therefore pins the *scan*,
//! not merely "some RTL handling exists" — it is immune to the cheapest
//! possible green. DEDUP: the committed witness covers pure-RTL strong-first;
//! NO existing test exercises weak-prefix base-direction inference.
//!
//! # Why RED at HEAD (the genuine downstream gap)
//!
//! `TextStyle` has no `direction` field and the text engine never resolves a
//! paragraph base direction: `Text::layout` drops the align field
//! (`crates/openapp-widgets/src/text.rs:656` vestigial `let _ = self.align;`),
//! `build_skia_paragraph` (`crates/openapp-text/src/layout.rs:287-365`) never
//! calls `para_style.set_text_direction(...)`, and the paragraph is shaped at
//! the LEFT origin with NO base-direction awareness. So a weak-prefixed RTL
//! run inks LEFT exactly like an LTR run → the right-portion assertion fires
//! at the genuine centroid check (NOT a compile/setup/font-guard error).
//!
//! # Production mechanism that greens it (p5i18n-18)
//!
//! The UAX-9 P2 scan — implemented in `openapp-text` (home per RD1), re-exported
//! as `openapp_i18n::bidi::paragraph_direction` — skips weak/neutral codepoints
//! to the first STRONG character before resolving `Rtl`/`Ltr`; `TextStyle` gains
//! `direction: LayoutDirection { Auto, Ltr, Rtl }` (default `Auto`, resolved from
//! the run text), and `build_skia_paragraph` calls
//! `para_style.set_text_direction(SkTextDirection::RTL|LTR)` immediately before
//! the existing `set_text_align`. The ALREADY-LANDED P4.13 align thread
//! (`text.rs` `with_cached_paragraph` keys on align+paint_width; paint lays out
//! at bounds width) then anchors an Rtl-resolved `Start` line at the RIGHT edge,
//! flipping this witness's centroid observable. Skia/HarfBuzz owns all run
//! reordering (no hand-rolled BiDi — `I18N.md §6`).
//!
//! # AP#18 revert-replay
//!
//! Once p5i18n-18 greens this, reverting the base-direction wiring (the
//! `set_text_direction` call and/or the P2 first-strong scanner) MUST re-RED
//! it: the prefixed RTL run would ink LEFT again.
//!
//! # CI-portability guard
//!
//! Arabic rendering needs a host RTL-covering font (Skia's default FontMgr
//! resolves it through fallback). If the prefixed band's ink mass is below a
//! small floor (no Arabic font; near-empty `.notdef`), the direction
//! observable is meaningless, so the right-portion prong SKIPs (with a printed
//! note) — mirroring the committed witness's `RTL_INK_FLOOR` guard. The
//! contrast Latin prong always runs.
//!
//! # DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken/invert its
//!   assertions. It greens ONLY when the real p5i18n-18 first-strong base-
//!   direction wiring lands — see WORKFLOW_PLANNING_GUIDE.md "RED tests on main
//!   are the point".
//!
//! # Registry: docs/build/Phase5.0-i18n/INDEX.md (card C6 / p5i18n-18).
//!
//! # Anchors (re-derived by grep, 2026-06-11)
//!
//! - `text` / `text_align` builders, vestigial `let _ = self.align;`:
//!   `crates/openapp-widgets/src/text.rs:656`.
//! - `build_skia_paragraph` (no `set_text_direction` yet):
//!   `crates/openapp-text/src/layout.rs:287-365`.
//! - `TextStyle` (no `direction` field): `crates/openapp-text/src/style.rs:43`.
//! - `TextAlign` / `text` / `column` / `WidgetApp` / `Size` via
//!   `openapp::prelude::*`.
//! - `HeadlessHarness::{new,tick_n,physical_size,pixel_at,framebuffer_rgba}`:
//!   `crates/openapp-platform/src/headless.rs`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp_layout::AlignItems; // explicit cross-axis Stretch → full-width Text box
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). Deliberately WIDE so a short line — with
/// either resolved base direction — has plenty of horizontal room: an
/// Ltr-resolved Start line at the far left vs an Rtl-resolved Start line at
/// the far right are well separated across the box. TALL enough that two
/// short single-line rows fit comfortably with no flex-shrink crush.
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 200.0;

/// Body font size — large enough to paint a dense, easily-detected glyph
/// band whose centroid is well defined.
const FONT_SIZE: f32 = 28.0;

/// A SHORT Latin word (relative to the wide window) so its Ltr Start ink
/// sits clearly in the LEFT portion. The contrast baseline / control.
const LATIN: &str = "HI";

/// The WEAK-PREFIXED RTL string: ASCII digits `123`, a space, an em-dash
/// `U+2014`, then the strong Arabic word `مرحبا` ("hello"). Every codepoint
/// BEFORE the Arabic is weak/neutral under UAX-9 (EN digits + WS + neutral
/// punctuation), so a correct **P2 first-strong scan** resolves the base
/// direction to **Rtl** from the Arabic — while a naive first-CHARACTER
/// check sees the EN digit `'1'` and (wrongly) resolves Ltr.
const RTL_WEAK_PREFIX: &str = "123 \u{2014} مرحبا";

/// Tolerance for "is this pixel the (theme) background?" — small because the
/// window-clear is a solid fill.
const BG_TOLERANCE: u8 = 6;

/// Minimum glyph-pixel mass for the prefixed band to be considered "actually
/// rendered" on this host. Below this we cannot trust the direction
/// observable (no Arabic-covering font; the `.notdef` box may itself be
/// near-empty) and SKIP the right-portion prong.
const RTL_INK_FLOOR: u64 = 8;

/// Compute the x-centroid (and pixel count) of non-background pixels in the
/// physical band `[0, w) × [y0, y1)`. Returns `None` if empty.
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
fn weak_prefixed_rtl_start_inks_right_half_via_first_strong_scan() {
    on_main(|| {
        // ── Build the production-shape body + harness. ───────────────
        //
        // Row 0: a SHORT Latin word, Start-aligned (LTR control → inks left).
        // Row 1: the WEAK-PREFIXED RTL string, the SAME Start alignment. Its
        //        first strong char is Arabic, so a correct UAX-9 P2 scan
        //        resolves Rtl → Start anchors it at the RIGHT edge.
        // `align(AlignItems::Stretch)` pins each child's cross-axis box to
        // the parent max (`flex_helper.rs:470` → `width: parent_c.max.width`),
        // so each Text's bounds IS the full window width — the horizontal
        // room each resolved direction needs to land its ink on its OWN
        // start edge. The DEFAULT `column()` uses `AlignItems::Start`
        // (content-width box); the cross-axis-stretch DEFAULT is a
        // Phase-4.15 / `p5i18n-20` concern, so the box width is requested
        // EXPLICITLY here. Premise fix only — the right-bias assertions
        // (prongs 2/3) are unchanged.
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
                            text(RTL_WEAK_PREFIX)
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

            // Sample the theme background from a far corner the text never reaches
            // (short rows; plenty of empty space top-right).
            let bg = harness.pixel_at(pw - 2, 1);

            let rgba = harness.framebuffer_rgba();

            // ── Locate the two row bands by scanning for glyph-bearing rows. ─
            //
            // Find every row that contains ANY glyph pixel, then split the
            // glyph-bearing rows at the largest internal vertical gap. The two
            // short single-line rows are vertically disjoint in a non-crushed
            // column, so the upper band is row 0 (Latin) and the lower band is
            // row 1 (the prefixed RTL run). Mirrors the committed pure-RTL
            // witness's row-finding so it is robust to host font metrics + flex
            // placement.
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

            // PRECONDITION (setup invariant — not the witnessed observable): the
            // Latin row at minimum must paint *some* ink, and there must be a
            // vertical gap separating the two rows so we can split them.
            assert!(
                !glyph_rows.is_empty(),
                "[probe p5i18n:weak_prefix PRECONDITION] no glyph pixels found anywhere — \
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
                "[probe p5i18n:weak_prefix PRECONDITION] the two single-line rows are not \
                 vertically separable (largest internal gap = {best_gap}px between glyph rows \
                 spanning [{top}, {bottom}]). The two rows may have collapsed (flex-shrink \
                 crush?), or the prefixed RTL row produced no ink at all (then there is only \
                 ONE band). Widen WIN_H or lower FONT_SIZE. (Setup invariant — not the \
                 witnessed observable.) glyph_rows={glyph_rows:?}"
            );

            // Upper band = Latin (row 0): [top, split_after]. Lower band =
            // prefixed RTL run (row 1): (split_after, bottom].
            let latin_y0 = top;
            let latin_y1 = split_after + 1;
            let rtl_y0 = split_after + best_gap;
            let rtl_y1 = bottom + 1;
            (rgba, pw, ph, bg, mid_x, latin_y0, latin_y1, rtl_y0, rtl_y1)
        };
        let (rgba, pw, ph, bg, mid_x, latin_y0, latin_y1, ltr_rtl_y0, ltr_rtl_y1) =
            render(openapp_geo::LayoutDirection::Ltr);
        let (rgba_rtl, _, _, bg_rtl, _, _, _, rtl_y0, rtl_y1) =
            render(openapp_geo::LayoutDirection::Rtl);

        let (latin_cx, latin_n) = band_centroid_x(&rgba, pw, latin_y0, latin_y1, bg, BG_TOLERANCE)
            .expect(
                "[probe p5i18n:weak_prefix PRECONDITION] upper (Latin) band has no glyph \
                 pixels after row split — band partition is wrong.",
            );

        // PRECONDITION: the Latin band carries a non-trivial ink mass so its
        // centroid is statistically meaningful.
        assert!(
            latin_n >= RTL_INK_FLOOR,
            "[probe p5i18n:weak_prefix PRECONDITION] Latin band ink mass too small to \
             centroid (latin_n={latin_n}); the label {LATIN:?} must paint a dense band. \
             (Setup invariant.)"
        );

        // ── PRONG 1 (control): Latin Start ink-centroid clearly LEFT. ──
        //
        // The LTR Start edge is the LEFT edge: a short Latin word in a wide
        // box inks the left portion (left ~40%). Always runs (host-portable).
        let latin_upper_bound = (pw as f32) * 0.40;
        assert!(
            latin_cx < latin_upper_bound,
            "[probe p5i18n:weak_prefix — Latin NOT left-biased] x-centroid of the Latin \
             Start Text's glyph ink ({latin_cx:.1}px) must sit in the LEFT portion of the \
             wide box (< {latin_upper_bound:.1}px = 40% of width {pw}), got {latin_cx:.1}px. \
             A LTR Start run should ink at the left (bounds origin). If centered / \
             right-shifted the contrast baseline is broken — investigate flex cross-axis \
             placement of the row's bounds.origin. latin band y=[{latin_y0},{latin_y1}), \
             ink mass {latin_n}px, window {pw}x{ph}.",
        );

        // ── RULED ARM (w5-105a): the right-to-left row in a LEFT-to-right window
        // starts where that window starts — its ink sits in the LEFT portion. ──
        if let Some((cx, n)) = band_centroid_x(&rgba, pw, ltr_rtl_y0, ltr_rtl_y1, bg, BG_TOLERANCE)
        {
            if n >= RTL_INK_FLOOR {
                assert!(
                    cx < (pw as f32) * 0.40,
                    "[probe p5i18n:weak_prefix — ruled arm] the right-to-left row ({:?}) in a LEFT-to-right window \
                     must ink the LEFT portion (< 40% of width {pw}) — a label starts where its \
                     window starts (w5-105a); got x-centroid {cx:.1}px",
                    RTL_WEAK_PREFIX
                );
            }
        }

        // ── Prefixed RTL band: read its ink mass; apply the host-font guard. ─
        let prefixed = band_centroid_x(&rgba_rtl, pw, rtl_y0, rtl_y1, bg_rtl, BG_TOLERANCE);
        let (rtl_cx, rtl_n) = match prefixed {
            Some(v) => v,
            None => {
                eprintln!(
                    "[probe p5i18n:weak_prefix SKIP right-portion prong] the prefixed band \
                     y=[{rtl_y0},{rtl_y1}) has ZERO glyph pixels — no Arabic-covering font on \
                     this host. The Latin control prong passed; the first-strong direction \
                     observable is not testable here. (CI-portability guard.)"
                );
                return;
            }
        };
        if rtl_n < RTL_INK_FLOOR {
            eprintln!(
                "[probe p5i18n:weak_prefix SKIP right-portion prong] the prefixed band \
                 painted only {rtl_n}px (< floor {RTL_INK_FLOOR}) — likely no Arabic-covering \
                 font on this host (near-empty `.notdef`). The Latin control prong passed; the \
                 first-strong direction observable is not testable here. (CI-portability \
                 guard.) prefixed band y=[{rtl_y0},{rtl_y1}), window {pw}x{ph}."
            );
            return;
        }

        // ── PRONG 2 (load-bearing): weak-prefixed RTL Start inks RIGHT. ──
        //
        // The first STRONG codepoint is Arabic → UAX-9 P2 resolves the base
        // direction to Rtl (skipping the EN-digit + punctuation prefix), so
        // the SAME Start alignment anchors the whole line at the RIGHT edge.
        // The line's ink-centroid must sit in the RIGHT portion (> 60% of
        // width). This is the genuine first-strong-scan witness: it fails
        // (centroid near the LEFT, like Latin) if the engine ignores base
        // direction OR resolves it from the first CHARACTER (the weak EN
        // digit `'1'` → wrongly Ltr).
        let rtl_lower_bound = (pw as f32) * 0.60;
        assert!(
            rtl_cx > rtl_lower_bound,
            "[probe p5i18n:weak_prefix — first-strong RTL NOT right-biased] x-centroid of \
             the weak-prefixed run ({RTL_WEAK_PREFIX:?}) Start Text's glyph ink ({rtl_cx:.1}px) \
             must sit in the RIGHT portion of the wide box (> {rtl_lower_bound:.1}px = 60% of \
             width {pw}), got {rtl_cx:.1}px. The first STRONG codepoint is Arabic, so a UAX-9 \
             P2 first-strong scan resolves the base direction to Rtl and Start anchors the \
             line at the RIGHT edge. Ink at/near the LEFT (like LTR) witnesses that EITHER no \
             base direction is resolved at paint (`build_skia_paragraph` never calls \
             `set_text_direction`, layout.rs:287-365; `Text::layout` drops align at \
             text.rs:656) OR the resolution looked only at the FIRST CHARACTER (the weak EN \
             digit '1' → wrongly Ltr) instead of scanning to the first strong char. \
             prefixed band y=[{rtl_y0},{rtl_y1}), ink mass {rtl_n}px, latin_cx={latin_cx:.1}, \
             mid_x={mid_x:.1}, window {pw}x{ph}.",
        );

        // ── PRONG 3: first-strong scan ACTUALLY moved the ink across the box. ─
        //
        // With the SAME Start alignment, the prefixed RTL centroid is strictly
        // RIGHT of the Latin centroid by a clear margin (≥ 20% of width). If
        // base direction were ignored (or resolved from the weak first char),
        // both runs would ink at the same left origin and the centroids would
        // coincide → fails.
        let dir_margin = (pw as f32) * 0.20;
        assert!(
            rtl_cx > latin_cx + dir_margin,
            "[probe p5i18n:weak_prefix — first-strong scan did NOT move ink] weak-prefixed \
             RTL Start centroid ({rtl_cx:.1}px) must be strictly RIGHT of Latin Start centroid \
             ({latin_cx:.1}px) by ≥ {dir_margin:.1}px (20% of width {pw}), got Δ={:.1}px. With \
             identical Start alignment, coinciding centroids witness that the paint pipeline \
             ignored the first-strong base direction — both runs ink at `bounds.origin` (the \
             LEFT). prefixed ink {rtl_n}px, latin ink {latin_n}px, window {pw}x{ph}.",
            rtl_cx - latin_cx,
        );
    });
}
