//! G163: public glyph paint preserves vector text construction and native metrics.
#![cfg(feature = "skia")]
use openapp_geo::LayoutDirection;
use openapp_paint::{Color, Font, GlyphPaint, Painter, Paragraph, Stroke};
use openapp_text::{
    FontCollection, LaidOutParagraph, RichStyle, StyledString, TextLayoutEngine, TextStyle,
};
use std::sync::Arc;
fn engine() -> TextLayoutEngine {
    let mut fonts = FontCollection::new();
    fonts.register_font(
        &Font::from_bytes(include_bytes!("../../test_fonts/NotoSerif-Regular.ttf")).unwrap(),
        "G163PaintFace",
    );
    TextLayoutEngine::with_font_collection(fonts)
}
fn style(paint: GlyphPaint) -> TextStyle {
    let mut style = TextStyle::plain(48.0, Color::rgb(0, 0, 0));
    style.font_family = "G163PaintFace".into();
    style.glyph_paint = paint;
    style
}
fn shaped(engine: &TextLayoutEngine, paint: GlyphPaint) -> LaidOutParagraph {
    engine.layout("OOOO", &style(paint), f32::INFINITY, LayoutDirection::Ltr)
}
fn pixels(warm: Option<LaidOutParagraph>, target: LaidOutParagraph) -> Vec<u8> {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter, with_test_canvas};
    let info = skia_safe::ImageInfo::new_n32_premul((240, 96), None);
    let mut painter = build_test_painter(skia_safe::surfaces::raster(&info, None, None).unwrap());
    let origin = openapp_geo::space::Point::new(12.0, 12.0);
    if let Some(warm) = warm {
        painter.draw_paragraph_cached(Arc::from(Box::new(warm) as Box<dyn Paragraph>), origin);
    }
    with_test_canvas(&mut painter, |canvas| {
        canvas.clear(skia_safe::Color::WHITE);
    });
    painter.draw_paragraph_cached(Arc::from(Box::new(target) as Box<dyn Paragraph>), origin);
    let mut surface = drain_test_painter(painter).unwrap();
    surface
        .image_snapshot()
        .peek_pixels()
        .unwrap()
        .bytes()
        .unwrap()
        .to_vec()
}
fn ink(pixels: &[u8]) -> usize {
    pixels
        .chunks_exact(4)
        .filter(|px| px[0] < 180 || px[1] < 180 || px[2] < 180)
        .count()
}
#[test]
fn cowriter_glyph_outline_keeps_advances_and_baseline_but_expands_ink() {
    let engine = engine();
    let filled = shaped(&engine, GlyphPaint::FILL);
    let both = shaped(
        &engine,
        GlyphPaint::fill_and_stroke(Stroke::default().with_width(3.0)).unwrap(),
    );
    assert_eq!(filled.intrinsic_size(), both.intrinsic_size());
    assert_eq!(filled.first_baseline(), both.first_baseline());
    let (a, b) = (filled.ink_bounds(), both.ink_bounds());
    assert!(
        b.size.width > a.size.width && b.size.height > a.size.height,
        "stroked ink must not be clipped to fill bounds"
    );
    assert!(ink(&pixels(None, both)) > ink(&pixels(None, filled)));
}
#[test]
fn cowriter_fraction_and_bold_outline_widths_are_distinct_cached_vector_programs() {
    let engine = engine();
    let small = GlyphPaint::fill_and_stroke(Stroke::default().with_width(0.3)).unwrap();
    let bold = GlyphPaint::fill_and_stroke(Stroke::default().with_width(0.5)).unwrap();
    let reference = pixels(None, shaped(&engine, bold));
    assert!(
        reference != pixels(None, shaped(&engine, small)),
        "0.3 and 0.5 outline inputs must produce distinct ink"
    );
    assert!(
        reference == pixels(Some(shaped(&engine, small)), shaped(&engine, bold)),
        "the existing cache must fingerprint the entire glyph paint recipe"
    );
}
#[test]
fn cowriter_stroke_only_and_filled_text_have_distinct_native_ink() {
    let engine = engine();
    let outline = GlyphPaint::stroke(Stroke::default().with_width(0.5)).unwrap();
    let stroke = pixels(None, shaped(&engine, outline));
    let fill = pixels(None, shaped(&engine, GlyphPaint::FILL));
    assert!(ink(&stroke) > 0);
    assert!(
        ink(&stroke) < ink(&fill),
        "Stroke must not silently become FillAndStroke"
    );
}
#[test]
fn cowriter_rich_glyph_paint_uses_resolved_run_color_and_existing_shaper() {
    let engine = engine();
    let paint = GlyphPaint::fill_and_stroke(Stroke::default().with_width(0.5)).unwrap();
    let red = Color::rgb(190, 20, 30);
    let mut plain = style(paint);
    plain.color = red;
    let source = StyledString::with_text("OOOO", RichStyle::plain().with_color(Some(red)));
    let a = engine.layout("OOOO", &plain, f32::INFINITY, LayoutDirection::Ltr);
    let b = engine.layout_styled(&source, &style(paint), f32::INFINITY, LayoutDirection::Ltr);
    assert!(
        pixels(None, a) == pixels(None, b),
        "rich conversion must keep run color and the same glyph paint recipe"
    );
}
#[test]
fn cowriter_invalid_text_strokes_refuse_at_construction() {
    for width in [
        0.0,
        -1.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
    ] {
        assert!(GlyphPaint::stroke(Stroke::default().with_width(width)).is_none());
        assert!(GlyphPaint::fill_and_stroke(Stroke::default().with_width(width)).is_none());
    }
    assert!(GlyphPaint::stroke(
        Stroke::default().with_pattern(openapp_paint::StrokePattern::Dashed)
    )
    .is_none());
    assert_eq!(GlyphPaint::default(), GlyphPaint::FILL);
}
