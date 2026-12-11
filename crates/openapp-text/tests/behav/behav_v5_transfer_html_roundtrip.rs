//! Card V5 / peer G113 — the engine-level clipboard-transfer codec
//! ([`openapp_text::TextTransfer`] + the `text/html` EXPORT functions).
//!
//! # What this pins
//!
//! The engine already OWNED the import (`normalize_html`: HTML → styled runs).
//! Card V5 makes it own the EXPORT too and packages both as one
//! [`TextTransfer`]. These witnesses pin, per model tier:
//!
//! 1. **Plain tier** (`String` / `GapBuffer`): `TextTransfer::plain(text)`
//!    carries `html: None` and reconstructs the text verbatim.
//! 2. **Styled tier** (`StyledString`): `to_transfer -> plain + html`, and the
//!    ROUND-TRIP `normalize_html(styled_string_to_html(&s))` reproduces the
//!    styled run table of `s` — bold / italic / underline / strikethrough /
//!    color / highlight / super-subscript / link / font-family / font-size.
//! 3. **Rich-doc tier** (`RichDoc` / `DocClipSlice`): `doc_clip_slice_to_html`
//!    EMITS `text/html` that carries the styling (the tier that lagged — today
//!    RichDocArea emits/normalises NO text/html) and round-trips through
//!    `normalize_html`.
//!
//! # Band-aid immunity (AP#15)
//!
//! Every observable is the REAL reconstructed `StyledString` (its `as_str()`
//! text + its `runs_in(0..len)` run table), or the literal exported html string
//! matched for the tag/CSS a known word is wrapped in — never an is_ok flag or
//! a return-value bool. The round-trip invariant is pinned; no derived geometry.
//!
//! # AP#18 revert-replay
//!
//! Gut the EXPORT (`emit_styled_span` / `styled_string_to_html` body) and the
//! round-trip assertions re-RED (the reconstructed runs lose their attrs / the
//! html loses its tags). GREEN ⇔ the live export is the exact inverse of the
//! import.
//!
//! # DO NOT delete / `#[ignore]` / weaken / invert any assertion.

use core::ops::Range;
use openapp_paint::Color;
use openapp_text::rich_doc::{DocCaret, RichDocModel};
use openapp_text::{
    doc_clip_slice_to_html, normalize_html, styled_string_to_html, BytePos, RichStyle,
    StyledString, StyledTextModel, TextModel, TextTransfer,
};

// ─────────────────────────────────────────────────────────────────────────
// Helpers — read the REAL run table / text off a StyledString.
// ─────────────────────────────────────────────────────────────────────────

fn runs(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    let len = <StyledString as TextModel>::len(m);
    m.runs_in(BytePos(0)..len)
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect()
}

fn text_of(m: &StyledString) -> String {
    m.as_str().to_string()
}

/// Build a multi-run `StyledString` by appending each `(text, style)` at the
/// tail through the production `replace_styled` door — the same partitioning /
/// coalescing path `normalize_html` drives, so the built partition is the
/// canonical one a round-trip must reproduce.
fn build(spans: &[(&str, RichStyle)]) -> StyledString {
    let mut s = StyledString::new();
    for (t, st) in spans {
        let end = <StyledString as TextModel>::len(&s);
        s.replace_styled(end..end, t, st.clone());
    }
    s
}

fn bold() -> RichStyle {
    RichStyle::plain().with_bold(true)
}
fn italic() -> RichStyle {
    RichStyle::plain().with_italic(true)
}

/// The style covering the first byte of `word` in the reconstructed model.
fn style_of_word(m: &StyledString, word: &str) -> RichStyle {
    let t = text_of(m);
    let at = t
        .find(word)
        .unwrap_or_else(|| panic!("expected `{word}` in `{t}`"));
    runs(m)
        .into_iter()
        .find(|(r, _)| r.start <= at && at < r.end)
        .map(|(_, s)| s)
        .unwrap_or_else(|| panic!("no run covers `{word}` in `{t}`"))
}

// ─────────────────────────────────────────────────────────────────────────
// 1. Plain tier — `TextTransfer::plain` carries no html and round-trips text.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn plain_transfer_has_no_html_and_reconstructs_text() {
    let xfer = TextTransfer::plain("hello world");
    assert_eq!(xfer.plain, "hello world");
    assert_eq!(
        xfer.html, None,
        "the plain (String/GapBuffer) tier has no styling to serialize"
    );
    let styled = xfer.to_styled_string();
    assert_eq!(styled.as_str(), "hello world");
    // One default-styled run over the whole text.
    assert_eq!(runs(&styled), vec![(0..11, RichStyle::plain())]);
}

// ─────────────────────────────────────────────────────────────────────────
// 2. Styled tier — the core round-trip: export -> normalize_html reproduces
//    the exact run table.
// ─────────────────────────────────────────────────────────────────────────

