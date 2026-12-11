//! Explicit ellipsis owns the finite width budget even for an unbroken token.
use openapp_geo::LayoutDirection as Direction;
use openapp_paint::{Color, Paragraph};
use openapp_text::{ParagraphOptions, StyledLayoutItem, TextLayoutEngine, TextStyle};
fn options() -> ParagraphOptions {
    (openapp_text::ParagraphOptions::default())
        .with_max_lines(Some(1))
        .with_ellipsis(true)
}
#[test]
fn ellipsis_bounds_formula_ink_without_changing_normal_word_overflow() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    let source = format!("={}", "LongUnbrokenNamedRange".repeat(16));
    let plain = engine.layout(&source, &style, 100.0, Direction::Ltr);
    assert!(
        plain.ink_bounds().size.width > 200.0,
        "control must be a genuinely overflowing token"
    );
    for width in [60.0, 100.0, 160.0] {
        let clipped =
            engine.layout_with_paragraph_options(&source, &style, width, options(), Direction::Ltr);
        assert_eq!(clipped.line_count(), 1);
        assert!(
            clipped.ink_bounds().size.width <= width + 2.0,
            "ellipsis ink {:?} exceeds width {width}",
            clipped.ink_bounds()
        );
    }
    let inert = engine.layout_with_paragraph_options(
        &source,
        &style,
        100.0,
        (openapp_text::ParagraphOptions::default()).with_ellipsis(true),
        Direction::Ltr,
    );
    assert_eq!(
        inert.ink_bounds(),
        plain.ink_bounds(),
        "ellipsis without a line cap remains inert"
    );
}
#[test]
fn styled_ellipsis_shares_the_width_contract() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    {
        let source = "=SUM(FILTER(Records!B2:B500,Records!B2:B500>Inputs!B2))";
        let items = [StyledLayoutItem::text(
            source,
            openapp_text::ResolvedRunStyle::default(),
        )];
        let opts = (options()).with_tab_width(Some(40.0));
        let p =
            engine.layout_styled_items_with_options(&items, &style, 100.0, opts, Direction::Ltr);
        if !source.contains('\t') {
            assert_eq!(p.line_count(), 1);
        }
        assert!(
            p.ink_bounds().size.width <= 102.0,
            "styled ellipsis: {:?}",
            p.ink_bounds()
        );
        let p = engine.layout_with_paragraph_options(source, &style, 100.0, opts, Direction::Ltr);
        if !source.contains('\t') {
            assert_eq!(p.line_count(), 1);
        }
        assert!(
            p.ink_bounds().size.width <= 102.0,
            "plain ellipsis: {:?}",
            p.ink_bounds()
        );
    }
}

#[test]
fn line_limit_query_reports_omitted_hard_and_soft_lines_without_changing_geometry() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14., Color::rgb(0, 0, 0));
    for source in [
        "first\nsecond\nthird",
        "many words need several separate wrapped lines in this small box",
    ] {
        let capped = engine.layout_with_paragraph_options(
            source,
            &style,
            60.,
            (openapp_text::ParagraphOptions::default()).with_max_lines(Some(1)),
            Direction::Ltr,
        );
        let size = capped.intrinsic_size();
        assert!(capped.exceeds_line_limit());
        assert_eq!(capped.intrinsic_size(), size);
        assert!(!engine
            .layout(source, &style, 60., Direction::Ltr)
            .exceeds_line_limit());
    }
    let exact = engine.layout_with_paragraph_options(
        "first\nsecond",
        &style,
        500.,
        (openapp_text::ParagraphOptions::default()).with_max_lines(Some(2)),
        Direction::Ltr,
    );
    assert!(!exact.exceeds_line_limit());
    assert!(!openapp_text::LaidOutParagraph::new_empty().exceeds_line_limit());
}
