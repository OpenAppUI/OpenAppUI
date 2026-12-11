//! **Word-processor parity (T1) — behavioral witnesses for the new
//! [`RichStyle`] per-run overrides shaping through the style seam.**
//!
//! The CoWriter-on-OpenApp port's per-run `RunStyle` (family, size, color,
//! bold, italic, underline, strikethrough, superscript, subscript, highlight,
//! link) is exactly [`RichStyle`]'s eleven-field set post-revision. These
//! tests drive the FULL path — `RichStyle` -> `resolve()` ->
//! `resolved_over_base_to_skia` -> Skia shaping — and assert on OBSERVABLE
//! shaped geometry (glyph box widths + vertical positions, intrinsic width),
//! never on internals.
//!
//! Vertical position is probed via `LaidOutParagraph::glyph_boxes_for_test`,
//! the same tight-rect surface the tab-stop / synthetic-geometry oracles use.
//! Each script witness asserts BOTH "narrower" AND "higher/lower" so a
//! size-only impl (no shift) or a shift-only impl (no scale) both fail — the
//! design's scale + shift are jointly load-bearing.
//!
//! The PAINTED highlight rect is verified at the widgets tier (T4); here the
//! highlight coverage lives in the resolve-mapping unit test (`resolved_style`)
//! and the fold-emits-background unit test (`layout::harden_script_fold`).

use core::ops::Range;
use std::borrow::Cow;

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    BytePos, RichStyle, StyledTextModel, TextError, TextLayoutEngine, TextModel, TextStyle,
};

/// A read-only styled model over fixed `(range, RichStyle)` runs — the shaper
/// only needs the read surface; the mutators are unreachable here.
struct RichModel {
    text: String,
    runs: Vec<(Range<usize>, RichStyle)>,
}

impl TextModel for RichModel {
    fn len(&self) -> BytePos {
        BytePos(self.text.len())
    }
    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        Cow::Borrowed(&self.text[range.start.0..range.end.0])
    }
    fn replace(&mut self, _: Range<BytePos>, _: &str) -> Result<BytePos, TextError> {
        unreachable!("read-only spec model")
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(openapp_text::prev_boundary(&self.text, pos.0))
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        BytePos(openapp_text::next_boundary(&self.text, pos.0))
    }
    fn version(&self) -> u64 {
        0
    }
    fn set_composition(&mut self, _: Range<usize>, _: &str) {
        unreachable!("read-only spec model")
    }
    fn commit_composition(&mut self) {
        unreachable!("read-only spec model")
    }
    fn composition_range(&self) -> Option<Range<usize>> {
        None
    }
}

impl StyledTextModel for RichModel {
    type Style = RichStyle;
    fn runs_in(
        &self,
        _range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &Self::Style)> + '_> {
        Box::new(
            self.runs
                .iter()
                .map(|(r, s)| (BytePos(r.start)..BytePos(r.end), s)),
        )
    }
    fn replace_styled(&mut self, _: Range<BytePos>, _: &str, _: Self::Style) -> BytePos {
        unreachable!("read-only spec model")
    }
    fn set_style(&mut self, _: Range<BytePos>, _: Self::Style) {
        unreachable!("read-only spec model")
    }
    fn style_at(&self, _: BytePos) -> &Self::Style {
        &self.runs[0].1
    }
    fn boundary_insertion_style(
        &self,
        _: BytePos,
        _: openapp_text::BoundaryInsertionStyle,
    ) -> Self::Style {
        RichStyle::default()
    }
}

/// A large base size so the script shift (a fraction of the size) is a wide,
/// unambiguous margin — Menlo (monospace) so plain glyph advances are uniform.
fn base() -> TextStyle {
    TextStyle::plain(40.0, Color::rgb(0, 0, 0)).with_font_family("Menlo".to_string())
}

/// A tight glyph box as `(left, top, right, bottom)`.
type GlyphBox = (f32, f32, f32, f32);

