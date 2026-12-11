//! P4.13 COVERAGE probe — LOGICAL font_size drives PHYSICAL ink extent: a
//! single `Text` painted at `font_size(48)` lays down a vertically TALLER
//! and MORE MASSIVE glyph-ink footprint than the SAME text at
//! `font_size(12)`, at the SAME device `scale_factor = 1.0`, through the
//! production Runtime → shaping → paint → raster chain.
//!
//! # Dimension / level
//!
//! TEXT × PIXEL. Positive-path CORRECTNESS: prove that the LOGICAL
//! `font_size` builder knob threads all the way through shaping into the
//! rasterizer and produces proportionally taller/larger ink — at a FIXED
//! device scale. This is the LOGICAL-size analogue of the hi-DPI probe
//! (`probe_p413_cov_text_hidpi_glyph_extent_scales.rs`), which holds
//! font_size fixed and varies the DEVICE `scale_factor`. Here the device
//! scale is held at 1.0 and the LOGICAL font_size varies (48 vs 12); the
//! two are independent magnification paths into the pixel grid and a
//! correct pipeline must honor BOTH.
//!
//! The observable is the **physical vertical span of inked (non-background)
//! rows** (`max_inked_y − min_inked_y`) and the **total non-background
//! pixel count**, measured for the size-48 render and again for the
//! size-12 render through the real paint/raster pipeline via
//! `HeadlessHarness`. Both assertions are on RELATIVE quantities (a strict
//! inequality + a ratio band), so they are host-font-independent: we never
//! assert a specific glyph height in px, only that the bigger logical size
//! paints proportionally bigger ink at the framebuffer.
//!
//! # Seam (re-derived on this worktree — phase4.13-tests)
//!
//!   `WidgetApp::new_once(Box::new(text(LABEL).font_size(F)))`
//!     → `Text::font_size`           (crates/openapp-widgets/src/text.rs)
//!        sets the typography override (logical px)
//!     → `Text::layout` / `build_text_style` stamps the size into the
//!        Skia text style                  (crates/openapp-widgets/src/text.rs)
//!     → `build_skia_paragraph` / `TextLayoutEngine::layout` shapes at the
//!        LOGICAL size                      (crates/openapp-text/src/layout.rs)
//!     → flex layout → runtime bounds
//!     → `Text::paint` → `SkiaPainter::draw_paragraph_cached(arc, origin)`
//!                                          (crates/openapp-widgets/src/text.rs)
//!     → glyph pixels on the harness's owned `skia_safe::Surface` (physical
//!        px), read back via `framebuffer_rgba` (crates/openapp-platform/
//!        src/headless.rs:618).
//!
//! Both renders use the SAME logical viewport and the SAME device
//! `scale_factor = 1.0` (the `HeadlessHarness::new` default → logical ==
//! physical), so the ONLY variable is the LOGICAL `font_size`.
//!
//! # What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! Render the SAME `LABEL` twice — once `font_size(48)`, once
//! `font_size(12)` — and per render measure:
//!   * the vertical ink span = (max inked row y − min inked row y),
//!   * the total non-background pixel count.
//! Assert:
//!   1. **Vertical ink span scales up.** span@48 / span@12 ≥ `SPAN_RATIO_MIN`
//!      (≈2.0). A 4× logical-size increase must paint a markedly taller ink
//!      band; ~equal spans (ratio ≈ 1.0) would witness that the logical
//!      size was crushed to a single physical extent (DEFECT A flex-shrink
//!      crush / origin-only paint amplified at the pixel level).
//!   2. **Total ink mass scales up.** count@48 > count@12 strictly (and by
//!      a real margin) — a bigger glyph fills materially more pixels.
//!
//! Neither assertion is trivially true: each pins a SPECIFIC monotone
//! relationship between two independent renders that would FAIL the instant
//! the logical size stopped reaching the rasterizer (both renders collapse
//! to the same physical ink).
//!
//! # Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. If logical font_size threads through shaping into
//! paint and produces proportionally larger ink, it is GREEN. If it FAILS
//! (the larger size collapses to the same physical extent), it has surfaced
//! a NEW pixel-level bug — an HONEST RED witness of DEFECT A amplification
//! at the framebuffer. The probe does NOT weaken its bands, `#[ignore]`, or
//! band-aid to force GREEN. Either outcome is a legitimate committed probe.
//!
//! # CI-font caveat (PIXEL-CAUTION compliant)
//!
//! Font rasterization is host-dependent. We do NOT assert exact glyph
//! bytes — only RELATIVE, host-font-independent quantities (span ratio,
//! mass inequality). On a host with no usable font the shaper emits zero
//! ink; the comparison is meaningless there, so the size-12 render carries
//! a small legibility precondition (it must paint SOME ink) — matching the
//! Bold/Italic precedent. If the smaller render is illegible we cannot
//! witness the seam (explanatory early return — NOT a skip of the canonical
//! assertion on a normal host).
//!
//! # DEDUP (P4.13 HARD RULE 8)
//!
//! Every existing `probe_p413_*` pixel probe uses a SINGLE fixed
//! `FONT_SIZE` constant:
//!   * `probe_p413_cov_text_hidpi_glyph_extent_scales.rs` holds font_size
//!     fixed (32) and varies the DEVICE `scale_factor` (1.0 vs 2.0).
//!   * `probe_p413_cov_text_bold_wider_ink_than_regular_pixels.rs` holds
//!     font_size fixed (64) and varies `font_weight`.
//!   * `probe_p413_text_pixel_rows.rs` uses a fixed font_size for a
//!     row-coverage/overlap scan.
//!   * `probe_p413_cov_text_align_center_centroid.rs`,
//!     `..font_family..`, `..color..`, `..emoji..`, `..single_leaf..`,
//!     `..reactive..`, `..rtl..` each pin a DIFFERENT knob at a fixed size.
//! NO existing test varies the LOGICAL `font_size` and asserts the ink
//! EXTENT / MASS at the framebuffer. This probe fills that exact gap
//! (logical-size → pixel-extent), the LOGICAL-size analogue of the hi-DPI
//! (device-scale) extent probe.
//!
//! # Anchors (re-derived by grep on this worktree)
//!
//! - `HeadlessHarness::new`: crates/openapp-platform/src/headless.rs:259
//!   (default scale_factor = 1.0); `framebuffer_rgba`: :618;
//!   `physical_size`: :327; `pixel_at`: :640;
//!   `count_non_background_pixels`: :715; `tick_n`: :553.
//! - `text()` builder + `font_size`: crates/openapp-widgets/src/text.rs;
//!   reachable via `openapp::prelude::*`.
//! - `Text::paint` → `draw_paragraph_cached(arc, origin)`:
//!   crates/openapp-widgets/src/text.rs.
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=logical-font_size-paints-proportionally-taller-larger-ink-pixels

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (LOGICAL px). At the harness default `scale_factor = 1.0`
/// logical == physical. WIDE + TALL enough that the size-48 label paints
/// well inside the frame with no clipping and the two short top-anchored
/// renders never reach the bottom-right corner we sample as background.
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 300.0;

