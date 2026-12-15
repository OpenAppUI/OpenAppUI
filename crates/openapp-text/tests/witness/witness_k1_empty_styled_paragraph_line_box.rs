//! **K1 behavioral witness — an empty styled paragraph lays out at one line
//! box's height.**
//!
//! Contract (`openapp-text/src/paragraph.rs:565`): "an empty-but-shaped
//! paragraph reports one line box's height (Skia keeps a line for the caret),
//! so empty document paragraphs still occupy a row." The single-style path
//! (`TextLayoutEngine::layout` → `build_skia_paragraph`) honours it by calling
//! `push_style` / `add_text` UNCONDITIONALLY — even for `""`.
//!
//! The STYLED path (`TextLayoutEngine::layout_styled` →
//! `build_styled_skia_paragraph`) diverged: `styled_text_items` returns an EMPTY
//! item vector for a `len == 0` model, so the builder received no
//! `push_style` / `add_text` at all and Skia laid out ZERO lines →
//! `height() == 0.0`. User-visible (G52): consecutive Enter presses in
//! RichDocArea look dead — the model splits correctly, but the new empty
//! paragraph is 0-tall, so the on-screen caret never advances and the empty
//! paragraph is un-clickable.
//!
//! # Band-aid immunity
//!
//! Every assertion reads Skia's OWN post-layout geometry (`height()`,
//! `caret_rect(..).size.height`) and TIES the styled empty height to the
//! single-style `layout("", base, width)` height — the metric a correct empty
//! shape must equal. A band-aid that hard-codes some constant height for the
//! empty styled paragraph would fail the parity arms (a & b), which shape the
//! SAME empty at TWO different base font sizes and demand the styled height
//! track the single-style height at EACH — a constant cannot satisfy both.
//! (d) pins that NON-empty styled paragraph heights are UNCHANGED (still equal
//! to the single-style height) — the fix is gated on `items.is_empty()`, so no
//! non-empty paragraph can shift; the consumer's pagination page-count pins
//! depend on this.
//!
//! Consumer acceptance mirrored: `fw_empty_paragraph_occupies_a_line`,
//! `fw_each_enter_moves_the_caret_down_a_line`
//! (CoWriterOA/tests/editing_bugsweep_shipgate.rs).
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken / invert any
//! assertion to pass — green it only by making the empty styled shape carry one
//! base-styled line box (the single-style empty shape).

use openapp_paint::Color;
use openapp_text::{
    BytePos, DocLayoutIndex, RichDocModel, RichStyle, StyledString, StyledTextModel,
    TextLayoutEngine, TextModel, TextStyle,
};

/// Sub-pixel-robust margin (logical px). Line-box heights compared across the
/// styled / single-style paths agree well within this; strict inequalities
/// (empty height > 0, 40px empty taller than 24px empty) clear it comfortably.
const EPS: f32 = 0.5;

/// A core macOS system font (the framework's only target) with real metrics, so
/// the shaped line-box height is deterministic and non-degenerate.
const BASE_FAMILY: &str = "Helvetica Neue";

/// Layout width — generous; an empty paragraph never wraps, so the value is
/// immaterial to the observable, but we pin a concrete finite width to exercise
/// the finite-width min-content path too.
const WIDTH: f32 = 600.0;

