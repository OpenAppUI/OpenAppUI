//! The styled-shaping seam's capability proof: an APP-OWNED run-style
//! vocabulary (not [`RichStyle`]) entering `layout_styled` and shaping with
//! a PER-RUN font size — the exact thing the pre-seam
//! `StyledTextModel<Style = RichStyle>` pin made impossible (both dogfood
//! apps hit it: CodeArea's syntax highlighting / inlay sizing, CoWriterOA's
//! word-processor per-run family/size).

use core::ops::Range;
use std::borrow::Cow;

use openapp_paint::Color;
use openapp_text::{
    BytePos, ResolvedRunStyle, ShapedRunStyle, StyledTextModel, TextError, TextLayoutEngine,
    TextModel, TextStyle,
};

/// A minimal app vocabulary: a token kind, resolved per-run.
#[derive(Clone, PartialEq, Debug, Default)]
enum Token {
    #[default]
    Plain,
    /// Shapes at DOUBLE the base size (the per-run override RichStyle
    /// cannot express).
    BigKeyword,
    /// Carries a background highlight (ditto).
    Highlight,
}

impl ShapedRunStyle for Token {
    fn resolve(&self) -> ResolvedRunStyle {
        match self {
            Token::Plain => ResolvedRunStyle::default(),
            Token::BigKeyword => ResolvedRunStyle::default()
                .with_size(Some(26.0))
                .with_bold(true),
            Token::Highlight => {
                ResolvedRunStyle::default().with_background(Some(Color::rgb(0xFF, 0xD6, 0x0A)))
            }
        }
    }
}

/// A read-only styled model over fixed (range, Token) runs — the seam only
/// needs the read surface; mutators are unreachable in this spec.
struct TokenModel {
    text: String,
    runs: Vec<(Range<usize>, Token)>,
}

impl TextModel for TokenModel {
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
        0 // immutable spec model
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

impl StyledTextModel for TokenModel {
    type Style = Token;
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
        Token::Plain
    }
}

fn base() -> TextStyle {
    TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family("Menlo".to_string())
}

#[test]
fn custom_vocabulary_shapes_with_per_run_size() {
    let engine = TextLayoutEngine::new();
    let text = "let keyword = value;";
    let kw = text.find("keyword").unwrap();

    let plain = TokenModel {
        text: text.to_string(),
        runs: vec![(0..text.len(), Token::Plain)],
    };
    let styled = TokenModel {
        text: text.to_string(),
        runs: vec![
            (0..kw, Token::Plain),
            (kw..kw + 7, Token::BigKeyword),
            (kw + 7..text.len(), Token::Highlight),
        ],
    };

    use openapp_paint::Paragraph as _;
    let plain_w = engine
        .layout_styled(
            &plain,
            &base(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;
    let styled_w = engine
        .layout_styled(
            &styled,
            &base(),
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width;

    // 7 chars at 26px vs 13px in a monospace face: the styled line must be
    // decisively wider — roughly one extra 7-char-at-13px span.
    let one_span = plain_w * (7.0 / text.len() as f32);
    assert!(
        styled_w > plain_w + one_span * 0.6,
        "a per-run size override must shape wider: plain {plain_w:.1}, styled {styled_w:.1} \
         (pre-seam this vocabulary could not enter layout_styled at all)"
    );
}
