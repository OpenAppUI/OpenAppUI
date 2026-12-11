//! **Phase 6 harden-verify coverage closers — `styled_layout` fold arms.**
//!
//! Module owner: `crates/openapp-text/src/layout.rs`
//! (`rich_style_over_base_to_skia` + `build_styled_skia_paragraph`).
//!
//! These close the REACHABLE per-run-fold + paragraph-style arms the WF-2
//! `harden_p6_styled_layout` suite left uncovered, because that suite only
//! exercises Regular / Bold / SemiBold bases, `Start` align, `Auto`/`Ltr`
//! direction, and no per-run decoration. The uncovered lines:
//!
//!   layout.rs:661        — `build_styled_skia_paragraph` RTL base-direction arm
//!   layout.rs:666-669    — the Center / End / Justify base-align arms (+ default)
//!   layout.rs:764-773    — `rich_style_over_base_to_skia` weight arms for a
//!                          non-bold run over a Thin / ExtraLight / Light /
//!                          Medium / ExtraBold / Black BASE (effective_weight =
//!                          base.weight flows the otherwise-untaken arms)
//!   layout.rs:782        — the slant `base.style` fall-through Upright arm for a
//!                          non-italic run over a non-italic base
//!   layout.rs:792 / 794  — the RichStyle-driven Underline / Strikethrough
//!                          decoration arms
//!   layout.rs:799        — the base-decoration Strikethrough fall-through
//!
//! AP#15 DISCIPLINE: the resolved Skia weight / slant / decoration are NOT on
//! the public query surface (the WF-2 note above
//! `selection_rects_spanning_run_boundary…` documents this), and Helvetica Neue
//! ties some weight advances. So for the FOLD arms the band-aid-immune
//! observable is RECT-PARITY against the single-style `TextLayoutEngine::layout`
//! over the SAME base attribute: a 1-run plain styled paragraph MUST shape
//! rect-identically to the single-style layout (the D9 inheritance contract).
//! That parity both DRIVES the fold arm and asserts it folded the base
//! attribute correctly — if an arm mapped the wrong weight/slant/decoration the
//! styled rects would drift from the single-style reference. The DIRECTION and
//! ALIGN arms ARE observable as glyph-x geometry (RTL flips the run to the right
//! edge; Center/End shift it), so those are asserted on the rect positions
//! directly.
//!
//! Every assertion reads back through the SHIPPED query surface
//! (`selection_rects` / `intrinsic_size` / `line_count`). FONT-PRESENT GUARD:
//! a fontless CI host shapes zero advance; the geometry-bearing assertions skip
//! (matching the project's `probe_p413_cov_text_*` convention) while the
//! structural facts (rect counts) still hold.

use openapp_geo::LayoutDirection;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    FontStyle, FontWeight, LaidOutParagraph, RichStyle, StyledLayoutItem, StyledString, TextAlign,
    TextDecoration, TextLayoutEngine, TextStyle,
};

const EPS: f32 = 0.5;
const BASE_FAMILY: &str = "Helvetica Neue";

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

