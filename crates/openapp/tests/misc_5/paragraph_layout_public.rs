//! Construction uses only umbrella vocabulary; recording retains the baseline.
use openapp::{
    Font, FontCollection, LaidOutParagraph, LayoutDirection, ParagraphOptions, TextLayoutEngine,
    TextStyle,
};
#[test]
fn umbrella_constructs_the_existing_recordable_paragraph() {
    let face = Font::from_bytes_at_index(
        include_bytes!("../../../openapp-text/test_fonts/NotoSerif-Regular.ttf"),
        0,
    )
    .unwrap();
    let mut fonts = FontCollection::new();
    fonts.register_font(&face, "PublicParagraph");
    let mut style = TextStyle::plain(18.0, openapp::Color::rgb(0, 0, 0));
    style.font_family = "PublicParagraph".into();
    let paragraph: LaidOutParagraph = TextLayoutEngine::with_font_collection(fonts)
        .layout_with_paragraph_options(
            "O+f",
            &style,
            300.0,
            ParagraphOptions::default(),
            LayoutDirection::Ltr,
        );
    assert!(paragraph.first_baseline().is_some());
    use openapp::paint::Paragraph as _;
    assert!(paragraph.intrinsic_size().width > 0.0);
    let recorded = paragraph.recorded();
    assert_eq!(recorded.intrinsic_size(), paragraph.intrinsic_size());
}
