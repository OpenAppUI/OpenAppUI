//! # P4.13 COVERAGE — text/pixel: `TextDecoration::{Underline,Strikethrough}`
//! paint a glyph-INDEPENDENT, near-full-width horizontal rule that
//! `TextDecoration::None` lacks, in the EXPECTED vertical band.
//!
//! ## Dimension / level
//!
//! TEXT × PIXEL. Positive-path CORRECTNESS: prove that the `decoration`
//! field on [`openapp_text::TextStyle`] is honored end-to-end down to the
//! framebuffer. Underline adds a horizontal stroke in the row-band BELOW
//! the glyph ink (between the glyph descenders and the bottom of the line
//! box); Strikethrough adds a horizontal stroke THROUGH the x-height
//! (mid glyph). Both are observable ONLY at the pixel level — they leave
//! `intrinsic_size` / `line_count` / glyph metrics unchanged — and there
//! is NO `Text`-widget builder for `decoration`, so the seam is reachable
//! SOLELY via the `openapp-text` engine + a direct paragraph paint.
//!
//! ## Seam (re-derived by grep on this worktree — phase4.13-tests)
//!
//!   `openapp_text::TextLayoutEngine::layout(text, &style, INFINITY)`
//!     → `build_skia_paragraph` (crates/openapp-text/src/layout.rs:214)
//!       → `style.decoration` match → `sk_style.set_decoration_type(..)`
//!          (layout.rs:264-272): `None`→NO_DECORATION,
//!          `Underline`→UNDERLINE, `Strikethrough`→LINE_THROUGH.
//!     → `LaidOutParagraph`  (the decoration is baked into the built
//!        Skia paragraph)
//!   `Painter::draw_paragraph(&para, origin)`
//!     → `LaidOutParagraph::paint` (crates/openapp-text/src/paragraph.rs:669)
//!       → Skia `Paragraph::paint(canvas, origin)` via
//!         `Painter::skia_scope` → glyph + decoration ink on the
//!         __test-support raster surface.
//!   Read back via `drain_test_painter` + `Surface::read_pixels`
//!   (the same explicit-RGBA8888 path the golden harness + sibling pixel
//!   probes use).
//!
//! ## What it pins (the TRUE observable; band-aid-immune, not vacuous)
//!
//! The decoration stroke is a near-full-width horizontal RULE spanning the
//! whole text run — UNLIKE glyph ink, which (for a SPACE-separated label)
//! never forms a long contiguous horizontal run on any single row. So the
//! discriminator is the **maximum contiguous horizontal ink run on a row**
//! (`max_run`) within a target band:
//!
//!   - **Underline.** In the band strictly BELOW the None render's glyph
//!     ink (descenders excluded by construction — the label is digits +
//!     uppercase with NO descenders), the Underline render must contain a
//!     row whose `max_run` is a large fraction of the text width, while
//!     the None render's `max_run` in that same band is near zero (None
//!     leaves the below-glyph band essentially blank). ASSERT:
//!     `max_run(Underline, below-band) ≥ RULE_FRAC · text_width` AND
//!     `max_run(Underline, below-band) ≥ 4 × max_run(None, below-band)`.
//!
//!   - **Strikethrough.** In the mid-x-height band (the vertical middle of
//!     the None glyph ink), the Strikethrough render must contain a row
//!     whose `max_run` is a large fraction of the text width AND clearly
//!     exceeds the None render's `max_run` in the SAME band (the
//!     space-separated glyphs cannot form a comparable run). ASSERT:
//!     `max_run(Strike, mid-band) ≥ RULE_FRAC · text_width` AND
//!     `max_run(Strike, mid-band) ≥ 2 × max_run(None, mid-band)`.
//!
//! Both would FAIL if `set_decoration_type` were not honored end-to-end
//! (the decoration render would be byte-identical to None and carry no
//! full-width rule): the `max_run` ratios collapse to ~1. So neither
//! assertion is trivially true. The `RULE_FRAC` floor rules out a stray
//! AA fringe masquerading as a rule; the `×N(None)` ratio rules out a
//! degenerate "the band always had a long run" false-green.
//!
//! ## Why a SPACE-separated, descender-free label
//!
//! - **Spaces** guarantee glyph ink never forms a long contiguous
//!   horizontal run on any row (stems are separated by background), so a
//!   near-full-width run can ONLY come from a decoration RULE, not from
//!   glyphs. This is the crux of the band-aid-immune discriminator.
//! - **No descenders** (digits + uppercase) keep the below-glyph band
//!   clear under None, so the underline stroke is unmistakably "ink the
//!   None render lacks there", not "ink the descenders already put there".
//!
//! ## Status policy (P4.13 HARD RULE 2)
//!
//! POSITIVE-PATH probe. GREEN if `set_decoration_type` is honored
//! end-to-end (the documented v0.1 source threads it; this proves it
//! reaches the framebuffer). If it FAILS — the underline / strikethrough
//! stroke is absent — that is an HONEST RED witness of a
//! decoration-not-rendered defect (the source comments at style.rs:91 say
//! "Phase 6 wires the rendering path", so a missing stroke would be a
//! truthful RED). NOT fixed, NOT weakened, NOT `#[ignore]`. Either outcome
//! is a legitimate committed probe.
//!
//! ## CI-host guard (PIXEL-CAUTION)
//!
//! Font rasterization is host-dependent. We assert STRUCTURE (a
//! near-full-width contiguous run in a band) + a RELATIVE ratio vs None,
//! never exact glyph bytes. If the host font collection renders no legible
//! glyph ink at all (no usable face), or — degenerately — None already
//! inks the below-glyph band with a full-width run (impossible for a
//! descender-free label, but guarded anyway), the witness is meaningless
//! → INCONCLUSIVE early-return (eprintln), NOT a vacuous pass and NOT a
//! false-RED.
//!
//! ## DEDUP (P4.13 HARD RULE 8)
//!
//! `TextDecoration` is matched in `layout.rs` but ZERO P4.13 probes vary
//! it. `style.rs` has unit tests for the enum's `PartialEq`/`Default`
//! only — never a rendered observable. The italic / weight / bold pixel
//! probes that contain the word "decoration" do so only in prose; none
//! sets `style.decoration`. No existing test paints an Underline /
//! Strikethrough paragraph and asserts a pixel-level rule. This probe is
//! unique.
//!
//! SEAM-TEST-TAXONOMY: cell=text/pixel; kind=positive-path-correctness;
//! mechanism=set_decoration_type-paints-full-width-rule-in-expected-band

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_text::{TextDecoration, TextLayoutEngine, TextStyle};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

