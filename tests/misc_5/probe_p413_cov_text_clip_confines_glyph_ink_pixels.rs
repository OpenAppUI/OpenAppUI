//! **P4.13 coverage probe [text/pixel] — a `Painter::clip_rect` applied
//! before painting a paragraph CONFINES glyph INK to the clip rect: glyph
//! pixels that would land OUTSIDE the clip are suppressed (stay
//! background), while ink INSIDE the clip is preserved.**
//!
//! POSITIVE-PATH correctness probe for the painter-clip × paragraph-draw
//! seam, at the PAINTED-pixel level (no other probe reaches it):
//!
//!   `Painter::clip_rect` (`crates/openapp-paint/src/painter.rs:96`,
//!     `SkiaPainter::clip_rect` at `crates/openapp-paint/src/skia/
//!     painter.rs:1312` → `surface.canvas().clip_rect(r, …)`)
//!   ── applied BEFORE ──▶
//!   `Painter::draw_paragraph` (`painter.rs:132`,
//!     `SkiaPainter::draw_paragraph` at `skia/painter.rs:1440`)
//!     → `LaidOutParagraph::paint` (`crates/openapp-text/src/
//!       paragraph.rs:669`) draws the shaped glyphs onto the SAME canvas
//!       through the sanctioned `Painter::skia_scope` escape hatch — so
//!       the active canvas clip set above is in force during the glyph
//!       emission.
//!
//! `Text::paint` itself adds NO per-widget clip (the text.rs amplifier
//! note: `Text::paint` → `draw_paragraph_cached`, origin-only, no clip),
//! so the ONLY clip that can confine a painted paragraph is one applied
//! EXTERNALLY on the painter. This probe pins that the externally-applied
//! `clip_rect` is honored by the paragraph draw at the pixel level.
//!
//! # What it pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! Shape ONE wide single-line paragraph (no spaces → no wrap → the run is
//! genuinely wider than the clip). Render it twice into IDENTICAL white
//! surfaces at the SAME origin:
//!
//!   * UNCLIPPED control — proves the run really overflows: glyph ink
//!     EXISTS in the right-of-clip band (`x > clip_right`). Without this
//!     control the clipped assertion could pass vacuously (e.g. if the
//!     text never reached that band anyway).
//!   * CLIPPED — `save()` → `clip_rect(narrow)` → `draw_paragraph` →
//!     `restore()`. Assert BOTH halves of the clip contract:
//!       (a) ink is PRESERVED inside the clip band (the clip did not
//!           erase the visible part), AND
//!       (b) the right-of-clip band is PURE BACKGROUND (every glyph pixel
//!           that the unclipped control put there is now suppressed).
//!
//! A correct pipeline threads the canvas clip through the paragraph draw,
//! so (a) holds and (b) holds. This FAILS the instant `clip_rect` is
//! dropped / not honored by `draw_paragraph` (the clip is ignored → the
//! right-of-clip band still carries glyph ink, matching the unclipped
//! control) — the exact thread this probe pins.
//!
//! # Status
//!
//! GREEN if the clip is honored by the paragraph draw (ink inside,
//! background outside). If the right-of-clip band still has glyph ink
//! UNDER the clip, the probe is an HONEST RED witness of a NEW pixel-level
//! clip-leak defect beyond the known set — kept honest (no fix / no weaken
//! / no #[ignore]).
//!
//! # CI-font caveat (PIXEL-CAUTION compliant)
//!
//! Font rasterization is host-dependent. We do NOT assert exact glyph
//! bytes — only STRUCTURE: "ink present in band X" / "band Y is pure
//! background", with a small AA tolerance. The discriminating fact (ink
//! in the right-of-clip band UNCLIPPED, but NONE there CLIPPED) is
//! host-font-independent. On a host with no usable font the shaper emits
//! no glyphs; then the UNCLIPPED control band carries no ink and the
//! comparison is meaningless — we guard with a legibility precondition
//! (the unclipped right-of-clip band MUST carry ink) and return early with
//! an explanatory message rather than assert vacuously. A clipped
//! right-of-clip band that STILL carries ink, on a host where the
//! unclipped control DID render there, is the honest RED.
//!
//! # DEDUP
//!
//! `seam_extension_painter_contract` asserts `clip_rect` CALL ORDERING via
//! a mock painter (no pixels). `seam_temporal_clip_stack_stability` /
//! `seam_temporal_save_stack_depth_stability` assert the canvas clip-stack
//! DEPTH / cross-frame stability (no text glyphs). `damage_skia_multi_clip_
//! path_visually_identical` asserts a clip's pixel effect on FILL RECTS
//! (`fill_rect`), never on painted GLYPHS. `draw_paragraph_cached_none_
//! bypass_equiv` draws a paragraph but with NO clip. NO existing test
//! asserts the PIXEL effect of a painter clip on a painted PARAGRAPH's
//! glyph ink. This probe fills that exact gap.
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=clip_rect-confines-painted-glyph-ink-to-the-clip-band-pixels

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_text::{TextLayoutEngine, TextStyle};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