/// The full recoverable vocabulary, one distinct-style run each, so the run
/// partition is stable across the round-trip.
fn rich_style_zoo() -> StyledString {
    let underline_strike = RichStyle::plain()
        .with_underline(true)
        .with_strikethrough(true);
    let red = RichStyle::plain().with_color(Some(Color::rgb(255, 0, 0)));
    let link = RichStyle::plain().with_link(Some("https://example.com/a".to_string()));
    build(&[
        ("plain ", RichStyle::plain()),
        ("bold ", bold()),
        ("italic ", italic()),
        ("struck ", underline_strike),
        ("red ", red),
        ("linked", link),
    ])
}

#[test]
fn styled_string_transfer_round_trips_full_run_table() {
    let original = rich_style_zoo();
    let xfer = TextTransfer::from_styled_string(&original);

    // plain half is the model text verbatim.
    assert_eq!(xfer.plain, original.as_str());
    // html half is present for a styled model.
    let html = xfer.html.clone().expect("styled model emits html");
    assert!(!html.is_empty());

    // Round-trip: reconstruct through the engine's own import.
    let reconstructed = normalize_html(&html);

    assert_eq!(
        text_of(&reconstructed),
        text_of(&original),
        "round-trip must preserve the text exactly"
    );
    assert_eq!(
        runs(&reconstructed),
        runs(&original),
        "round-trip must reproduce the EXACT run partition + per-run style.\n\
         original     = {:?}\nreconstructed = {:?}",
        runs(&original),
        runs(&reconstructed),
    );
}

/// Edge arm — the word-processor-parity attributes (highlight, super/subscript,
/// font-family, font-size) also survive the export round-trip.
#[test]
fn styled_string_transfer_round_trips_wordproc_parity_attrs() {
    let highlight = RichStyle::plain().with_highlight(Some(Color::rgb(255, 255, 0)));
    let sup = RichStyle::plain().with_superscript(true);
    let sub = RichStyle::plain().with_subscript(true);
    let family = RichStyle::plain().with_font_family(Some("Courier New".to_string()));
    let size = RichStyle::plain().with_font_size(Some(18.0));
    let original = build(&[
        ("mark ", highlight),
        ("up ", sup),
        ("down ", sub),
        ("mono ", family),
        ("big", size),
    ]);

    let html = styled_string_to_html(&original);
    let reconstructed = normalize_html(&html);

    assert_eq!(text_of(&reconstructed), text_of(&original));
    assert_eq!(
        runs(&reconstructed),
        runs(&original),
        "word-processor-parity attrs must round-trip.\noriginal = {:?}\ngot = {:?}",
        runs(&original),
        runs(&reconstructed),
    );
}