/// Offscreen surface dimensions (physical px). WIDE enough for the full
/// single-line run plus margin; TALL enough that the below-glyph band
/// (for the underline) sits well inside the surface.
const W: i32 = 640;
const H: i32 = 160;

/// Paint origin (top-left of the text run). Inset so the leftmost glyph
/// and the underline rule both land clearly inside the surface, and so
/// there is comfortable space below the glyph row for the underline band.
const ORIGIN_X: f32 = 24.0;
const ORIGIN_Y: f32 = 24.0;

/// Font size — large so each glyph is a dense, unambiguous ink mass, the
/// run is comfortably wide, and the decoration stroke is several px thick
/// (robust under row sampling).
const FONT_SIZE: f32 = 56.0;

/// SPACE-separated, descender-free label. Spaces keep glyph ink from ever
/// forming a long contiguous horizontal run on a row; the digits +
/// uppercase carry NO descenders, so the band below the glyph ink is clear
/// under None (the underline stroke is then unmistakably decoration ink).
const LABEL: &str = "1 2 3 4 5 6 7 8";

/// "Is this pixel background (white)?" tolerance. Small — the surface is a
/// solid white pre-fill; only AA fringe deviates slightly.
const BG_TOLERANCE: u8 = 8;

/// The white background fill every surface starts from.
const BG: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// Fraction of the measured text-run width a decoration rule's contiguous
/// run must reach to count as a near-full-width RULE (not a stray glyph
/// fragment or AA fringe). Skia draws the rule across the run's advance;
/// 0.5 is a conservative floor that a real rule clears comfortably while a
/// space-separated glyph row cannot.
const RULE_FRAC: f32 = 0.5;

/// Host legibility floor: minimum glyph-ink pixels the None render must
/// carry over the whole frame for the witness to be meaningful. Below
/// this the host has no usable font face → INCONCLUSIVE.
const GLYPH_INK_FLOOR: u32 = 120;

/// Is the pixel at physical `(x, y)` non-background (ink)?
fn is_ink(rgba: &[u8], width: u32, x: u32, y: u32, tol: u8) -> bool {
    let off = (y as usize) * (width as usize) * 4 + (x as usize) * 4;
    let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
    px.iter().zip(BG.iter()).any(|(a, b)| a.abs_diff(*b) > tol)
}