/// Offscreen surface dimensions (physical px). WIDE so the wide single-
/// line run extends well past the clip's right edge, giving a generous
/// right-of-clip band to sample.
const W: i32 = 900;
const H: i32 = 140;

/// Origin the paragraph is painted at (top-left of the text run). Slightly
/// inset so the leftmost glyph ink lands clearly inside the clip.
const ORIGIN_X: f32 = 16.0;
const ORIGIN_Y: f32 = 20.0;

/// The clip rect's right edge (physical px). The text run starts at
/// `ORIGIN_X` and extends far past this; the clip keeps only the left
/// portion. Chosen so a real shaped run is wider than `CLIP_RIGHT` while
/// the inside-clip band still captures several glyphs.
const CLIP_RIGHT: f32 = 220.0;

/// Font size — large so each glyph is a dense, unambiguous ink mass and
/// the wide run comfortably overshoots `CLIP_RIGHT`.
const FONT_SIZE: f32 = 56.0;

/// The glyph string. Stem-heavy + NO spaces → a single un-wrappable line
/// that is far wider than the clip, so it MUST cross `CLIP_RIGHT`.
const SAMPLE: &str = "WWWWWWWWWWWWWWWWWWWWWWWW";

/// "Is this pixel background (white)?" tolerance. Small — the surface is a
/// solid white pre-fill; only AA fringe deviates slightly.
const BG_TOLERANCE: u8 = 6;

/// Margin (px) inset to the RIGHT of `CLIP_RIGHT` before we start sampling
/// the "right-of-clip" band, so AA fringe straddling the clip boundary is
/// never counted as a leak.
const CLIP_EDGE_MARGIN: u32 = 6;

/// Minimum glyph-ink pixels the UNCLIPPED right-of-clip band must carry
/// for the clip witness to be meaningful (host legibility precondition).
const RIGHT_BAND_LEGIBILITY_FLOOR: u32 = 60;

/// Minimum glyph-ink pixels the CLIPPED inside-clip band must still carry
/// (the clip must PRESERVE the visible part, not erase everything).
const INSIDE_BAND_INK_FLOOR: u32 = 60;

/// The white background fill both surfaces start from.
const BG: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// Count non-background (glyph-ink) pixels in the physical rectangle
/// `[x0, x1) × [y0, y1)` of an RGBA8 buffer (canonical golden layout).
fn count_ink(rgba: &[u8], width: u32, x0: u32, x1: u32, y0: u32, y1: u32, tol: u8) -> u32 {
    let row_bytes = (width as usize) * 4;
    let mut n = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px.iter().zip(BG.iter()).any(|(a, b)| a.abs_diff(*b) > tol);
            if distinct {
                n += 1;
            }
        }
    }
    n
}

