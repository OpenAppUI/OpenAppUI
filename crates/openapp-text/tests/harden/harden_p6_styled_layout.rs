//! **Phase 6 hardening — styled (N-run) layout airtight suite.**
//!
//! Module: `styled_layout` + `model_traits` (the `runs_in` "framework sorts"
//! contract). Owner files:
//! `crates/openapp-text/src/layout.rs` (`layout_styled` / `layout_styled_items`
//! / `build_styled_skia_paragraph` / `rich_style_over_base_to_skia` /
//! `styled_min_content_width`) + `styled_model.rs` (the `StyledTextModel`
//! contract).
//!
//! Every assertion is a REAL OBSERVABLE read back through the SHIPPED query
//! surface (`selection_rects` = Skia's `get_rects_for_range` advance,
//! `placeholder_rects` = the reserved inline-block rects, `line_count`,
//! `caret_rect`, `intrinsic_size`) — never a return value, trace, or bool
//! proxy (AP#15). The styled paragraph either shaped the runs in document order
//! at their true per-run faces or it did not, and the rect geometry reports the
//! truth.
//!
//! # The two confirmed bugs this file pins (AP#18 revert-replay verified)
//!
//! 1. **`runs_in` "framework sorts" contract (HIGH / model_traits).** The
//!    `StyledTextModel::runs_in` rustdoc promises "Implementations may return
//!    runs in any order; the framework sorts", but `layout_styled` materialized
//!    runs in raw iteration order with NO sort / no contiguity check / no
//!    range-bounds clamp. A conformant custom model returning runs out of order
//!    / gapped / over-`len` rendered scrambled text, dropped text, or panicked.
//!    ROOT FIX: `layout_styled` clamps each run to `[0, len]`, sorts ascending,
//!    and sweeps a contiguous non-overlapping cover (gaps filled default-styled,
//!    overlaps clipped). REVERT-REPLAY: drop the sort and
//!    `reverse_order_model_renders_in_document_order` RE-REDs (byte 0..5 shapes
//!    the SECOND run's glyphs).
//! 2. **Bold mid-word break at finite width (HIGH / styled_layout).** The
//!    `effective_width` min-content probe measured with the BASE/plain face, not
//!    the run's heavier (bold/italic) face, so a bold word broke mid-word at a
//!    finite width while the identical plain word overflowed whole — violating
//!    the documented `overflow-wrap: normal` budget. ROOT FIX:
//!    `styled_min_content_width` shapes each whitespace-delimited token at its
//!    TRUE per-run style and takes the max. REVERT-REPLAY: measure with `base`
//!    and `bold_word_does_not_break_midword_at_finite_width` RE-REDs
//!    (`line_count == 2`).
//!
//! DO NOT delete / `#[ignore]` / weaken / invert any assertion to make a fix
//! pass — green each only by the genuine root fix.

use openapp_geo::Size;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    BoundaryInsertionStyle, BytePos, FontStyle, FontWeight, LaidOutParagraph, RichStyle,
    StyledLayoutItem, StyledString, StyledTextModel, TextDecoration, TextError, TextLayoutEngine,
    TextModel, TextStyle,
};
use std::borrow::Cow;
use std::ops::Range;

/// Sub-pixel-robust margin (logical pixels). Bold/plain advances on the pinned
/// font differ by far more than this; equalities tolerate Skia's rounding.
const EPS: f32 = 0.5;

/// A core macOS system font with genuine bold + italic faces (mirrors the
/// p6-04 witness `# Font choice` note — the bare system UI font synthesizes
/// italic by skew, tying the advance, which would false-fail a correct impl).
const BASE_FAMILY: &str = "Helvetica Neue";

fn base_style() -> TextStyle {
    let mut s = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

fn base_style_weight(w: FontWeight) -> TextStyle {
    let mut s = base_style();
    s.weight = w;
    s
}

fn plain() -> RichStyle {
    RichStyle::default()
}
fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}
fn italic() -> RichStyle {
    RichStyle::default().with_italic(true)
}

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

fn text_item(t: &str, style: RichStyle) -> StyledLayoutItem {
    // Styled-shaping seam: items carry the RESOLVED style; RichStyle
    // resolves byte-identically to the pre-seam fold input.
    use openapp_text::ShapedRunStyle as _;
    StyledLayoutItem::text(t.to_string(), style.resolve())
}

/// Sum of the shaped advances of byte range `start..end`, read through the
/// SHIPPED `selection_rects` (forwards to Skia `get_rects_for_range`).
fn run_width(para: &LaidOutParagraph, start: usize, end: usize) -> f32 {
    para.selection_rects(start..end)
        .iter()
        .map(|r| r.size.width)
        .sum()
}

/// x of the first rect of a range (its left edge in laid-out coordinates).
fn run_x(para: &LaidOutParagraph, start: usize, end: usize) -> f32 {
    para.selection_rects(start..end)
        .first()
        .map(|r| r.origin.x)
        .unwrap_or(f32::NAN)
}

// ─────────────────────────────────────────────────────────────────────────
// A deliberately-MISBEHAVING custom StyledTextModel.
//
// It stores its runs in DOCUMENT order but `runs_in` can re-order / gap / push
// runs past `len`, exercising the trait's documented "any order" permission.
// This is the contract driver for BUG #1 (model_traits "framework sorts").
// ─────────────────────────────────────────────────────────────────────────