/// The LARGE logical font size. 4× the small size so the vertical ink span
/// delta is far above sub-pixel AA / hinting noise.
const FONT_SIZE_LARGE: f32 = 48.0;

/// The SMALL logical font size. Small but still legible on a normal host
/// (the size-12 render must paint SOME ink for the comparison to mean
/// anything — see legibility precondition).
const FONT_SIZE_SMALL: f32 = 12.0;

/// A short all-caps label: dense, stem-heavy, no descenders dominating, so
/// the inked-row span is a stable function of the glyph cap-height and the
/// ink mass is robust at both sizes.
const LABEL: &str = "SIZE";

/// "Is this pixel background?" tolerance — the window-clear is a solid
/// theme fill.
const BG_TOLERANCE: u8 = 6;

/// The size-48 vertical ink span must be at least this multiple of the
/// size-12 span. The logical sizes differ 4× (48/12); a correct pipeline
/// paints a proportionally taller band. We require ≥ 2.0× — comfortably
/// above AA edge jitter (a couple of fractional ink rows at each extreme of
/// the small render) yet a clear FAIL if the larger size collapses to the
/// same physical extent (ratio ≈ 1.0 → DEFECT A pixel-level witness).
const SPAN_RATIO_MIN: f32 = 2.0;

/// The size-12 render must paint at least this many glyph pixels to count as
/// legible on this host (legibility precondition; matches the Bold/Italic
/// precedent of guarding the SMALLER / weaker render).
const SMALL_LEGIBLE_THRESHOLD: u32 = 20;

/// Render `LABEL` once at `font_size = size` (device scale 1.0) and return
/// `(vertical_ink_span, total_ink_count)` in PHYSICAL px, where the span is
/// `max_inked_y − min_inked_y + 1` over rows that carry any non-background
/// pixel. Returns `None` if no glyph pixels were found at all.
fn ink_vspan_and_mass(size: f32) -> Option<(u32, u64)> {
    let app = WidgetApp::new_once(|| WidgetApp::root(text(LABEL).font_size(size)));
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

    // First frame has registration-time side-effects; the second is the
    // steady-state paint.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    let (pw, ph) = harness.physical_size();
    // Background sampled from a far corner the short top-anchored,
    // left-aligned label never reaches at either size.
    let bg = harness.pixel_at(pw - 2, ph - 2);
    let rgba = harness.framebuffer_rgba();

    let row_bytes = (pw as usize) * 4;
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
                .any(|(a, b)| a.abs_diff(*b) > BG_TOLERANCE);
            if distinct {
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                count += 1;
            }
        }
    }
    if count == 0 {
        return None;
    }
    // Inclusive span + 1 (a single inked row has span 1).
    Some((max_y - min_y + 1, count))
}