/// Render the wide single-line paragraph at `(ORIGIN_X, ORIGIN_Y)` onto a
/// fresh white surface. If `clip` is `Some(rect)`, apply `clip_rect(rect)`
/// (under a save/restore pair) BEFORE the paragraph draw, exactly as
/// external widget code would constrain a child's paint. Returns the
/// surface's RGBA8 pixel buffer.
fn render(clip: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let mut painter = build_test_painter(surface);

    // Solid white pre-fill so "background" is an unambiguous, uniform
    // reference and every glyph pixel is a clear deviation from it.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: W as f32,
                height: H as f32,
            },
        },
        &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)),
    );

    // Shape ONE wide single-line run. `f32::INFINITY` width → no wrap, so
    // the run is genuinely wider than the clip and MUST overflow it. Black
    // text on white for maximal ink contrast.
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0x00, 0x00, 0x00));
    let paragraph = engine.layout(
        SAMPLE,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    match clip {
        Some(rect) => {
            // Apply the clip at save-depth 1 so it lives ABOVE the canvas
            // entry state. `LaidOutParagraph::paint` enters a `skia_scope`
            // that restores to ITS entry save-count (which is this depth-1
            // state), so our clip is in force during glyph emission and is
            // cleanly torn down by our matching `restore()`.
            painter.save();
            painter.clip_rect(rect);
            painter.draw_paragraph(
                &paragraph,
                openapp_geo::space::Point::new(ORIGIN_X, ORIGIN_Y),
            );
            painter.restore();
        }
        None => {
            painter.draw_paragraph(
                &paragraph,
                openapp_geo::space::Point::new(ORIGIN_X, ORIGIN_Y),
            );
        }
    }

    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let read_info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let read_ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(read_ok, "surface readback must succeed");
    rgba
}

