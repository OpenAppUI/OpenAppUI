//! Native missing-glyph diagnostics survive real paragraph-cache hits.
use super::*;
#[test]
fn missing_font_diagnostics_survive_native_cache_hits_and_indent_relayout() {
    let manager = openapp_paint::__private::default_font_manager();
    let face = manager
        .legacy_make_typeface(None, skia_safe::FontStyle::default())
        .expect("native platform face");
    assert_eq!(
        face.unichar_to_glyph(0xF0000),
        0,
        "fixture face has no private-use glyph"
    );
    let mut provider = skia_safe::textlayout::TypefaceFontProvider::new();
    provider.register_typeface(face, Some("NativeFontPolicyTest"));
    let mut collection = skia_safe::textlayout::FontCollection::new();
    collection.set_asset_font_manager(skia_safe::FontMgr::from(provider));
    collection.disable_font_fallback();
    let mut engine = TextLayoutEngine::new();
    engine.font_collection.skia = collection;
    engine.font_collection.fallback = None;
    let mut style = TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0));
    style.font_family = "NativeFontPolicyTest".into();
    for (width, first_line) in [(120.0, 0.0), (180.0, 0.0), (180.0, -20.0), (180.0, 20.0)] {
        let mut paragraph = engine.layout_with_paragraph_options(
            "missing \u{f0000}",
            &style,
            width,
            ParagraphOptions {
                first_line,
                ..Default::default()
            },
            crate::LayoutDirection::Ltr,
        );
        assert_eq!(paragraph.unresolved_codepoints(), &['\u{f0000}']);
        assert_eq!(paragraph.native_mut().unwrap().unresolved_glyphs(), Some(1));
    }
    assert!(
        engine.font_collection.paragraph_cache_mut().count() > 0,
        "real native cache was populated"
    );
}