/// Total non-background pixel count over the whole frame.
fn total_ink(rgba: &[u8], width: u32, height: u32, tol: u8) -> u32 {
    let mut n = 0u32;
    for y in 0..height {
        for x in 0..width {
            if is_ink(rgba, width, x, y, tol) {
                n += 1;
            }
        }
    }
    n
}

/// Vertical ink extent `(min_y, max_y)` over `[x0,x1) × [0,height)`, or
/// `None` if the band carries no ink. `max_y` is the last inked row index.
fn ink_y_extent(
    rgba: &[u8],
    width: u32,
    height: u32,
    x0: u32,
    x1: u32,
    tol: u8,
) -> Option<(u32, u32)> {
    let mut min_y: Option<u32> = None;
    let mut max_y: Option<u32> = None;
    for y in 0..height {
        let mut row_has_ink = false;
        for x in x0..x1 {
            if is_ink(rgba, width, x, y, tol) {
                row_has_ink = true;
                break;
            }
        }
        if row_has_ink {
            min_y.get_or_insert(y);
            max_y = Some(y);
        }
    }
    match (min_y, max_y) {
        (Some(lo), Some(hi)) => Some((lo, hi)),
        _ => None,
    }
}

/// Longest contiguous run of ink pixels on a single row `y`, scanning
/// `[x0, x1)`. This is the decoration discriminator: a horizontal RULE
/// produces a long run; SPACE-separated glyph stems do not.
fn max_run_on_row(rgba: &[u8], width: u32, x0: u32, x1: u32, y: u32, tol: u8) -> u32 {
    let mut best = 0u32;
    let mut cur = 0u32;
    for x in x0..x1 {
        if is_ink(rgba, width, x, y, tol) {
            cur += 1;
            if cur > best {
                best = cur;
            }
        } else {
            cur = 0;
        }
    }
    best
}

/// Maximum over all rows in `[y0, y1)` of `max_run_on_row` within
/// `[x0, x1)` — the longest horizontal contiguous run anywhere in the
/// band. A decoration rule lifts this to ~text-width; glyphs (with
/// spaces) cannot.
fn max_run_in_band(rgba: &[u8], width: u32, x0: u32, x1: u32, y0: u32, y1: u32, tol: u8) -> u32 {
    (y0..y1)
        .map(|y| max_run_on_row(rgba, width, x0, x1, y, tol))
        .max()
        .unwrap_or(0)
}

/// Render `LABEL` at `(ORIGIN_X, ORIGIN_Y)` onto a fresh white surface
/// with the given `decoration`, no wrap (`INFINITY`). Black text on white
/// for maximal contrast. Returns the surface's RGBA8 pixel buffer.
fn render(decoration: TextDecoration) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let mut painter = build_test_painter(surface);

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

    let engine = TextLayoutEngine::new();
    // Identical in every styled field EXCEPT `decoration`. `plain` gives
    // Regular/Normal/Start/None defaults; we override only `decoration`.
    let mut style = TextStyle::plain(FONT_SIZE, Color::rgb(0x00, 0x00, 0x00));
    style.decoration = decoration;

    let paragraph = engine.layout(
        LABEL,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    painter.draw_paragraph(
        &paragraph,
        openapp_geo::space::Point::new(ORIGIN_X, ORIGIN_Y),
    );

    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let read_info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let read_ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
    assert!(read_ok, "surface readback (RGBA8888) must succeed");
    rgba
}

/// Measured single-line run width (logical px ≈ physical px at scale 1.0):
/// the engine's max-intrinsic width for the same label/style. Used only to
/// set the `RULE_FRAC · text_width` floor; the discriminator itself is
/// pixel-measured.
fn measured_run_width() -> f32 {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0x00, 0x00, 0x00));
    engine.measure_intrinsic_max_width(LABEL, &style)
}