fn base_style_at(size: f32) -> TextStyle {
    let mut s = TextStyle::plain(size, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

/// (a) An empty StyledString laid out through the STYLED path must report one
/// line box's height — strictly positive AND byte-parity-equal to the
/// single-style `layout("", base, width)` height — and its caret rect at
/// offset 0 must be that same one line tall.
#[test]
fn empty_styled_paragraph_is_one_line_box_tall_and_matches_single_style() {
    let eng = engine();
    let base = base_style_at(24.0);

    let empty = StyledString::new();
    assert_eq!(
        empty.len(),
        BytePos(0),
        "precondition: the styled model under test is genuinely empty"
    );

    let styled = eng.layout_styled(&empty, &base, WIDTH, openapp_geo::LayoutDirection::Ltr);
    let single = eng.layout("", &base, WIDTH, openapp_geo::LayoutDirection::Ltr);

    let styled_h = styled.height();
    let single_h = single.height();

    // The single-style empty path is the ground truth the contract was written
    // against; it MUST report a positive line box (guards a broken host).
    assert!(
        single_h > EPS,
        "precondition: single-style layout(\"\") must keep one line box \
         (got {single_h}) — the contract paragraph.rs:565 is written against it"
    );

    // The bug: the styled empty paragraph lays out ZERO lines → height 0.0.
    assert!(
        styled_h > EPS,
        "an empty STYLED paragraph must occupy one line box (got {styled_h}); \
         paragraph.rs:565 requires it — Enter in RichDocArea is dead otherwise"
    );

    // Parity: the styled empty height is the SAME one line box the single-style
    // path produces (not merely 'some positive number').
    assert!(
        (styled_h - single_h).abs() < EPS,
        "the empty styled paragraph is ONE line box tall — the same height as \
         single-style layout(\"\") in the same base style (styled {styled_h} vs \
         single {single_h})"
    );

    // The caret at offset 0 spans that full line box (Skia synthesises the
    // empty-paragraph caret from (0,0,0,height)) — a 0-tall caret is the
    // un-clickable / invisible-caret bug.
    let caret = styled.caret_rect(BytePos(0));
    assert!(
        caret.size.height > EPS,
        "the caret in an empty styled paragraph must be one line tall (got \
         {}); a 0-tall caret is invisible and the paragraph un-clickable",
        caret.size.height
    );
    assert!(
        (caret.size.height - styled_h).abs() < 1.0,
        "the empty-paragraph caret spans the whole line box (caret {} vs line \
         box {styled_h})",
        caret.size.height
    );
}

/// (b) Parity arm with a NON-default base style (a larger font size): the styled
/// empty height must STILL equal the single-style empty height at that base, AND
/// track the base metrics (the 40px empty line box is taller than the 24px one).
/// This is what a hard-coded constant height cannot satisfy.
#[test]
fn empty_styled_height_tracks_the_base_style_metrics() {
    let eng = engine();

    let base_24 = base_style_at(24.0);
    let base_40 = base_style_at(40.0);

    let empty = StyledString::new();

    let styled_24 = eng
        .layout_styled(&empty, &base_24, WIDTH, openapp_geo::LayoutDirection::Ltr)
        .height();
    let single_24 = eng
        .layout("", &base_24, WIDTH, openapp_geo::LayoutDirection::Ltr)
        .height();
    let styled_40 = eng
        .layout_styled(&empty, &base_40, WIDTH, openapp_geo::LayoutDirection::Ltr)
        .height();
    let single_40 = eng
        .layout("", &base_40, WIDTH, openapp_geo::LayoutDirection::Ltr)
        .height();

    // Parity at each base size.
    assert!(
        (styled_24 - single_24).abs() < EPS,
        "empty styled == empty single-style at 24px (styled {styled_24} vs \
         single {single_24})"
    );
    assert!(
        (styled_40 - single_40).abs() < EPS,
        "empty styled == empty single-style at 40px (styled {styled_40} vs \
         single {single_40})"
    );

    // Metrics-tracking: a larger base font ⇒ a taller empty line box. A
    // band-aid returning a fixed height for the empty styled paragraph would
    // tie these two, failing here.
    assert!(
        styled_40 > styled_24 + EPS,
        "the empty line box scales with the base font size (40px {styled_40} \
         must exceed 24px {styled_24}) — a hard-coded constant height would tie \
         them"
    );
}

/// (c) DocLayoutIndex-level: an empty paragraph between two non-empty ones
/// occupies a row — it has positive height AND the paragraph after it starts
/// strictly BELOW it (not stacked on top). This is the exact geometry the
/// consumer's `fw_empty_paragraph_occupies_a_line` reads through RichDocArea.
#[test]
fn empty_paragraph_between_two_occupies_a_row_in_doc_layout() {
    // RichDocModel::new() seeds ONE empty paragraph (block 0); append the three
    // we assert on, so the model under test is [seed-empty, Alpha, empty, Bravo].
    let mut m = RichDocModel::new();
    let alpha = m.push_paragraph("Alpha", RichStyle::plain());
    let mid = m.push_paragraph("", RichStyle::plain());
    let bravo = m.push_paragraph("Bravo", RichStyle::plain());

    let base = base_style_at(24.0);
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base, WIDTH);

    // Locate the three by id (the seed-empty block 0 shifts indices).
    let entries = idx.entries();
    let find = |id| {
        entries
            .iter()
            .position(|e| e.id == id)
            .unwrap_or_else(|| panic!("block {id:?} must be laid out"))
    };
    let ia = find(alpha);
    let im = find(mid);
    let ib = find(bravo);

    let alpha_h = entries[ia].height;
    let empty_h = entries[im].height;
    let empty_y = entries[im].y;
    let bravo_y = entries[ib].y;

    assert!(
        alpha_h > EPS,
        "precondition: the non-empty Alpha paragraph occupies a row (got \
         {alpha_h})"
    );

    // The bug: the empty middle paragraph is 0-tall, so Bravo stacks on top of
    // it (bravo_y == empty_y).
    assert!(
        empty_h > EPS,
        "the empty paragraph between Alpha and Bravo occupies a row (got \
         {empty_h}); paragraph.rs:565 requires it"
    );
    assert!(
        (empty_h - alpha_h).abs() < 1.0,
        "and that row is one line box tall — the same as the non-empty Alpha \
         in the same style (empty {empty_h} vs alpha {alpha_h})"
    );
    assert!(
        bravo_y > empty_y + EPS,
        "so the paragraph after the empty one starts strictly BELOW it, not on \
         top of it (empty at y={empty_y}, bravo at y={bravo_y})"
    );
}

/// (d) Regression arm: NON-empty styled paragraph heights are UNCHANGED by the
/// fix. The fix is gated on `items.is_empty()`; a paragraph carrying ANY text
/// never enters that arm, so its shaped height still equals the single-style
/// `layout(text, base, width)` height — down to sub-pixel. The consumer's
/// pagination witnesses pin EXACT page counts, so this parity is load-bearing.
#[test]
fn non_empty_styled_paragraph_height_is_unchanged() {
    let eng = engine();
    let base = base_style_at(24.0);

    // Single-run non-empty.
    let one = StyledString::with_text("Hello world", RichStyle::plain());
    let styled_one = eng
        .layout_styled(&one, &base, WIDTH, openapp_geo::LayoutDirection::Ltr)
        .height();
    let single_one = eng
        .layout(
            "Hello world",
            &base,
            WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        )
        .height();
    assert!(
        (styled_one - single_one).abs() < EPS,
        "a non-empty single-run styled paragraph shapes to the SAME height as \
         single-style layout (styled {styled_one} vs single {single_one}) — the \
         empty-path fix must not perturb it"
    );

    // Multi-run non-empty (mixed styles) still lays out at one line box (single
    // physical line, no wrap at this width) — the styled path's own height, NOT
    // touched by the is_empty() arm.
    let mut multi = StyledString::with_text("AAAAAAAA", RichStyle::plain());
    multi.set_style(BytePos(4)..BytePos(8), RichStyle::default().with_bold(true));
    let styled_multi = eng
        .layout_styled(&multi, &base, WIDTH, openapp_geo::LayoutDirection::Ltr)
        .height();
    let single_line = eng
        .layout("AAAAAAAA", &base, WIDTH, openapp_geo::LayoutDirection::Ltr)
        .height();
    assert!(
        (styled_multi - single_line).abs() < EPS,
        "a multi-run one-line styled paragraph keeps one line box's height \
         (styled {styled_multi} vs one-line reference {single_line}) — unchanged \
         by the empty-path fix"
    );
    // And it is materially taller than the empty line box would be? No — one
    // line box is one line box; assert it equals the empty height too, proving
    // the fix produces EXACTLY one line (not two) for the empty case.
    let empty_h = eng
        .layout_styled(
            &StyledString::new(),
            &base,
            WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        )
        .height();
    assert!(
        (styled_multi - empty_h).abs() < 1.0,
        "the fixed empty paragraph is exactly ONE line box — the same height as \
         a single-line non-empty paragraph (empty {empty_h} vs one-line \
         {styled_multi}), never two"
    );
}
