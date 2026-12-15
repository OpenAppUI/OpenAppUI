//! G163: immutable text recordings cannot collide across actual font collections.
#![cfg(feature = "skia")]
use openapp_geo::LayoutDirection;
use openapp_paint::{
    test_support::{build_test_painter, drain_test_painter, with_test_canvas},
    Color, Font, Painter, Paragraph,
};
use openapp_text::{FontCollection, LaidOutParagraph, TextLayoutEngine, TextStyle};
use std::sync::Arc;
const MONO: &[u8] = include_bytes!("../../test_fonts/NotoSansMono-Regular.ttf");
const SERIF: &[u8] = include_bytes!("../../test_fonts/NotoSerif-Regular.ttf");
fn collection(bytes: &[u8]) -> FontCollection {
    let mut fonts = FontCollection::new();
    fonts.register_font(&Font::from_bytes(bytes).unwrap(), "G163SameAlias");
    fonts
}
fn paragraph(engine: &TextLayoutEngine) -> LaidOutParagraph {
    let mut style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    style.font_family = "G163SameAlias".into();
    engine.layout("iiiiiiii", &style, f32::INFINITY, LayoutDirection::Ltr)
}
fn pixels(warm: Option<LaidOutParagraph>, target: LaidOutParagraph) -> Vec<u8> {
    let info = skia_safe::ImageInfo::new_n32_premul((160, 56), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    let mut painter = build_test_painter(surface);
    let origin = openapp_geo::space::Point::new(4.0, 4.0);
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
#[test]
fn cowriter_distinct_explicit_collections_do_not_replay_another_members_glyphs() {
    let mono = TextLayoutEngine::with_font_collection(collection(MONO));
    let serif = TextLayoutEngine::with_font_collection(collection(SERIF));
    assert_ne!(
        paragraph(&mono).intrinsic_size(),
        paragraph(&serif).intrinsic_size()
    );
    assert_eq!(
        pixels(Some(paragraph(&mono)), paragraph(&serif)),
        pixels(None, paragraph(&serif)),
        "a cache hit must retain the exact face, not just its family alias"
    );
}
#[test]
fn cowriter_retained_default_engine_keeps_its_actual_font_install_provenance() {
    assert!(openapp_text::install_font_collection(&collection(MONO)));
    let old = TextLayoutEngine::new();
    assert!(openapp_text::install_font_collection(&collection(SERIF)));
    let current = TextLayoutEngine::new();
    assert_ne!(
        paragraph(&old).intrinsic_size(),
        paragraph(&current).intrinsic_size()
    );
    assert_eq!(
        pixels(Some(paragraph(&old)), paragraph(&current)),
        pixels(None, paragraph(&current)),
        "an old engine cannot stamp its retained faces with the newer install identity"
    );
}