/// Lay out `"aa"` as ONE paragraph — char 0 plain, char 1 in `tested` — and
/// return the tight glyph boxes `(left, top, right, bottom)` of BOTH chars.
/// Comparing the two glyphs WITHIN a single paragraph shares the baseline +
/// origin, so a script glyph's vertical shift is measured against a plain
/// sibling on the SAME line (cross-paragraph line-metric expansion cannot
/// confound it).
fn plain_and_styled_boxes(tested: RichStyle) -> (GlyphBox, GlyphBox) {
    let m = RichModel {
        text: "aa".to_string(),
        runs: vec![(0..1, RichStyle::default()), (1..2, tested)],
    };
    let engine = TextLayoutEngine::new();
    let para = engine.layout_styled(
        &m,
        &base(),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    (
        union_box(&para.glyph_boxes_for_test(0, 1)),
        union_box(&para.glyph_boxes_for_test(1, 2)),
    )
}

fn union_box(boxes: &[(f32, f32, f32, f32)]) -> (f32, f32, f32, f32) {
    assert!(!boxes.is_empty(), "expected at least one glyph box");
    let (mut l, mut t, mut r, mut b) = boxes[0];
    for &(bl, bt, br, bb) in &boxes[1..] {
        l = l.min(bl);
        t = t.min(bt);
        r = r.max(br);
        b = b.max(bb);
    }
    (l, t, r, b)
}

fn width(b: (f32, f32, f32, f32)) -> f32 {
    b.2 - b.0
}
fn center_y(b: (f32, f32, f32, f32)) -> f32 {
    (b.1 + b.3) / 2.0
}

#[test]
fn superscript_run_is_narrower_and_sits_higher() {
    let (plain, sup) = plain_and_styled_boxes(RichStyle::default().with_superscript(true));
    assert!(
        width(sup) < width(plain) - 1.0,
        "a superscript run must shape NARROWER (0.65x): plain {:.2}, super {:.2}",
        width(plain),
        width(sup)
    );
    // Same paragraph => shared baseline. Higher = smaller y. A size-only impl
    // (scale, no shift) would leave the small glyph sitting ON the baseline,
    // i.e. its center only slightly above the plain center; the -0.35x shift
    // lifts it decisively.
    assert!(
        center_y(sup) < center_y(plain) - 4.0,
        "a superscript run must sit HIGHER (center {:.2} < plain center {:.2})",
        center_y(sup),
        center_y(plain)
    );
}

#[test]
fn subscript_run_is_narrower_and_sits_lower() {
    let (plain, sub) = plain_and_styled_boxes(RichStyle::default().with_subscript(true));
    assert!(
        width(sub) < width(plain) - 1.0,
        "a subscript run must shape NARROWER (0.65x): plain {:.2}, sub {:.2}",
        width(plain),
        width(sub)
    );
    // Lower = larger y. A scale-only impl (no shift) leaves the small glyph's
    // bottom on the baseline (above the plain bottom) and fails this.
    assert!(
        sub.3 > plain.3 + 1.0,
        "a subscript run must sit LOWER (bottom {:.2} > plain bottom {:.2})",
        sub.3,
        plain.3
    );
}

#[test]
fn both_script_flags_set_resolves_as_superscript() {
    // Decision 3: both flags => superscript wins, so the glyph sits HIGHER
    // (like a superscript), not lower.
    let (plain, both) = plain_and_styled_boxes(
        RichStyle::default()
            .with_superscript(true)
            .with_subscript(true),
    );
    assert!(
        center_y(both) < center_y(plain) - 4.0,
        "both-flags run must sit HIGHER like a superscript (center {:.2} < {:.2})",
        center_y(both),
        center_y(plain)
    );
}

#[test]
fn per_run_font_size_override_shapes_wider() {
    // char 0 plain at base 40; char 1 at 80 => decisively wider glyph box.
    let (small, big) = plain_and_styled_boxes(RichStyle::default().with_font_size(Some(80.0)));
    assert!(
        width(big) > width(small) * 1.5,
        "a 2x per-run size override must shape decisively wider: base {:.2}, big {:.2}",
        width(small),
        width(big)
    );
}

#[test]
fn non_finite_or_nonpositive_font_size_degrades_to_base() {
    // Input hardening (decision 4): a hand-built garbage size does not corrupt
    // layout — it shapes at the base size, matching the plain sibling glyph on
    // the same line (char 0 plain vs char 1 with the garbage size).
    for bad in [-5.0f32, 0.0, f32::NAN, f32::INFINITY] {
        let (plain, got) = plain_and_styled_boxes(RichStyle::default().with_font_size(Some(bad)));
        assert!(
            (width(got) - width(plain)).abs() < 0.5,
            "a font_size of {bad} must degrade to the base width {:.2}, got {:.2}",
            width(plain),
            width(got)
        );
    }
}

#[test]
fn per_run_family_override_changes_metrics() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
                                                  // base family is Menlo (monospace); override a proportional face. A mixed-
                                                  // width string shapes to a DIFFERENT intrinsic width under the override —
                                                  // proof the family actually took effect (an ignored override => equal).
    let engine = TextLayoutEngine::new();
    let text = "William Selna";
    let plain = RichModel {
        text: text.to_string(),
        runs: vec![(0..text.len(), RichStyle::default())],
    };
    let overridden = RichModel {
        text: text.to_string(),
        runs: vec![(
            0..text.len(),
            RichStyle::default().with_font_family(Some("Helvetica Neue".into())),
        )],
    };
    let plain_w = engine
        .layout_styled(
            &plain,
            &base(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let over_w = engine
        .layout_styled(
            &overridden,
            &base(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let rel = (plain_w - over_w).abs() / plain_w.max(1.0);
    assert!(
        rel > 0.02,
        "a per-run family override (Menlo -> Helvetica Neue) must change the shaped \
         width: Menlo {plain_w:.2}, override {over_w:.2} (rel diff {rel:.4})"
    );
}

#[test]
fn adjacent_runs_differing_only_in_highlight_do_not_merge() {
    // StyledString coalesces adjacent runs iff their RichStyle values are
    // PartialEq-equal. A highlight-only difference must keep TWO runs.
    use openapp_text::StyledString;
    let mut s = StyledString::with_text("abcd", RichStyle::default());
    s.set_style(
        BytePos(0)..BytePos(2),
        RichStyle::default().with_highlight(Some(Color::rgb(1, 2, 3))),
    );
    // "ab" highlighted, "cd" plain => two runs, not merged.
    let n = s
        .runs_in(BytePos(0)..s.len())
        .filter(|(r, _)| r.end.0 > r.start.0)
        .count();
    assert_eq!(
        n, 2,
        "runs differing only in highlight must NOT coalesce (PartialEq distinguishes highlight)"
    );
}

#[test]
fn adjacent_runs_differing_only_in_font_size_do_not_merge() {
    use openapp_text::StyledString;
    let mut s = StyledString::with_text("abcd", RichStyle::default());
    s.set_style(
        BytePos(0)..BytePos(2),
        RichStyle::default().with_font_size(Some(24.0)),
    );
    let n = s
        .runs_in(BytePos(0)..s.len())
        .filter(|(r, _)| r.end.0 > r.start.0)
        .count();
    assert_eq!(n, 2, "runs differing only in font_size must NOT coalesce");
}