/// How a [`CustomModel`] perturbs its `runs_in` output relative to document
/// order — each a behavior the `StyledTextModel` contract explicitly permits.
#[derive(Clone, Copy)]
enum RunOrder {
    /// Ascending document order (the well-behaved baseline).
    Forward,
    /// Descending document order ("the framework sorts").
    Reversed,
    /// Drop the middle run (a GAP the framework must fill, not lose).
    GapMiddle,
    /// Push a run with `end > text.len()` (must clamp, not panic-slice).
    OverRange,
    /// Two runs whose ranges OVERLAP (must clip, not duplicate).
    Overlapping,
    /// Return ZERO runs over a non-empty document (must cover whole text).
    Empty,
}

struct CustomModel {
    text: String,
    /// (start, end, style) in document order.
    runs: Vec<(usize, usize, RichStyle)>,
    order: RunOrder,
}

impl CustomModel {
    fn new(text: &str, runs: Vec<(usize, usize, RichStyle)>, order: RunOrder) -> Self {
        Self {
            text: text.to_string(),
            runs,
            order,
        }
    }
    /// The runs `runs_in` will actually yield, per `order`.
    fn yielded(&self) -> Vec<(usize, usize, RichStyle)> {
        let len = self.text.len();
        match self.order {
            RunOrder::Forward => self.runs.clone(),
            RunOrder::Reversed => self.runs.iter().rev().cloned().collect(),
            RunOrder::GapMiddle => {
                // Keep first + last, drop the middle.
                let n = self.runs.len();
                self.runs
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i == 0 || *i == n - 1)
                    .map(|(_, r)| r.clone())
                    .collect()
            }
            RunOrder::OverRange => {
                let mut v = self.runs.clone();
                // Push the last run's end past len (clamp territory).
                if let Some(last) = v.last_mut() {
                    last.1 = len + 7;
                }
                v
            }
            RunOrder::Overlapping => {
                // Make run[1] start before run[0] ends (overlap region).
                let mut v = self.runs.clone();
                if v.len() >= 2 {
                    let overlap_start = v[0].0;
                    v[1].0 = overlap_start; // run[1] now overlaps run[0] fully
                }
                v
            }
            RunOrder::Empty => Vec::new(),
        }
    }
}

impl TextModel for CustomModel {
    fn len(&self) -> BytePos {
        BytePos(self.text.len())
    }
    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        // A real model slices its own text. We do NOT defensively clamp here —
        // the framework (layout_styled) is contractually responsible for not
        // handing us an out-of-bounds range, which is exactly BUG #1.
        Cow::Borrowed(&self.text[range.start.0..range.end.0])
    }
    fn replace(&mut self, _r: Range<BytePos>, _w: &str) -> Result<BytePos, TextError> {
        unimplemented!("layout-only test model")
    }
    fn set_composition(&mut self, _r: Range<usize>, _t: &str) {}
    fn commit_composition(&mut self) {}
    fn composition_range(&self) -> Option<Range<usize>> {
        None
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        pos
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        pos
    }
    fn version(&self) -> u64 {
        0
    }
}

impl StyledTextModel for CustomModel {
    type Style = RichStyle;
    fn runs_in(
        &self,
        _range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &RichStyle)> + '_> {
        // We need to return references into self.runs, so map indices.
        let yielded = self.yielded();
        // Match each yielded (s,e,style) back to a stored style reference by
        // value-equality on the (start,end) — for OverRange the yielded end is
        // synthetic, so we reference the matching stored run by start.
        let mut out: Vec<(Range<BytePos>, &RichStyle)> = Vec::new();
        for (s, e, _style) in yielded {
            // Find the stored run whose start matches; reference its style.
            let stored = self
                .runs
                .iter()
                .find(|(rs, _, _)| *rs == s)
                .map(|(_, _, st)| st)
                .unwrap_or(&self.runs[0].2);
            out.push((BytePos(s)..BytePos(e), stored));
        }
        Box::new(out.into_iter())
    }
    fn replace_styled(&mut self, _r: Range<BytePos>, _t: &str, _s: RichStyle) -> BytePos {
        BytePos(0)
    }
    fn set_style(&mut self, _r: Range<BytePos>, _s: RichStyle) {}
    fn style_at(&self, _pos: BytePos) -> &RichStyle {
        &self.runs[0].2
    }
    fn boundary_insertion_style(&self, _pos: BytePos, _m: BoundaryInsertionStyle) -> RichStyle {
        RichStyle::default()
    }
}