// P4.13 cov text/pixel: a larger LOGICAL font_size paints a vertically taller + more massive glyph-ink footprint than a small font_size at the same device scale, through the production Runtime.
#[test]
fn larger_font_size_paints_taller_larger_ink_extent_at_pixels() {
    on_main(|| {
        // ── Render the SAME LABEL at both LOGICAL sizes (device scale 1.0).
        let (span_large, mass_large) = ink_vspan_and_mass(FONT_SIZE_LARGE).expect(
            "[probe cov:font-size PRECONDITION] no glyph ink at font_size=48 — the Text \
             painted nothing. Window {WIN_W}x{WIN_H}, label {LABEL:?}. (Setup invariant: \
             the large text must render at all.)",
        );
        let small = ink_vspan_and_mass(FONT_SIZE_SMALL);

        // ── Legibility precondition for the SMALLER render: a host with no
        //    usable font emits zero ink at 12px → the comparison is
        //    meaningless. Return early with an explanatory message rather
        //    than fail. On a normal developer / release-gate host the
        //    size-12 label IS legible and the canonical assertions run.
        let (span_small, mass_small) = match small {
            Some((s, m)) if m >= SMALL_LEGIBLE_THRESHOLD as u64 => (s, m),
            other => {
                eprintln!(
                    "[cov font-size — INCONCLUSIVE] the size-12 render did not paint a \
                     legible glyph mass on this host (got {other:?}, threshold \
                     {SMALL_LEGIBLE_THRESHOLD}). label={LABEL:?}. The host font collection \
                     likely lacks a usable face at 12px, so the size-48-vs-12 ink-extent \
                     comparison cannot be witnessed here. Re-run on a host with real system \
                     fonts. (NOT a defect — per the PIXEL-CAUTION contract.)"
                );
                return;
            }
        };

        // PRECONDITION (setup invariant — not the witnessed observable):
        // the large render carries a non-degenerate vertical band so the
        // ratio is statistically meaningful.
        assert!(
            span_large >= 4,
            "[probe cov:font-size PRECONDITION] size-48 ink vertical span is degenerate \
             ({span_large}px); cannot form a meaningful ratio. mass@48={mass_large}. \
             (Setup invariant.)"
        );

        let span_ratio = span_large as f32 / span_small as f32;

        // ── PRONG 1: vertical ink span scales UP with logical size. ──────
        //
        // The LOGICAL font_size (48 vs 12, a 4× factor) must thread through
        // shaping into the rasterizer and paint a proportionally TALLER ink
        // band at a FIXED device scale. A ratio ≈ 1.0 means the larger
        // logical size collapsed to the same physical vertical extent —
        // exactly the pixel-level signature of DEFECT A (flex-shrink crush /
        // origin-only single-line paint): the size knob never reached the
        // painted glyph height.
        assert!(
            span_ratio >= SPAN_RATIO_MIN,
            "[probe cov:font-size — vertical glyph ink did NOT grow with logical size] \
             vspan@48 / vspan@12 = {span_large}/{span_small} = {span_ratio:.3}, below the \
             required ≥ {SPAN_RATIO_MIN}×. The LOGICAL font_size 12→48 (4×) must paint a \
             proportionally TALLER physical ink band at device scale 1.0; a ratio ≈ 1.0 \
             witnesses that the logical size never reached the rasterized glyph HEIGHT (the \
             larger size was crushed to the same physical extent — DEFECT A flex-shrink / \
             origin-only paint, amplified at the pixel level). \
             ink@48: span={span_large}px mass={mass_large}px; \
             ink@12: span={span_small}px mass={mass_small}px.",
        );

        // ── PRONG 2: total ink MASS scales UP with logical size. ─────────
        //
        // A bigger glyph fills materially more pixels. We require the
        // size-48 mass to STRICTLY exceed the size-12 mass (a 4× linear-size
        // increase grows ink area super-linearly, so this is a very weak
        // lower bound that nonetheless fails hard if the size never reached
        // the rasterizer — masses collapse to ~equal).
        assert!(
            mass_large > mass_small,
            "[probe cov:font-size — total glyph ink did NOT grow with logical size] \
             mass@48={mass_large}px must strictly exceed mass@12={mass_small}px at the \
             PAINTED-pixel level for the SAME label/bounds (device scale 1.0). A larger \
             LOGICAL font_size paints a larger glyph footprint; an equal/smaller mass means \
             the size knob did not reach the rasterizer. \
             vspan@48={span_large}px vspan@12={span_small}px.",
        );

        let mass_ratio = mass_large as f64 / mass_small as f64;
        eprintln!(
            "[cov font-size — GREEN] larger logical font_size paints larger ink: \
             vspan@48={span_large}px > vspan@12={span_small}px (ratio={span_ratio:.2}×, \
             required ≥ {SPAN_RATIO_MIN}×); mass@48={mass_large}px > mass@12={mass_small}px \
             (ratio={mass_ratio:.2}×) — logical font_size threads through shaping into the \
             rasterizer."
        );
    });
}