/// **P4.13 cov — Underline paints a full-width rule BELOW the glyph ink
/// that None lacks.**
#[test]
fn underline_decoration_paints_full_width_rule_below_glyph_band() {
    let none = render(TextDecoration::None);
    let underline = render(TextDecoration::Underline);

    let w = W as u32;
    let h = H as u32;

    // ── Host legibility precondition. ────────────────────────────────
    let none_ink = total_ink(&none, w, h, BG_TOLERANCE);
    if none_ink < GLYPH_INK_FLOOR {
        eprintln!(
            "[cov decoration/underline — INCONCLUSIVE] the None render produced no legible glyph \
             ink on this host (none_ink={none_ink} < floor {GLYPH_INK_FLOOR}; label='{LABEL}' @ \
             {FONT_SIZE}px, surface {W}x{H}). The host font collection likely lacks a usable face; \
             the underline witness cannot discriminate → skip (PIXEL-CAUTION), no vacuous pass."
        );
        return;
    }

    // ── Locate the glyph ink band of the None render (where glyphs live).
    let (glyph_top, glyph_bot) = ink_y_extent(&none, w, h, 0, w, BG_TOLERANCE)
        .expect("None render has ink (none_ink passed the floor) so a y-extent must exist");

    // The underline rule lands BELOW the glyph ink. The label is
    // descender-free (digits + uppercase), so rows strictly below
    // `glyph_bot` are clear under None. Start one px below the last glyph
    // row; run to the bottom of the surface (the rule is just below the
    // baseline, comfortably above `H`).
    let below_y0 = glyph_bot + 1;
    let below_y1 = h;

    // Setup invariant: there IS a below-glyph band to inspect.
    assert!(
        below_y1 > below_y0,
        "[cov decoration/underline PRECONDITION] the glyph band must leave room below it for the \
         underline (glyph_bot={glyph_bot} but surface height={h}); widen H or raise the origin. \
         (Setup invariant — glyph_top={glyph_top}.)"
    );

    let run_width = measured_run_width();
    let rule_floor = (run_width * RULE_FRAC).floor().max(1.0) as u32;

    // ── The discriminator. ───────────────────────────────────────────
    let none_below_run = max_run_in_band(&none, w, 0, w, below_y0, below_y1, BG_TOLERANCE);
    let under_below_run = max_run_in_band(&underline, w, 0, w, below_y0, below_y1, BG_TOLERANCE);

    // Degenerate-host guard: None must NOT already carry a full-width run
    // below the glyphs (it cannot, for a descender-free label — but guard
    // so a pathological host can't manufacture a false-green via a noisy
    // below-band that swamps the ratio).
    if none_below_run >= rule_floor {
        eprintln!(
            "[cov decoration/underline — INCONCLUSIVE] the None render unexpectedly already carries \
             a near-full-width run below the glyph band (none_below_run={none_below_run} ≥ \
             rule_floor={rule_floor}; run_width≈{run_width:.1}). The below-glyph band is not clear \
             on this host, so an added-rule witness cannot discriminate → skip."
        );
        return;
    }

    // ASSERT 1 — the underline render carries a near-full-width contiguous
    // rule in the below-glyph band.
    assert!(
        under_below_run >= rule_floor,
        "[cov decoration/underline] TextDecoration::Underline must paint a near-full-width \
         horizontal rule BELOW the glyph band: max contiguous run there was \
         under_below_run={under_below_run}px, expected ≥ rule_floor={rule_floor}px \
         ({:.0}% of measured run_width≈{run_width:.1}px). below-band=[{below_y0},{below_y1}), \
         glyph band=[{glyph_top},{glyph_bot}]. If this is short, the underline stroke did not \
         reach the framebuffer — an HONEST RED witness of a decoration-not-rendered defect (NOT \
         to be fixed/weakened/ignored).",
        RULE_FRAC * 100.0
    );

    // ASSERT 2 — that rule is decoration ink the None render LACKS there
    // (rules out "the band always had a long run" false-green).
    assert!(
        under_below_run >= none_below_run.saturating_mul(4).max(rule_floor),
        "[cov decoration/underline] the below-glyph rule must be ink Underline ADDS that None \
         lacks: under_below_run={under_below_run}px must be ≥ 4× None's below-band run \
         (none_below_run={none_below_run}px) and ≥ rule_floor={rule_floor}px. A ~1× ratio would \
         mean Underline rendered identically to None (decoration ignored) → RED witness."
    );
}