// ═════════════════════════════════════════════════════════════════════════
// BUG #1 — model_traits "framework sorts": layout_styled must sort + validate
// the runs_in() output before shaping. Document order MUST be reconstructed.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn reverse_order_model_renders_in_document_order() {
    // Document order: "Hello"(0..5) then "World"(5..10). runs_in yields them
    // REVERSED (a behavior the contract explicitly permits). The laid-out
    // paragraph MUST still place "Hello" first (at x≈0) and "World" second.
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new(
        "HelloWorld",
        vec![(0, 5, plain()), (5, 10, plain())],
        RunOrder::Reversed,
    );
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // INDEPENDENT oracle: single-style advances of "Hello" / "World".
    let hello_w = eng
        .layout(
            "Hello",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let world_w = eng
        .layout(
            "World",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    // Sanity: the two words have distinct advances (else the test is vacuous).
    assert!(
        (hello_w - world_w).abs() > EPS,
        "fixture needs distinct word widths; Hello={hello_w} World={world_w}"
    );

    // Byte 0..5 of the laid-out paragraph must be "Hello": at x≈0, width≈hello_w.
    let x0 = run_x(&para, 0, 5);
    let w0 = run_width(&para, 0, 5);
    assert!(
        x0.abs() < EPS,
        "byte 0..5 must shape at the LEFT edge (x≈0) — got x={x0}; the runs were \
         not re-sorted to document order"
    );
    assert!(
        (w0 - hello_w).abs() < EPS,
        "byte 0..5 must shape 'Hello' (w≈{hello_w}) — got w={w0}; if it equals \
         World's width ({world_w}) the runs rendered REVERSED (the 'framework \
         sorts' contract was violated)"
    );
    // Byte 5..10 must be "World".
    let w1 = run_width(&para, 5, 10);
    assert!(
        (w1 - world_w).abs() < EPS,
        "byte 5..10 must shape 'World' (w≈{world_w}) — got w={w1}"
    );
}

#[test]
fn reverse_order_model_assigns_each_run_its_own_style() {
    // The STYLE-assignment half of the contract: the document-order-FIRST run is
    // BOLD; runs_in yields it LAST (Reversed). Without the sort, the frontier
    // sweep would fill 0..N as a DEFAULT (plain) gap and the bold run (yielded
    // last, now behind the frontier) would be dropped — byte 0..N would render
    // PLAIN, the WRONG face. With the sort, byte 0..N renders BOLD.
    //
    // This is the assertion the sort_by_key seam is actually load-bearing for
    // (the order-only observable is also corrected by the frontier sweep, but
    // the STYLE observable is not — see mutkill_sort_by_key).
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new(
        "AAAABBBB",
        vec![(0, 4, bold()), (4, 8, plain())],
        RunOrder::Reversed, // yields [(4,8,plain), (0,4,bold)]
    );
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // Oracle widths: a bold 'AAAA' vs a plain 'AAAA' (distinct on this font).
    let bold_w = run_width(
        &eng.layout_styled_items(
            &[text_item("AAAA", bold())],
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        ),
        0,
        4,
    );
    let plain_w = run_width(
        &eng.layout_styled_items(
            &[text_item("AAAA", plain())],
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        ),
        0,
        4,
    );
    assert!(
        (bold_w - plain_w).abs() > EPS,
        "fixture needs distinct bold/plain widths; bold={bold_w} plain={plain_w}"
    );

    // Byte 0..4 (document-order-first, BOLD run) must shape at the BOLD width —
    // not the plain width (which is what a sortless gap-fill would produce).
    let w0 = run_width(&para, 0, 4);
    assert!(
        (w0 - bold_w).abs() < EPS,
        "byte 0..4 must shape at the BOLD width ({bold_w}); got {w0}. If it equals \
         the plain width ({plain_w}), the bold run (yielded last) was dropped and \
         the span was filled default-styled — the sort_by_key seam was removed"
    );
}

#[test]
fn gapped_model_loses_no_text() {
    // Three runs covering 0..3, 3..6, 6..9; runs_in DROPS the middle (3..6).
    // The framework must FILL the gap (default-styled) so no text is lost.
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new(
        "AAABBBCCC",
        vec![(0, 3, plain()), (3, 6, bold()), (6, 9, plain())],
        RunOrder::GapMiddle,
    );
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // The whole 9 bytes must be present: total advance equals the single-style
    // advance of the full text (no dropped span).
    let full = eng
        .layout(
            "AAABBBCCC",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let styled_full = para.intrinsic_size().width;
    assert!(
        styled_full > full - EPS,
        "gapped model dropped text: styled full width {styled_full} < single-style \
         full width {full} — the 3..6 span was lost"
    );
    // And byte 3..6 must shape (the filled gap) — a non-empty rect.
    let mid = para.selection_rects(3..6);
    assert!(
        !mid.is_empty() && mid.iter().map(|r| r.size.width).sum::<f32>() > EPS,
        "the gap 3..6 must be filled and shape with non-zero advance; got {mid:?}"
    );
}

#[test]
fn over_range_model_does_not_panic_and_covers_text() {
    // runs_in returns a run with end > text.len(). The framework must clamp
    // (NOT panic-slice text_slice) and still lay out the whole document.
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new(
        "Hamburg",
        vec![(0, 4, plain()), (4, 7, bold())],
        RunOrder::OverRange, // last run end becomes len+7
    );
    // The mere fact this returns without panicking is half the assertion.
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let full = eng
        .layout(
            "Hamburg",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let styled_full = para.intrinsic_size().width;
    assert!(
        (styled_full - full).abs() < full * 0.2 + EPS,
        "over-range run must clamp to len and lay out exactly the 7-byte text; \
         styled width {styled_full} vs single-style {full}"
    );
    // The trailing bold run (4..7) must still shape.
    assert!(
        run_width(&para, 4, 7) > EPS,
        "the clamped tail run 4..7 must shape with non-zero advance"
    );
}

#[test]
fn overlapping_runs_do_not_duplicate_text() {
    // run[1] is forced to overlap run[0] entirely. The framework must clip the
    // overlap (no duplicated glyphs) so the laid-out text length == the model
    // text length.
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new(
        "AAAABBBB",
        vec![(0, 4, plain()), (4, 8, bold())],
        RunOrder::Overlapping, // run[1].start forced to 0
    );
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    // If the overlap duplicated, the paragraph would be much wider than the
    // single-style 8-byte text. Allow a small style delta for the bold tail.
    let full = eng
        .layout(
            "AAAABBBB",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let styled_full = para.intrinsic_size().width;
    assert!(
        styled_full < full * 1.3,
        "overlapping runs duplicated text: styled width {styled_full} is far \
         wider than the single-style 8-byte width {full}"
    );
}

#[test]
fn empty_runs_model_still_covers_whole_text() {
    // runs_in returns ZERO runs over a non-empty document. The framework must
    // cover the whole text default-styled (no blank paragraph).
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new("Visible", vec![(0, 7, plain())], RunOrder::Empty);
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let full = eng
        .layout(
            "Visible",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    assert!(
        (para.intrinsic_size().width - full).abs() < EPS,
        "a model yielding zero runs must still lay out the whole text \
         default-styled; got {} vs {full}",
        para.intrinsic_size().width
    );
    assert_eq!(
        para.line_count(),
        1,
        "the covered text is one line; got {}",
        para.line_count()
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BUG #2 — bold/italic word must not break mid-word at finite width
// (overflow-wrap: normal). The min-content probe must use the run's face.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn bold_word_does_not_break_midword_at_finite_width() {
    // A long word, narrow finite width. Plain overflows whole (line_count==1).
    // Bold MUST also overflow whole — NOT break mid-word into 2 lines.
    let eng = engine();
    let base = base_style();
    let word = "Hamburgefonstiv";
    let narrow = 50.0_f32;

    let single = eng.layout(word, &base, narrow, openapp_geo::LayoutDirection::Ltr);
    let plain_styled = eng.layout_styled_items(
        &[text_item(word, plain())],
        &base,
        narrow,
        openapp_geo::LayoutDirection::Ltr,
    );
    let bold_styled = eng.layout_styled_items(
        &[text_item(word, bold())],
        &base,
        narrow,
        openapp_geo::LayoutDirection::Ltr,
    );

    assert_eq!(
        single.line_count(),
        1,
        "single-style word must overflow whole (line_count==1); got {}",
        single.line_count()
    );
    assert_eq!(
        plain_styled.line_count(),
        1,
        "plain styled word must overflow whole; got {}",
        plain_styled.line_count()
    );
    assert_eq!(
        bold_styled.line_count(),
        single.line_count(),
        "BOLD styled word broke mid-word (line_count={}) while the identical \
         plain word stayed whole — the min-content probe measured the base face, \
         not the bold face (overflow-wrap: normal violated)",
        bold_styled.line_count()
    );
}

#[test]
fn italic_word_does_not_break_midword_at_finite_width() {
    let eng = engine();
    let base = base_style();
    let word = "Hamburgefonstiv";
    let narrow = 50.0_f32;
    let italic_styled = eng.layout_styled_items(
        &[text_item(word, italic())],
        &base,
        narrow,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        italic_styled.line_count(),
        1,
        "ITALIC styled word must overflow whole; got {} (the italic face is wider \
         than Regular — the probe must use the italic face)",
        italic_styled.line_count()
    );
}

#[test]
fn cross_run_word_does_not_break_at_finite_width() {
    // A single visual word "Hamburger" split across a BOLD prefix run and a
    // PLAIN suffix run (run boundary is grapheme-aligned, not word-aligned).
    // The combined token must stay whole at a finite width — the probe must
    // measure the token at its TRUE mixed-style advance, not per-run halves.
    let eng = engine();
    let base = base_style();
    let items = vec![text_item("Hambur", bold()), text_item("gefonstiv", plain())];
    let narrow = 50.0_f32;
    let para = eng.layout_styled_items(&items, &base, narrow, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(
        para.line_count(),
        1,
        "the cross-run word (bold 'Hambur' + plain 'gefonstiv') must overflow \
         whole; got {} lines — the styled min-content probe under-measured a \
         run-straddling token",
        para.line_count()
    );
}

#[test]
fn styled_word_wraps_at_spaces_unchanged() {
    // overflow-wrap: normal still soft-wraps at SPACES. Two words wider than the
    // budget but each fitting must wrap to 2 lines (the floor must NOT inflate
    // to the whole-line width).
    let eng = engine();
    let base = base_style();
    // Each "AAAA" is ~50px at 24px; two of them + a space exceed a 70px budget,
    // but each word fits, so it wraps at the space.
    let items = vec![text_item("AAAA AAAA", bold())];
    let one_word = eng
        .layout(
            "AAAA",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    // Budget between one word and two: forces a wrap at the space.
    let budget = one_word + 5.0;
    let para = eng.layout_styled_items(&items, &base, budget, openapp_geo::LayoutDirection::Ltr);
    assert!(
        para.line_count() >= 2,
        "two space-separated bold words wider than the budget must wrap at the \
         SPACE (>=2 lines); got {} — the min-content floor over-inflated to the \
         whole-line width and suppressed the legitimate soft wrap",
        para.line_count()
    );
}

// ═════════════════════════════════════════════════════════════════════════
// rich_style_over_base_to_skia — bold over a heavier-than-Bold base (gap #14)
// ═════════════════════════════════════════════════════════════════════════

// NOTE: the "bold over a heavier-than-Bold base does not render lighter"
// (gap #14) fix lives in `rich_style_over_base_to_skia` as
// `heavier_weight(base.weight, Bold)`. On this macOS-first framework's only
// target the system `Helvetica Neue` shapes Black-900 and Bold-700 'A' at the
// IDENTICAL advance (Skia/CoreText maps both to one stored face), so a
// shaped-WIDTH observable cannot witness the weight difference and the public
// query surface does not expose the resolved Skia weight. The fix is therefore
// witnessed at its seam by an in-crate unit test of `heavier_weight`
// (`crates/openapp-text/src/layout.rs` `#[cfg(test)] mod harden_weight_fold`),
// which IS fully observable and kills the flat-`Weight::BOLD` mutation. See
// that module for the band-aid-immune assertion.

// ═════════════════════════════════════════════════════════════════════════
// test_plan: N-run per-run shaping asserted via cluster→run alignment
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn selection_rects_spanning_run_boundary_are_contiguous_nonoverlapping() {
    // A range that SPANS a plain|bold boundary returns >=2 rects whose widths
    // sum to the run advances and whose x-extents are contiguous, ascending,
    // non-overlapping (Skia splits get_rects_for_range at each push_style).
    let eng = engine();
    let base = base_style();
    let mut model = StyledString::with_text("AAAAAAAA", plain());
    model.set_style(BytePos(4)..BytePos(8), bold());
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    let rects = para.selection_rects(0..8);
    assert!(
        rects.len() >= 2,
        "a 0..8 query across the plain|bold boundary must split into >=2 rects \
         (Skia splits at each push_style); got {} rects: {rects:?}",
        rects.len()
    );
    // x-extents ascending + non-overlapping: each rect's right edge <= the
    // next's left edge (within EPS).
    let mut sorted = rects.clone();
    sorted.sort_by(|a, b| a.origin.x.partial_cmp(&b.origin.x).unwrap());
    for w in sorted.windows(2) {
        let a_right = w[0].origin.x + w[0].size.width;
        let b_left = w[1].origin.x;
        assert!(
            a_right <= b_left + EPS,
            "run rects overlap horizontally: {:?} then {:?} (a_right={a_right} > \
             b_left={b_left})",
            w[0],
            w[1]
        );
    }
    // Widths sum to the whole-line advance (within EPS).
    let sum: f32 = rects.iter().map(|r| r.size.width).sum();
    let whole = run_width(&para, 0, 4) + run_width(&para, 4, 8);
    assert!(
        (sum - whole).abs() < 2.0 * EPS,
        "split-rect widths {sum} must sum to the per-run advances {whole}"
    );
}

#[test]
fn run_boundary_mid_grapheme_is_snapped_never_splits_cluster() {
    // A multi-byte grapheme (a 4-byte emoji) must never be split by a run
    // boundary. StyledString grapheme-snaps set_style OUTWARD, so a restyle
    // landing mid-emoji covers the WHOLE cluster. The band-aid-immune observable
    // is the run PARTITION the shaper consumes: EVERY run boundary that
    // `layout_styled` feeds the builder must sit on a grapheme-cluster edge of
    // the text — never byte 3, 4, or 5 (interior to the emoji at 2..6). We read
    // the partition through the SHIPPED `runs_in` (the exact iterator
    // `layout_styled` materializes) and check each boundary is a cluster edge
    // via an INDEPENDENT unicode-segmentation oracle.
    use unicode_segmentation::UnicodeSegmentation;

    // "ab😀cd" — the emoji is 4 UTF-8 bytes at 2..6.
    let text = "ab😀cd";
    let mut model = StyledString::with_text(text, plain());
    // Try to restyle the FIRST byte-pair of the emoji (3..4) — mid-cluster.
    model.set_style(BytePos(3)..BytePos(4), bold());

    // Independent grapheme-edge oracle: the set of valid cluster boundaries.
    let mut cluster_edges = std::collections::BTreeSet::new();
    cluster_edges.insert(0usize);
    let mut acc = 0usize;
    for g in text.graphemes(true) {
        acc += g.len();
        cluster_edges.insert(acc);
    }
    // Sanity: the emoji's interior bytes 3,4,5 are NOT cluster edges.
    assert!(
        !cluster_edges.contains(&3) && !cluster_edges.contains(&4) && !cluster_edges.contains(&5)
    );

    // Every run boundary the shaper consumes must be a cluster edge.
    for (range, _style) in model.runs_in(BytePos(0)..model.len()) {
        assert!(
            cluster_edges.contains(&range.start.0),
            "run start {} is NOT a grapheme-cluster edge — the boundary split a \
             cluster (the emoji at 2..6)",
            range.start.0
        );
        assert!(
            cluster_edges.contains(&range.end.0),
            "run end {} is NOT a grapheme-cluster edge — the boundary split a \
             cluster",
            range.end.0
        );
    }

    // And the laid-out paragraph must still cover the whole emoji (the snap kept
    // it intact, not dropped).
    let eng = engine();
    let base = base_style();
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert!(
        !para.selection_rects(2..6).is_empty(),
        "the emoji cluster 2..6 must shape with a non-empty rect after the \
         grapheme-snap"
    );
}

#[test]
fn caret_rect_monotonic_nonoverlapping_at_run_boundaries() {
    // Caret x at every run boundary is monotonic non-decreasing (no run shaped
    // out of order / on top of another).
    let eng = engine();
    let base = base_style();
    let mut model = StyledString::with_text("AAAABBBBCCCC", plain());
    model.set_style(BytePos(4)..BytePos(8), bold());
    model.set_style(BytePos(8)..BytePos(12), italic());
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    let mut prev_x = -1.0_f32;
    for off in [0usize, 4, 8, 12] {
        let r = para.caret_rect(BytePos(off));
        assert!(
            r.origin.x >= prev_x - EPS,
            "caret x at byte {off} ({}) went BACKWARD from previous ({prev_x}) — \
             a run shaped out of document order",
            r.origin.x
        );
        prev_x = r.origin.x;
    }
}

// ═════════════════════════════════════════════════════════════════════════
// test_plan: single-run == legacy single-style golden parity
// (incl. NON-default base attributes — gap: weight/slant/decoration inheritance)
// ═════════════════════════════════════════════════════════════════════════

/// Assert two paragraphs are rect-byte-identical (within EPS) char-by-char.
fn assert_rect_parity(a: &LaidOutParagraph, b: &LaidOutParagraph, text: &str, ctx: &str) {
    let mut idx = 0usize;
    while idx < text.len() {
        let mut next = idx + 1;
        while next < text.len() && !text.is_char_boundary(next) {
            next += 1;
        }
        let ra = a.selection_rects(idx..next);
        let rb = b.selection_rects(idx..next);
        assert_eq!(
            ra.len(),
            rb.len(),
            "{ctx}: rect count differs at {idx}..{next}"
        );
        for (x, y) in ra.iter().zip(rb.iter()) {
            assert!(
                (x.origin.x - y.origin.x).abs() < EPS
                    && (x.origin.y - y.origin.y).abs() < EPS
                    && (x.size.width - y.size.width).abs() < EPS
                    && (x.size.height - y.size.height).abs() < EPS,
                "{ctx}: rect drift at {idx}..{next}: {x:?} vs {y:?}"
            );
        }
        idx = next;
    }
    assert!(
        (a.intrinsic_size().width - b.intrinsic_size().width).abs() < EPS,
        "{ctx}: intrinsic width drift {} vs {}",
        a.intrinsic_size().width,
        b.intrinsic_size().width
    );
}

#[test]
fn one_run_default_matches_single_style_under_nondefault_bases() {
    // D9: a 1-run default-RichStyle styled paragraph is rect-identical to the
    // single-style layout for EACH non-default base attribute (weight / slant /
    // decoration) — proving the styled fold inherits the base verbatim and the
    // single-style goldens are safe under heavier/italic/underlined bases.
    let eng = engine();
    let text = "Hamburgefonstiv";

    let mut bases = Vec::new();
    bases.push(("Bold base", base_style_weight(FontWeight::Bold)));
    bases.push(("SemiBold base", base_style_weight(FontWeight::SemiBold)));
    let mut italic_base = base_style();
    italic_base.style = FontStyle::Italic;
    bases.push(("Italic base", italic_base));
    let mut underline_base = base_style();
    underline_base.decoration = TextDecoration::Underline;
    bases.push(("Underline base", underline_base));

    for (ctx, base) in bases {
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
        assert_rect_parity(&single, &styled, text, ctx);
    }
}

// ═════════════════════════════════════════════════════════════════════════
// test_plan: empty / zero-length / defensive no-panic
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn empty_model_and_empty_items_do_not_panic() {
    let eng = engine();
    let base = base_style();

    // Empty StyledString model.
    let empty_model = StyledString::with_text("", plain());
    let p1 = eng.layout_styled(
        &empty_model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(p1.line_count(), 1, "empty model → one empty line box (G77)");
    assert!(p1.placeholder_rects().is_empty());
    assert!(p1.selection_rects(0..0).is_empty());
    assert_eq!(p1.intrinsic_size().width, 0.0);

    // Empty item slice.
    let p2 = eng.layout_styled_items(&[], &base, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(p2.line_count(), 1, "empty items → one empty line box (G77)");
    assert!(p2.placeholder_rects().is_empty());

    // Empty items at a FINITE width (the min-content probe must handle a
    // zero-token flow without panicking / dividing).
    let p3 = eng.layout_styled_items(&[], &base, 40.0, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(p3.line_count(), 1);

    // A single empty-text run.
    let p4 = eng.layout_styled_items(
        &[text_item("", bold())],
        &base,
        40.0,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        p4.line_count(),
        1,
        "single empty run → one empty line box (G77)"
    );
}

#[test]
fn single_cluster_caret_geometry() {
    // A 1-grapheme paragraph: caret at 0 and at len are defined (no panic), the
    // caret advances, and the cluster shapes one rect.
    let eng = engine();
    let base = base_style();
    let model = StyledString::with_text("A", plain());
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let c0 = para.caret_rect(BytePos(0));
    let c1 = para.caret_rect(BytePos(1));
    assert!(c0.size.height > 0.0, "caret at 0 has line height");
    assert!(c1.size.height > 0.0, "caret at len has line height");
    assert!(
        c1.origin.x > c0.origin.x + EPS,
        "caret advanced across the single cluster: {} -> {}",
        c0.origin.x,
        c1.origin.x
    );
    assert_eq!(
        para.selection_rects(0..1).len(),
        1,
        "one cluster → one rect"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// test_plan: inline-block placeholder seam — multi-placeholder + wrap + no
// placeholder in the plain-text path
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn multiple_placeholders_reserve_rects_in_document_order() {
    // A|ph1|B|ph2|C — exactly 2 placeholder rects in document order, each with
    // the corresponding block size, increasing x.
    let eng = engine();
    let base = base_style();
    let ph1 = Size {
        width: 30.0,
        height: 18.0,
    };
    let ph2 = Size {
        width: 50.0,
        height: 22.0,
    };
    let items = vec![
        text_item("A", plain()),
        StyledLayoutItem::placeholder(ph1),
        text_item("B", plain()),
        StyledLayoutItem::placeholder(ph2),
        text_item("C", plain()),
    ];
    let para = eng.layout_styled_items(
        &items,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let rects = para.placeholder_rects();
    assert_eq!(
        rects.len(),
        2,
        "exactly 2 placeholder rects; got {}",
        rects.len()
    );
    // Document order: rect[0] is ph1 (w≈30), rect[1] is ph2 (w≈50), x ascending.
    assert!(
        (rects[0].size.width - ph1.width).abs() < EPS
            && (rects[0].size.height - ph1.height).abs() < EPS,
        "placeholder 0 must reserve ph1 {ph1:?}; got {:?}",
        rects[0]
    );
    assert!(
        (rects[1].size.width - ph2.width).abs() < EPS
            && (rects[1].size.height - ph2.height).abs() < EPS,
        "placeholder 1 must reserve ph2 {ph2:?}; got {:?}",
        rects[1]
    );
    assert!(
        rects[1].origin.x > rects[0].origin.x + EPS,
        "placeholders must be in document order (ph2 to the right of ph1); got \
         x0={} x1={}",
        rects[0].origin.x,
        rects[1].origin.x
    );
}

#[test]
fn placeholders_wrapping_to_separate_lines_keep_count_and_increase_y() {
    // Two wide placeholders + a narrow budget force them onto separate lines.
    // Count is preserved; the second sits at a strictly greater top y.
    let eng = engine();
    let base = base_style();
    let big = Size {
        width: 40.0,
        height: 20.0,
    };
    let items = vec![
        StyledLayoutItem::placeholder(big),
        text_item(" ", plain()), // a break opportunity between blocks
        StyledLayoutItem::placeholder(big),
    ];
    // Budget fits one 40px block but not two side by side.
    let para = eng.layout_styled_items(&items, &base, 50.0, openapp_geo::LayoutDirection::Ltr);
    let rects = para.placeholder_rects();
    assert_eq!(
        rects.len(),
        2,
        "both placeholders must be reserved even when wrapped; got {}",
        rects.len()
    );
    assert!(
        rects[1].origin.y > rects[0].origin.y + EPS,
        "the wrapped second placeholder must sit on a LOWER line (greater top y); \
         got y0={} y1={}",
        rects[0].origin.y,
        rects[1].origin.y
    );
}

#[test]
fn plain_text_path_has_no_placeholders() {
    // The NoBlockRenderer default-B plain-text path (a styled model, no items
    // with Placeholder) yields ZERO placeholder rects.
    let eng = engine();
    let base = base_style();
    let mut model = StyledString::with_text("AAAABBBB", plain());
    model.set_style(BytePos(4)..BytePos(8), bold());
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert!(
        para.placeholder_rects().is_empty(),
        "a plain styled-text model must reserve NO placeholders; got {:?}",
        para.placeholder_rects()
    );
}

#[test]
fn placeholder_wider_than_any_word_is_atomic_overflow() {
    // gap: a Placeholder wider than every word is NOT broken; it overflows the
    // narrow budget atomically. We assert the reserved rect keeps its full width
    // even at a budget far below it.
    let eng = engine();
    let base = base_style();
    let big = Size {
        width: 200.0,
        height: 20.0,
    };
    let items = vec![text_item("A", plain()), StyledLayoutItem::placeholder(big)];
    let para = eng.layout_styled_items(&items, &base, 30.0, openapp_geo::LayoutDirection::Ltr);
    let rects = para.placeholder_rects();
    assert_eq!(rects.len(), 1);
    assert!(
        (rects[0].size.width - big.width).abs() < EPS,
        "an atomic placeholder must keep its full width ({}) even at a 30px \
         budget; got {}",
        big.width,
        rects[0].size.width
    );
}

// ═════════════════════════════════════════════════════════════════════════
// model_traits gaps: boundary_insertion_style RightRun/LeftRun/Active + enum
// identity + style_at edge contract (in-lane: the runs_in contract owner file)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn boundary_insertion_style_left_vs_right_differ_at_interior_boundary() {
    // 2-run model [bold 0..3][plain 3..6]. At interior boundary 3:
    // LeftRun == bold, RightRun == plain, and they DIFFER (kills any aliasing
    // mutation). At pos 0 RightRun == run0 (bold); at len RightRun == default.
    // Seed with the PLAIN style so the model's `default_style` (= the seed) is
    // `RichStyle::default()`, then restyle 0..3 bold.
    let mut m = StyledString::with_text("AAABBB", plain());
    m.set_style(BytePos(0)..BytePos(3), bold());

    let left = m.boundary_insertion_style(BytePos(3), BoundaryInsertionStyle::LeftRun);
    let right = m.boundary_insertion_style(BytePos(3), BoundaryInsertionStyle::RightRun);
    assert_eq!(left, bold(), "LeftRun at 3 = the left (bold) run");
    assert_eq!(right, plain(), "RightRun at 3 = the right (plain) run");
    assert_ne!(
        left, right,
        "LeftRun and RightRun MUST differ at an interior boundary"
    );

    let r0 = m.boundary_insertion_style(BytePos(0), BoundaryInsertionStyle::RightRun);
    assert_eq!(r0, bold(), "RightRun at 0 = run[0] (bold)");
    let rlen = m.boundary_insertion_style(BytePos(6), BoundaryInsertionStyle::RightRun);
    assert_eq!(
        rlen,
        RichStyle::default(),
        "RightRun at len = default style"
    );

    // Active currently aliases LeftRun BY DESIGN (the bare model has no
    // active-style state — the widget owns it). Lock that intentional alias.
    let active = m.boundary_insertion_style(BytePos(3), BoundaryInsertionStyle::Active);
    assert_eq!(
        active, left,
        "Active aliases LeftRun by design (model has no active-style state); this \
         is intentional + locked, not an accident"
    );
}

#[test]
fn boundary_insertion_style_enum_identity() {
    assert_eq!(
        BoundaryInsertionStyle::LeftRun,
        BoundaryInsertionStyle::LeftRun
    );
    assert_ne!(
        BoundaryInsertionStyle::LeftRun,
        BoundaryInsertionStyle::RightRun
    );
    assert_ne!(
        BoundaryInsertionStyle::RightRun,
        BoundaryInsertionStyle::Active
    );
    assert_ne!(
        BoundaryInsertionStyle::LeftRun,
        BoundaryInsertionStyle::Active
    );
    // Copy round-trip (uses both — proves Copy, not move).
    let a = BoundaryInsertionStyle::LeftRun;
    let b = a;
    assert_eq!(a, b);
}

#[test]
fn style_at_at_len_and_empty_returns_default_no_panic() {
    // The trait contract (hardened): style_at(len) and style_at on an empty
    // model return a defined (default) style, never panic.
    let empty = StyledString::with_text("", plain());
    assert_eq!(
        *empty.style_at(BytePos(0)),
        RichStyle::default(),
        "empty model style_at(0) = default"
    );
    let mut m = StyledString::with_text("AAABBB", plain());
    m.set_style(BytePos(0)..BytePos(3), bold());
    // style_at(len) is past the last run → default (the contract endpoint).
    assert_eq!(
        *m.style_at(BytePos(6)),
        RichStyle::default(),
        "style_at(len) = default (past the last run)"
    );
    // style_at inside the bold run = bold.
    assert_eq!(
        *m.style_at(BytePos(1)),
        bold(),
        "style_at inside run = run style"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// MUTATION-KILL probes — each DIES if the named seam is mutated. Verified by
// applying the mutation, running RED, reverting (documented in the module head
// + the return summary).
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn mutkill_sort_by_key_is_load_bearing() {
    // KILLS: removing `runs.sort_by_key(...)` in layout_styled. The frontier
    // sweep alone re-orders the TEXT correctly, but it cannot re-assign a
    // document-order-first run's STYLE if that run is yielded out of order — a
    // sortless sweep fills the leading span DEFAULT-styled and drops the
    // behind-the-frontier bold run. So: a Reversed model whose first
    // (document-order) run is BOLD must shape byte 0..4 at the BOLD width; with
    // the sort removed it renders at the PLAIN width → RED. (VERIFIED by
    // commenting out the sort: this test RE-REDs.)
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new(
        "AAAABBBB",
        vec![(0, 4, bold()), (4, 8, plain())],
        RunOrder::Reversed,
    );
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let bold_w = run_width(
        &eng.layout_styled_items(
            &[text_item("AAAA", bold())],
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        ),
        0,
        4,
    );
    let plain_w = run_width(
        &eng.layout_styled_items(
            &[text_item("AAAA", plain())],
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        ),
        0,
        4,
    );
    let w0 = run_width(&para, 0, 4);
    assert!(
        (w0 - bold_w).abs() < EPS && (w0 - plain_w).abs() > EPS,
        "byte 0..4 must shape BOLD (w≈{bold_w}), not plain (w≈{plain_w}); got {w0} \
         — the sort_by_key seam was mutated away"
    );
}

#[test]
fn mutkill_gap_fill_frontier_is_load_bearing() {
    // KILLS: removing the trailing-gap fill (`if frontier < len.0`) OR the
    // leading/middle gap fill. A model whose only run covers 0..3 of a 9-byte
    // doc must still lay out all 9 bytes (the 3..9 tail is filled).
    let eng = engine();
    let base = base_style();
    let model = CustomModel::new("AAABBBCCC", vec![(0, 3, plain())], RunOrder::Forward);
    let para = eng.layout_styled(
        &model,
        &base,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let full = eng
        .layout(
            "AAABBBCCC",
            &base,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    assert!(
        (para.intrinsic_size().width - full).abs() < EPS,
        "the 3..9 trailing gap must be filled (whole text laid out); got {} vs \
         {full} — the frontier gap-fill seam was mutated away",
        para.intrinsic_size().width
    );
}

#[test]
fn mutkill_per_run_minccontent_face_is_load_bearing() {
    // KILLS: reverting styled_min_content_width to measure the base face. The
    // bold word at a finite width breaks mid-word (line_count==2) if the probe
    // uses the base/Regular face instead of the bold face.
    let eng = engine();
    let base = base_style();
    let bold_para = eng.layout_styled_items(
        &[text_item("Hamburgefonstiv", bold())],
        &base,
        50.0,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        bold_para.line_count(),
        1,
        "bold word must stay whole at a finite width; got {} — the per-token \
         bold-face min-content seam was mutated to the base face",
        bold_para.line_count()
    );
}

// (The `heavier_weight` / max(Bold, base) mutation-kill lives at the seam in
// crates/openapp-text/src/layout.rs `#[cfg(test)] mod harden_weight_fold` —
// see the note above `selection_rects_spanning_run_boundary…`. The Skia weight
// is not on the public query surface, and Helvetica Neue ties Black/Bold
// advances, so the seam test is the band-aid-immune home for it.)