// P4.13 cov text/pixel: a painter clip_rect applied before draw_paragraph confines the painted glyph ink to the clip band
#[test]
fn clip_rect_confines_painted_glyph_ink_to_the_clip_band() {
    let clip = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: CLIP_RIGHT,
            height: H as f32,
        },
    };

    let unclipped = render(None);
    let clipped = render(Some(clip));

    let w = W as u32;
    let h = H as u32;

    // Band X-extents.
    let inside_x0 = 0u32;
    let inside_x1 = (CLIP_RIGHT as u32).saturating_sub(CLIP_EDGE_MARGIN); // strictly left of the clip edge
    let right_x0 = (CLIP_RIGHT as u32) + CLIP_EDGE_MARGIN; // strictly right of the clip edge
    let right_x1 = w;

    // Setup invariant: bands are well-formed and disjoint across the clip
    // boundary.
    assert!(
        inside_x1 > inside_x0 && right_x1 > right_x0 && inside_x1 <= right_x0,
        "[cov clip-ink PRECONDITION] bands must be well-formed + disjoint across the clip edge: \
         inside=[{inside_x0},{inside_x1}) right=[{right_x0},{right_x1}) clip_right={CLIP_RIGHT} \
         margin={CLIP_EDGE_MARGIN}. (Setup invariant.)"
    );

    // ── UNCLIPPED control: the run MUST carry glyph ink in the
    //    right-of-clip band — that is what makes the clip witness
    //    discriminating. If the host has no usable font the run renders no
    //    glyphs there; the witness is then meaningless → return early
    //    (PIXEL-CAUTION), do NOT assert vacuously.
    let unclipped_right_ink = count_ink(&unclipped, w, right_x0, right_x1, 0, h, BG_TOLERANCE);
    if unclipped_right_ink < RIGHT_BAND_LEGIBILITY_FLOOR {
        eprintln!(
            "[cov clip-ink — INCONCLUSIVE] the unclipped wide run did not render glyph ink in the \
             right-of-clip band on this host (unclipped_right_ink={unclipped_right_ink} < floor \
             {RIGHT_BAND_LEGIBILITY_FLOOR}; text='{SAMPLE}' @ {FONT_SIZE}px, clip_right={CLIP_RIGHT}, \
             surface {W}x{H}). The host font collection likely lacks a usable face, so the clip \
             confinement cannot be witnessed here. Re-run on a host with real system fonts. \
             (NOT a defect — per the PIXEL-CAUTION contract.)"
        );
        return;
    }

    // ── Clipped legibility: the clip must PRESERVE the visible (inside)
    //    part — a clip that erases everything is not honoring; assert ink
    //    survives inside the clip band.
    let clipped_inside_ink = count_ink(&clipped, w, inside_x0, inside_x1, 0, h, BG_TOLERANCE);
    assert!(
        clipped_inside_ink >= INSIDE_BAND_INK_FLOOR,
        "[cov clip-ink — preserved-inside] CLIPPED render must keep glyph ink INSIDE the clip band \
         (x in [{inside_x0},{inside_x1})), got {clipped_inside_ink} < floor {INSIDE_BAND_INK_FLOOR}. \
         A correct clip confines paint to the clip rect WITHOUT erasing the visible part. The \
         unclipped control rendered legible ink (right-band ink={unclipped_right_ink}), so an empty \
         inside band means the clip nuked everything rather than confining it. \
         (text='{SAMPLE}' @ {FONT_SIZE}px, clip_right={CLIP_RIGHT}.)"
    );

    // ── CANONICAL ASSERTION: the CLIPPED render's right-of-clip band must
    //    be PURE BACKGROUND. Every glyph pixel the unclipped control put
    //    there (>= {RIGHT_BAND_LEGIBILITY_FLOOR}) MUST be suppressed by the
    //    clip. We allow a tiny AA-fringe budget right at the boundary even
    //    though we already inset by CLIP_EDGE_MARGIN.
    let clipped_right_ink = count_ink(&clipped, w, right_x0, right_x1, 0, h, BG_TOLERANCE);
    const RIGHT_BAND_LEAK_BUDGET: u32 = 4; // generous AA fringe budget past the inset margin

    // FAILS (RED — NEW pixel-level clip-leak bug) if the clip is NOT
    // honored by the paragraph draw: the right-of-clip band still carries
    // glyph ink (≈ the unclipped control), so clipped_right_ink stays high
    // instead of collapsing to background. GREEN if the clip confines the
    // glyph ink.
    assert!(
        clipped_right_ink <= RIGHT_BAND_LEAK_BUDGET,
        "[cov clip-ink — honored] CLIPPED render's RIGHT-OF-CLIP band (x in [{right_x0},{right_x1})) \
         must be pure background, got {clipped_right_ink} ink pixels (> budget \
         {RIGHT_BAND_LEAK_BUDGET}). The UNCLIPPED control put {unclipped_right_ink} ink pixels there, \
         and the inside-clip band still has {clipped_inside_ink} ink — so the run DOES overflow the \
         clip, and ink surviving right of clip_right={CLIP_RIGHT} means the painter clip did NOT \
         confine the paragraph draw: Painter::clip_rect (skia/painter.rs:1312) → canvas.clip_rect → \
         LaidOutParagraph::paint (paragraph.rs:669) via skia_scope. Pixel-level clip-leak on painted \
         GLYPHS (no existing test covers this). (text='{SAMPLE}' @ {FONT_SIZE}px.)"
    );

    eprintln!(
        "[cov clip-ink — GREEN] clip honored on painted glyphs: inside-clip ink \
         (x<{}) kept={clipped_inside_ink}; right-of-clip ink unclipped={unclipped_right_ink} → \
         clipped={clipped_right_ink} (<= budget {RIGHT_BAND_LEAK_BUDGET}). Painter::clip_rect \
         confines draw_paragraph's glyph ink at the pixel level.",
        inside_x1
    );
}