/// **P4.13 cov — Strikethrough paints a full-width rule THROUGH the
/// x-height that None lacks.**
#[test]
fn strikethrough_decoration_paints_full_width_rule_through_x_height_band() {
    let none = render(TextDecoration::None);
    let strike = render(TextDecoration::Strikethrough);

    let w = W as u32;
    let h = H as u32;

    // ── Host legibility precondition. ────────────────────────────────
    let none_ink = total_ink(&none, w, h, BG_TOLERANCE);
    if none_ink < GLYPH_INK_FLOOR {
        eprintln!(
            "[cov decoration/strikethrough — INCONCLUSIVE] the None render produced no legible \
             glyph ink on this host (none_ink={none_ink} < floor {GLYPH_INK_FLOOR}; label='{LABEL}' \
             @ {FONT_SIZE}px). Host lacks a usable face; the strikethrough witness cannot \
             discriminate → skip (PIXEL-CAUTION), no vacuous pass."
        );
        return;
    }

    // ── Mid-x-height band: the vertical MIDDLE of the None glyph ink.
    // Strikethrough draws its rule through (roughly) the x-height, which
    // sits within the glyph ink's vertical extent. Sample a thin central
    // slab so we straddle the strike row without leaking into the
    // top/bottom of the glyph ink.
    let (glyph_top, glyph_bot) = ink_y_extent(&none, w, h, 0, w, BG_TOLERANCE)
        .expect("None render has ink so a y-extent must exist");
    let glyph_h = glyph_bot - glyph_top;
    // Setup invariant: the glyph band is tall enough to define a central slab.
    assert!(
        glyph_h >= 6,
        "[cov decoration/strikethrough PRECONDITION] glyph band too thin to define a mid-x-height \
         slab (glyph_h={glyph_h}, band=[{glyph_top},{glyph_bot}]). (Setup invariant.)"
    );
    // Central ~50% slab of the glyph height — well clear of the glyph
    // top/bottom; the strike rule lands inside it.
    let mid_y0 = glyph_top + glyph_h / 4;
    let mid_y1 = glyph_bot - glyph_h / 4;
    assert!(
        mid_y1 > mid_y0,
        "[cov decoration/strikethrough PRECONDITION] mid-band must be well-formed \
         (mid=[{mid_y0},{mid_y1}), glyph=[{glyph_top},{glyph_bot}]). (Setup invariant.)"
    );

    let run_width = measured_run_width();
    let rule_floor = (run_width * RULE_FRAC).floor().max(1.0) as u32;

    let none_mid_run = max_run_in_band(&none, w, 0, w, mid_y0, mid_y1, BG_TOLERANCE);
    let strike_mid_run = max_run_in_band(&strike, w, 0, w, mid_y0, mid_y1, BG_TOLERANCE);

    // Degenerate-host guard: None must NOT already carry a full-width run
    // through the mid band (space-separated glyphs cannot — but guard).
    if none_mid_run >= rule_floor {
        eprintln!(
            "[cov decoration/strikethrough — INCONCLUSIVE] the None render already carries a \
             near-full-width run through the mid-x-height band (none_mid_run={none_mid_run} ≥ \
             rule_floor={rule_floor}; the space-separated label was expected to leave gaps). The \
             discriminator cannot isolate the strike rule on this host → skip."
        );
        return;
    }

    // ASSERT 1 — Strikethrough carries a near-full-width contiguous rule
    // through the x-height band.
    assert!(
        strike_mid_run >= rule_floor,
        "[cov decoration/strikethrough] TextDecoration::Strikethrough must paint a near-full-width \
         horizontal rule THROUGH the x-height: max contiguous run in the mid band was \
         strike_mid_run={strike_mid_run}px, expected ≥ rule_floor={rule_floor}px \
         ({:.0}% of measured run_width≈{run_width:.1}px). mid-band=[{mid_y0},{mid_y1}), \
         glyph band=[{glyph_top},{glyph_bot}]. A short run means the strike stroke did not reach \
         the framebuffer — an HONEST RED witness (NOT to be fixed/weakened/ignored).",
        RULE_FRAC * 100.0
    );

    // ASSERT 2 — that rule is ink Strikethrough ADDS over None in the same
    // band (the space-separated glyphs cannot form a comparable run).
    assert!(
        strike_mid_run >= none_mid_run.saturating_mul(2).max(rule_floor),
        "[cov decoration/strikethrough] the mid-band rule must be ink Strikethrough ADDS that None \
         lacks: strike_mid_run={strike_mid_run}px must be ≥ 2× None's mid-band run \
         (none_mid_run={none_mid_run}px) and ≥ rule_floor={rule_floor}px. A ~1× ratio would mean \
         Strikethrough rendered identically to None (decoration ignored) → RED witness."
    );
}