/// The export is the INVERSE of the import at the string level: a bold word is
/// wrapped in a bold declaration, a link in an `<a href>`, and text metachars
/// are entity-escaped.
#[test]
fn export_wraps_words_in_the_expected_tags_and_escapes() {
    let link = RichStyle::plain().with_link(Some("https://ex.com/?a=1&b=2".to_string()));
    let s = build(&[("a<b>&c ", RichStyle::plain()), ("go", link)]);
    let html = styled_string_to_html(&s);

    assert!(
        html.contains("&lt;b&gt;") && html.contains("&amp;c"),
        "text metacharacters must be entity-escaped; html = {html}"
    );
    assert!(
        html.contains("href=\"https://ex.com/?a=1&amp;b=2\""),
        "the link href must be emitted + `&` escaped; html = {html}"
    );
    assert!(
        html.contains("<a href="),
        "a link run must be wrapped in an anchor; html = {html}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// 3. Rich-doc tier — the lagging tier now EMITS text/html.
// ─────────────────────────────────────────────────────────────────────────

/// A `DocClipSlice` copied out of a styled `RichDocModel` exports html that
/// carries the styling AND round-trips through `normalize_html`. Before Card V5
/// the doc tier emitted no html at all (`doc_clip_slice_to_html` did not
/// exist); this is the closed gap.
#[test]
fn rich_doc_slice_exports_html_that_round_trips_styling() {
    let mut model = RichDocModel::new();
    model.push_paragraph("BoldWord", bold());
    let len = BytePos("BoldWord".len());
    let slice = model.slice_in_range(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        DocCaret { block: 0, pos: len },
    );

    // Sanity: the copied slice is styled (bold) — the copy carries styling.
    assert!(
        slice.has_styling(),
        "precondition: the copied slice carries run styling"
    );

    let html = doc_clip_slice_to_html(&slice, |_| String::new());
    assert!(
        html.contains("font-weight:bold"),
        "the doc-tier html EXPORT must carry the bold styling; html = {html}"
    );

    // Round-trip: the exported html recovers bold on the word.
    let recovered = normalize_html(&html);
    assert_eq!(recovered.as_str(), "BoldWord");
    assert!(
        style_of_word(&recovered, "BoldWord").bold,
        "the round-tripped doc html must recover bold; runs = {:?}",
        runs(&recovered)
    );
}

/// `TextTransfer::from_doc_slice` packages BOTH halves — plain text (objects
/// rendered via `describe`) AND html — for the doc tier, mirroring the styled
/// tier's `from_styled_string`.
#[test]
fn doc_slice_transfer_packages_plain_and_html() {
    let mut model = RichDocModel::new();
    model.push_paragraph("hello", RichStyle::plain());
    let slice = model.slice_in_range(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        DocCaret {
            block: 0,
            pos: BytePos(5),
        },
    );
    let xfer = TextTransfer::from_doc_slice(&slice, |_| String::new());
    assert_eq!(xfer.plain, "hello");
    assert!(
        xfer.html.is_some(),
        "the doc tier packages an html half (the closed gap)"
    );
    assert_eq!(xfer.to_styled_string().as_str(), "hello");
}

#[test]
fn whitespace_and_selection_round_trip_exactly() {
    for text in ["", "\n", "\n\n", "\tA  B\r\n", "🦀<&>\n café\n"] {
        let source = StyledString::with_text(text.to_owned(), bold());
        let transfer = TextTransfer::from_styled_string(&source);
        let restored = transfer.to_styled_string();
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        assert_eq!(restored.as_str(), normalized);
        let expected = StyledString::with_text(normalized, bold());
        assert_eq!(runs(&restored), runs(&expected));
    }
    let source = build(&[
        ("prefix", italic()),
        ("café🦀", bold()),
        ("suffix", italic()),
    ]);
    let transfer = TextTransfer::from_styled_slice(&source, BytePos(6)..BytePos(15));
    assert_eq!(transfer.plain, "café🦀");
    assert_eq!(runs(&transfer.to_styled_string()), vec![(0..9, bold())]);
}

#[test]
fn external_html_doc_import_preserves_blank_paragraphs_and_styles() {
    let transfer =
        TextTransfer::plain("fallback").with_html(Some("<pre><b>A</b>\n\n<i>B</i>\n</pre>".into()));
    let slice = transfer.to_doc_slice();
    assert_eq!(slice.text(), "A\n\nB\n");
    let recovered = TextTransfer::from_doc_slice(&slice, |_| String::new()).to_styled_string();
    assert_eq!(recovered.as_str(), "A\n\nB\n");
    assert!(style_of_word(&recovered, "A").bold);
    assert!(style_of_word(&recovered, "B").italic);
}

#[test]
fn single_paragraph_doc_and_styled_models_export_identical_payloads() {
    let source = StyledString::with_text("café <&>".to_owned(), bold());
    let styled = TextTransfer::from_styled_string(&source);
    let doc = TextTransfer::from_doc_slice(&styled.to_doc_slice(), |_| String::new());
    assert_eq!(doc, styled);
}

#[test]
fn font_family_cannot_inject_css_or_html_attributes() {
    let source = StyledString::with_text(
        "safe".to_owned(),
        RichStyle::plain().with_font_family(Some("x; font-weight:bold;\" onclick=\"evil".into())),
    );
    let transfer = TextTransfer::from_styled_string(&source);
    let recovered = transfer.to_styled_string();
    assert_eq!(recovered.as_str(), "safe");
    assert!(!style_of_word(&recovered, "safe").bold);
    assert!(!transfer.html.unwrap().contains("onclick"));
}

#[test]
fn styled_paste_replaces_selection_and_undoes_as_one_step() {
    let mut model = StyledString::with_text("before tail".to_owned(), RichStyle::plain());
    let transfer = TextTransfer::plain("fallback").with_html(Some("<b>café</b><i>🦀</i>".into()));
    let end = transfer
        .replace_styled(
            &mut model,
            BytePos(0)..BytePos(6),
            openapp_text::CaretPos(6),
            false,
            9,
        )
        .unwrap();
    assert_eq!(end, BytePos(9));
    assert_eq!(model.as_str(), "café🦀 tail");
    assert!(style_of_word(&model, "café").bold);
    assert!(style_of_word(&model, "🦀").italic);
    assert_eq!(model.try_undo(), Some(openapp_text::CaretPos(6)));
    assert_eq!(model.as_str(), "before tail");
}

#[test]
fn document_objects_share_one_description_and_literal_replacement_chars_survive() {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("\u{fffc}", RichStyle::plain());
    let (end, _) = doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(3),
        },
        std::rc::Rc::new(42usize),
    );
    let slice = doc.slice_in_range(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        end,
    );
    let mut calls = 0;
    let transfer = TextTransfer::from_doc_slice(&slice, |_| {
        calls += 1;
        format!("image {calls} <&>")
    });
    assert_eq!(calls, 1);
    assert_eq!(transfer.plain, "\u{fffc}image 1 <&>");
    assert_eq!(transfer.to_styled_string().as_str(), transfer.plain);
}

#[test]
fn multiline_document_and_styled_models_export_identical_payloads() {
    for text in ["first\nlast", "\nfirst\n\nlast\n", "first\n\n"] {
        let source = StyledString::with_text(text.to_owned(), bold());
        let styled = TextTransfer::from_styled_string(&source);
        let doc = TextTransfer::from_doc_slice(&styled.to_doc_slice(), |_| String::new());
        assert_eq!(
            doc, styled,
            "paragraph separators inherit the surrounding run style"
        );
        assert_eq!(doc.to_styled_string().as_str(), text);
    }
}