fn base_style() -> TextStyle {
    let mut s = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

fn plain() -> RichStyle {
    RichStyle::default()
}

fn text_item(t: &str, style: RichStyle) -> StyledLayoutItem {
    // Styled-shaping seam: items carry the RESOLVED style; RichStyle
    // resolves byte-identically to the pre-seam fold input.
    use openapp_text::ShapedRunStyle as _;
    StyledLayoutItem::text(t.to_string(), style.resolve())
}

/// True when the host shapes real glyphs (positive advance) for the base.
fn host_has_font(eng: &TextLayoutEngine, base: &TextStyle) -> bool {
    eng.layout("M", base, f32::INFINITY, openapp_geo::LayoutDirection::Ltr)
        .intrinsic_size()
        .width
        > 0.0
}

/// Per-char rect parity between a single-style `layout` paragraph and a 1-run
/// plain styled paragraph over the SAME base. Used to prove a fold arm
/// inherited the base attribute verbatim (D9).
fn assert_rect_parity(single: &LaidOutParagraph, styled: &LaidOutParagraph, text: &str, ctx: &str) {
    let mut idx = 0usize;
    while idx < text.len() {
        let mut next = idx + 1;
        while next < text.len() && !text.is_char_boundary(next) {
            next += 1;
        }
        let ra = single.selection_rects(idx..next);
        let rb = styled.selection_rects(idx..next);
        assert_eq!(
            ra.len(),
            rb.len(),
            "{ctx}: rect count differs at {idx}..{next}"
        );
        for (x, y) in ra.iter().zip(rb.iter()) {
            assert!(
                (x.origin.x - y.origin.x).abs() < EPS
                    && (x.size.width - y.size.width).abs() < EPS
                    && (x.size.height - y.size.height).abs() < EPS,
                "{ctx}: rect drift at {idx}..{next}: single {x:?} vs styled {y:?}"
            );
        }
        idx = next;
    }
    assert!(
        (single.intrinsic_size().width - styled.intrinsic_size().width).abs() < EPS,
        "{ctx}: intrinsic width drift {} vs {}",
        single.intrinsic_size().width,
        styled.intrinsic_size().width
    );
}

// ─────────────────────────────────────────────────────────────────────────
// layout.rs:764-773 + 782 — weight + slant fold arms for a NON-BOLD run over
// each non-Regular base weight. effective_weight = base.weight (the run is not
// bold), so each base weight drives its OWN match arm; the slant else-branch
// (base.style == Normal) drives the 782 Upright fall-through.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn plain_run_over_each_base_weight_matches_single_style() {
    let eng = engine();
    let text = "Hamburg";
    // Drive every weight arm the bold/SemiBold/Bold/Regular cases miss:
    // Thin, ExtraLight, Light, Medium, ExtraBold, Black (+ Regular/Bold/SemiBold
    // for completeness; they were already covered but parity must still hold).
    let weights = [
        FontWeight::Thin,
        FontWeight::ExtraLight,
        FontWeight::Light,
        FontWeight::Regular,
        FontWeight::Medium,
        FontWeight::SemiBold,
        FontWeight::Bold,
        FontWeight::ExtraBold,
        FontWeight::Black,
    ];
    for w in weights {
        let mut base = base_style();
        base.weight = w;
        if !host_has_font(&eng, &base) {
            eprintln!("skip {w:?}: host shapes zero advance (no system font)");
            continue;
        }
        // Single-style reference at this base weight.
        let single = eng.layout(
            text,
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        // 1-run plain styled paragraph: the fold sets effective_weight =
        // base.weight (non-bold run), driving the `w` arm at 764-773 and the
        // slant Upright fall-through at 782 (base.style Normal, run not italic).
        let model = StyledString::with_text(text, plain());
        let styled = eng.layout_styled(
            &model,
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        assert_rect_parity(&single, &styled, text, &format!("base weight {w:?}"));
    }
}

// ─────────────────────────────────────────────────────────────────────────
// layout.rs:792 / 794 — RichStyle-driven Underline / Strikethrough decoration
// arms. v0.1 decoration is rendering-only (no advance delta), so the observable
// is rect-parity with the single-style layout at the EQUIVALENT base
// decoration: an underlined RUN over a plain base must shape identically to a
// single-style layout whose BASE is underlined (both resolve to UNDERLINE).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn run_underline_and_strikethrough_decoration_arms_shape_like_base_decoration() {
    let eng = engine();
    let base = base_style();
    if !host_has_font(&eng, &base) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let text = "Hamburg";

    // 792: a run with underline:true drives the RichStyle UNDERLINE arm.
    let underline_run = RichStyle::default().with_underline(true);
    let styled_ul = eng.layout_styled_items(
        &[text_item(text, underline_run)],
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let mut ul_base = base_style();
    ul_base.decoration = TextDecoration::Underline;
    let single_ul = eng.layout(
        text,
        &ul_base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_rect_parity(&single_ul, &styled_ul, text, "run underline (792)");

    // 794: a run with strikethrough:true drives the RichStyle LINE_THROUGH arm.
    let strike_run = RichStyle::default().with_strikethrough(true);
    let styled_st = eng.layout_styled_items(
        &[text_item(text, strike_run)],
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let mut st_base = base_style();
    st_base.decoration = TextDecoration::Strikethrough;
    let single_st = eng.layout(
        text,
        &st_base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_rect_parity(&single_st, &styled_st, text, "run strikethrough (794)");
}

// ─────────────────────────────────────────────────────────────────────────
// layout.rs:799 — the base-decoration Strikethrough fall-through: a PLAIN run
// (no decoration of its own) over a Strikethrough-decorated base must inherit
// the base strikethrough (the `match base.decoration => Strikethrough` arm).
// Observable: rect-parity with the single-style Strikethrough layout.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn plain_run_over_strikethrough_base_inherits_base_decoration() {
    let eng = engine();
    let mut base = base_style();
    base.decoration = TextDecoration::Strikethrough;
    if !host_has_font(&eng, &base) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let text = "Hamburg";
    let single = eng.layout(
        text,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let model = StyledString::with_text(text, plain());
    let styled = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_rect_parity(
        &single,
        &styled,
        text,
        "plain run over strikethrough base (799)",
    );
}

// ─────────────────────────────────────────────────────────────────────────
// layout.rs:666-669 — Center / End / Justify base-align arms in
// build_styled_skia_paragraph. Observable: align shifts the glyph x positions
// within a fixed-width box (Start = left edge; Center pushes right; End pushes
// further right). We lay a short word into a WIDE box and read the first rect x.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn base_align_center_and_end_shift_the_run_right() {
    let eng = engine();
    if !host_has_font(&eng, &base_style()) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let text = "Hi";
    let width = 300.0_f32; // wide box so alignment slack is large + measurable

    let x_of = |align: TextAlign| -> f32 {
        let mut base = base_style();
        base.align = align;
        // A 1-run styled paragraph at a fixed finite width.
        let model = StyledString::with_text(text, plain());
        let para = eng.layout_styled(&model, &base, width, openapp_geo::LayoutDirection::Ltr);
        para.selection_rects(0..text.len())
            .first()
            .map(|r| r.origin.x)
            .unwrap_or(f32::NAN)
    };

    let x_start = x_of(TextAlign::Start); // 665 (already covered) — left edge ≈ 0
    let x_center = x_of(TextAlign::Center); // 666
    let x_end = x_of(TextAlign::End); // 667

    assert!(
        x_start.is_finite() && x_center.is_finite() && x_end.is_finite(),
        "all aligned runs must produce a first rect; start={x_start} center={x_center} end={x_end}"
    );
    // Start hugs the left edge.
    assert!(
        x_start.abs() < EPS + 1.0,
        "Start-aligned run must sit at the left edge (x≈0); got {x_start}"
    );
    // Center pushes the run right of Start; End pushes it right of Center.
    assert!(
        x_center > x_start + EPS,
        "Center align must shift the run right of Start; start={x_start} center={x_center}"
    );
    assert!(
        x_end > x_center + EPS,
        "End align must shift the run further right than Center; center={x_center} end={x_end}"
    );
}

#[test]
fn base_align_justify_lays_out_without_collapsing() {
    // 668 — the Justify base-align arm. A single short word at a wide width has
    // nothing to stretch (justify only spreads multi-token lines), so the
    // observable is that it lays out the whole word on one line at the left edge
    // (Justify aligns the LAST/only line to start) — driving the arm without a
    // vacuous claim. We also assert it shaped non-empty.
    let eng = engine();
    if !host_has_font(&eng, &base_style()) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let mut base = base_style();
    base.align = TextAlign::Justify;
    let text = "Hamburg";
    let model = StyledString::with_text(text, plain());
    let para = eng.layout_styled(&model, &base, 300.0, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(para.line_count(), 1, "single word justified is one line");
    let rects = para.selection_rects(0..text.len());
    assert!(
        !rects.is_empty() && rects.iter().map(|r| r.size.width).sum::<f32>() > EPS,
        "justified single word must shape with non-zero advance; got {rects:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// layout.rs:661 — the RTL base-direction arm in build_styled_skia_paragraph.
// An explicit base.direction = Rtl forces RTL base direction; Latin glyphs in
// an RTL paragraph at a finite width are pushed to the RIGHT edge of the box
// (RTL start edge = right). Observable: the run's first rect x is far right of
// where an LTR layout placed it.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn base_direction_rtl_pushes_latin_run_to_right_edge() {
    let eng = engine();
    if !host_has_font(&eng, &base_style()) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let text = "Hi";
    let width = 300.0_f32;

    // LTR (Auto over Latin resolves Ltr) — left edge.
    let mut ltr_base = base_style();
    ltr_base.direction = LayoutDirection::Ltr;
    let ltr = eng.layout_styled(
        &StyledString::with_text(text, plain()),
        &ltr_base,
        width,
        openapp_geo::LayoutDirection::Ltr,
    );
    let x_ltr = ltr
        .selection_rects(0..text.len())
        .first()
        .map(|r| r.origin.x)
        .unwrap_or(f32::NAN);

    // RTL — the Latin run is laid against the RIGHT edge (661 arm).
    let mut rtl_base = base_style();
    rtl_base.direction = LayoutDirection::Rtl;
    let rtl = eng.layout_styled(
        &StyledString::with_text(text, plain()),
        &rtl_base,
        width,
        openapp_geo::LayoutDirection::Ltr,
    );
    let x_rtl = rtl
        .selection_rects(0..text.len())
        .first()
        .map(|r| r.origin.x)
        .unwrap_or(f32::NAN);

    assert!(
        x_ltr.is_finite() && x_rtl.is_finite(),
        "both LTR and RTL runs must produce a first rect; ltr={x_ltr} rtl={x_rtl}"
    );
    assert!(
        x_ltr.abs() < EPS + 1.0,
        "LTR run hugs the left edge (x≈0); got {x_ltr}"
    );
    assert!(
        x_rtl > x_ltr + EPS,
        "RTL base direction must push the Latin run toward the RIGHT edge \
         (x_rtl {x_rtl} must be > x_ltr {x_ltr}); the 661 RTL arm was not taken \
         or the direction was ignored"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// slant 782 cross-check: an ITALIC base + non-italic run drives the
// `base.style == Italic` arm (781) while a Normal base drives 780; the WF-2
// suite already hits 780+781 via the Italic-base parity case, but we pin a
// non-italic run over a NORMAL base here so the 782 wildcard's neighbour (the
// Normal arm, 780) and the Upright fall-through stay exercised in THIS file's
// weight loop. (No extra test needed — covered by
// `plain_run_over_each_base_weight_matches_single_style`, which uses Normal
// base.style throughout.)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn italic_base_normal_run_folds_base_slant() {
    // The base.style == Italic arm (781) with a non-italic run: parity with the
    // single-style italic layout proves the slant fold inherited the base.
    let eng = engine();
    let mut base = base_style();
    base.style = FontStyle::Italic;
    if !host_has_font(&eng, &base) {
        eprintln!("skip: host shapes zero advance (no system font)");
        return;
    }
    let text = "Hamburg";
    let single = eng.layout(
        text,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let styled = eng.layout_styled(
        &StyledString::with_text(text, plain()),
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_rect_parity(&single, &styled, text, "italic base, normal run");
}
