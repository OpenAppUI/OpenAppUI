//! Opt-in long-token wrapping preserves the source coordinate space.
use openapp_geo::LayoutDirection as Direction;
use openapp_paint::{Color, Paragraph};
use openapp_text::{ParagraphOptions, ShapingKey, StyledLayoutItem, TextLayoutEngine, TextStyle};
use unicode_segmentation::UnicodeSegmentation;

#[test]
fn long_token_wrapping_fits_plain_and_styled_text_without_changing_default_overflow() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14., Color::rgb(0, 0, 0));
    for (source, unbroken_control) in [
        ("LongExportIdentifier".repeat(30), true),
        ("e\u{301}".repeat(300), true),
        ("underscore_heavy_export_name_".repeat(12), false),
        ("https://example.invalid/".repeat(14), false),
        ("e\u{301}漢👩🏽‍💻".repeat(30), false),
    ] {
        for width in [90., 160., 240.] {
            let ordinary = engine.layout(&source, &style, width, Direction::Ltr);
            let opts = (openapp_text::ParagraphOptions::default())
                .with_overflow_wrap(openapp_text::OverflowWrap::Anywhere);
            let wrapped =
                engine.layout_with_paragraph_options(&source, &style, width, opts, Direction::Ltr);
            assert_eq!(wrapped.text_byte_len(), source.len());
            assert!(wrapped.line_count() > 1);
            if unbroken_control {
                assert!(ordinary.ink_bounds().size.width > width + 2.);
                assert!(wrapped.line_count() > ordinary.line_count());
            }
            let boundaries: Vec<_> = source
                .grapheme_indices(true)
                .map(|(i, _)| i)
                .chain([source.len()])
                .collect();
            assert!(
                wrapped.ink_bounds().size.width <= width + 2.,
                "{:?} at {width}",
                wrapped.ink_bounds()
            );
            let mut end = 0;
            for line in 0..wrapped.line_count() {
                let range = wrapped.line_range(line);
                assert_eq!(range.start, end);
                assert!(source.is_char_boundary(range.start) && source.is_char_boundary(range.end));
                assert!(boundaries.contains(&range.start) && boundaries.contains(&range.end));
                end = range.end;
            }
            assert_eq!(end, source.len());
            let items = [StyledLayoutItem::text(source.clone(), Default::default())];
            let styled = engine.layout_styled_items_with_options(
                &items,
                &style,
                width,
                opts,
                Direction::Ltr,
            );
            assert_eq!(styled.line_count(), wrapped.line_count());
            assert!(styled.ink_bounds().size.width <= width + 2.);
            let inert = engine.layout_with_paragraph_options(
                &source,
                &style,
                width,
                Default::default(),
                Direction::Ltr,
            );
            assert_eq!(inert.ink_bounds(), ordinary.ink_bounds());
        }
    }
}

#[test]
fn wrap_mode_changes_both_geometry_and_paint_cache_identity() {
    let style = TextStyle::plain(14., Color::rgb(0, 0, 0));
    let normal = ShapingKey::new(&style, &ParagraphOptions::default(), Direction::Ltr);
    let wrapping = ShapingKey::new(
        &style,
        &(openapp_text::ParagraphOptions::default())
            .with_overflow_wrap(openapp_text::OverflowWrap::Anywhere),
        Direction::Ltr,
    );
    assert_ne!(normal, wrapping);
    assert_ne!(
        normal.paint_cache_key("long_token", 100.),
        wrapping.paint_cache_key("long_token", 100.)
    );
}
