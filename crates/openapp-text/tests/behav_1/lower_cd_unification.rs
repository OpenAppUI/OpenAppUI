use openapp_text::{normalize_html, StyledTextModel, TextModel};

#[test]
fn lower_cd_html_rejects_signed_hex() {
    let parsed = normalize_html(r#"<span style="color:#+f+f+f">x</span>"#);
    assert!(parsed
        .runs_in(openapp_text::BytePos(0)..parsed.len())
        .all(|(_, style)| style.color.is_none()));
}

#[test]
fn lower_cd_simple_paragraph_neutralizes_unicode_hard_breaks() {
    for separator in ['\n', '\r', '\u{2028}', '\u{2029}'] {
        let text = format!("a{separator}b");
        let paragraph = openapp_text::LaidOutParagraph::from_simple_string(
            &text,
            14.0,
            openapp_paint::Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        );
        assert_eq!(paragraph.line_count(), 1, "separator {separator:?}");
    }
}

#[test]
fn lower_cd_transfer_line_endings_are_canonical() {
    for html in [None, Some("<pre>a\r\nb\rc</pre>".to_owned())] {
        let transfer = openapp_text::TextTransfer::plain("a\r\nb\rc").with_html(html);
        assert_eq!(transfer.to_styled_string().as_str(), "a\nb\nc");
    }
}

#[test]
fn lower_cd_invalid_paragraph_props_do_not_mutate() {
    openapp_test_worker::on_main(|| {
        let mut doc = openapp_text::RichDocModel::new();
        let version = doc.version();
        let mut props = openapp_text::ParagraphProps::default();
        props.font_size = Some(f32::NAN);
        doc.set_paragraph_props(0, props);
        doc.set_paragraph_props(0, props);
        assert_eq!(doc.version(), version);
        assert!(doc
            .push_stored_paragraph(openapp_text::StyledString::new(), props, Default::default())
            .is_err());
        let mut named = openapp_text::DocParagraphStyle::new("invalid".into());
        named.paragraph = props;
        assert!(doc.create_paragraph_style(named).is_err());
    });
}

#[test]
fn lower_cd_shared_boundary_helpers_match_unicode_oracle() {
    use openapp_text::grapheme::*;
    use unicode_segmentation::UnicodeSegmentation;
    for text in ["", "abc", "e\u{301}𑵆{", "x👩‍👩‍👧‍👦🇨🇦z"] {
        let boundaries: Vec<_> = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        for at in 0..=text.len() + 1 {
            let at_clamped = at.min(text.len());
            assert_eq!(
                floor_grapheme_boundary(text, at),
                *boundaries.iter().rfind(|&&b| b <= at_clamped).unwrap()
            );
            assert_eq!(
                ceil_grapheme_boundary(text, at),
                *boundaries.iter().find(|&&b| b >= at_clamped).unwrap()
            );
            assert_eq!(is_grapheme_boundary(text, at), boundaries.contains(&at));
            let floor = floor_char_boundary(text, at);
            let ceil = ceil_char_boundary(text, at);
            assert!(text.is_char_boundary(floor) && text.is_char_boundary(ceil));
            assert!(floor <= at_clamped && ceil >= at_clamped);
        }
    }
}

#[test]
fn lower_cd_splice_gravity_and_saturation() {
    use openapp_text::{
        position_through_splice,
        AnchorGravity::{After, Before},
    };
    assert_eq!(position_through_splice(2, 3, 4, 8, After), 2);
    for at in [3, 4, 7] {
        assert_eq!(position_through_splice(at, 3, 4, 8, Before), 3);
        assert_eq!(position_through_splice(at, 3, 4, 8, After), 11);
    }
    assert_eq!(position_through_splice(9, 3, 4, 8, After), 13);
    assert_eq!(
        position_through_splice(usize::MAX, usize::MAX - 1, 2, 8, After),
        usize::MAX
    );
}

#[test]
fn lower_cd_single_paragraph_admission_agrees() {
    openapp_test_worker::on_main(|| {
        for separator in ['\n', '\r', '\u{2028}', '\u{2029}'] {
            let text = format!("a{separator}b");
            let mut doc = openapp_text::RichDocModel::new();
            // RC review 2026-10-29: the plain door splits at the separator (never a panic).
            let last = doc.push_paragraph(&text, Default::default());
            let texts: Vec<_> = doc
                .blocks()
                .filter_map(|b| b.as_paragraph())
                .map(|p| p.text().as_str().to_owned())
                .collect();
            assert_eq!(texts, ["a", "b"]);
            assert_eq!(
                doc.blocks().last().map(|b| b.id()),
                Some(last),
                "push_paragraph returns the last split paragraph"
            );
            assert!(doc
                .push_stored_paragraph(
                    openapp_text::StyledString::with_text(&text, Default::default()),
                    Default::default(),
                    Default::default()
                )
                .is_err());
            assert!(doc
                .push_stored_paragraph_with_breaks(
                    openapp_text::StyledString::with_text(&text, Default::default()),
                    Default::default(),
                    Default::default(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
                .is_ok());
            let split = openapp_text::StyledParagraphCell::with_text(&text, Default::default());
            assert_eq!(
                split
                    .paras
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>(),
                ["a", "b"]
            );
            let cell = openapp_text::StyledParagraphCell::with_text_and_breaks(
                &text,
                Default::default(),
                openapp_text::DocStoredParagraphBreaks::Preserve,
            );
            assert_eq!(cell.paras[0].text.as_str(), text);
            let mut source = openapp_text::RichDocModel::new();
            source.push_paragraph_with_breaks(
                &text,
                Default::default(),
                openapp_text::DocStoredParagraphBreaks::Preserve,
            );
            assert_eq!(source.paragraph(0).text().as_str(), text);
        }
    });
}
