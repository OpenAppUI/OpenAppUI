//! FontCollection coverage after W7-10's owner-approved validated-font door.
//! The independent Skia predicate is retained for both valid and rejected data;
//! Font::from_bytes owns typed rejection, and register_font accepts only a valid face.
//! Default/new parity and the complete custom fallback-chain consumer remain exercised.

use openapp_text::FontCollection;

fn host_font_bytes() -> Option<Vec<u8>> {
    let candidates = [
        "/System/Library/Fonts/Geneva.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/System/Library/Fonts/Apple Braille.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ];
    let mgr = skia_safe::FontMgr::new();
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let data = skia_safe::Data::new_copy(&bytes);
            if mgr.new_from_data(data.clone(), None).is_some() {
                return Some(bytes);
            }
        }
    }
    None
}

#[test]
fn font_decode_rejected_bytes_reports_error_without_panic() {
    let bytes: &[u8] = b"not a ttf";

    let data = skia_safe::Data::new_copy(bytes);
    let mgr = skia_safe::FontMgr::new();
    assert!(
        mgr.new_from_data(data.clone(), None).is_none(),
        "premise: Skia FontMgr must reject {:?} so Font::from_bytes takes \
         the typed rejected-bytes path",
        bytes
    );

    openapp_text::Font::from_bytes(bytes).expect_err("invalid font is rejected");

    openapp_text::Font::from_bytes(bytes).expect_err("invalid font is rejected");
    openapp_text::Font::from_bytes(b"").expect_err("invalid font is rejected");
    openapp_text::Font::from_bytes(&[0x00, 0x01, 0x02, 0x03])
        .expect_err("invalid font is rejected");
}

#[test]
fn register_font_valid_bytes_register_without_panic() {
    let Some(bytes) = host_font_bytes() else {
        eprintln!(
            "skipping font decoding/registration valid-bytes: host has no readable + \
             parseable system font file (fontless / non-macOS CI)"
        );
        return;
    };

    let data = skia_safe::Data::new_copy(&bytes);
    let mgr = skia_safe::FontMgr::new();
    assert!(
        mgr.new_from_data(data.clone(), None).is_some(),
        "premise: Skia FontMgr must accept the real host font bytes so \
         font decoding/registration takes the success (insert) arm"
    );

    let font = openapp_text::Font::from_bytes(&bytes).expect("fixture font decodes");
    let mut fc = FontCollection::new();
    fc.register_font(&font, "BundledTestFamily");

    fc.register_font(&font, "BundledTestFamily");

    fc.register_font(&font, "BundledTestFamily2");
}

#[test]
fn default_constructs_empty_usable_collection_like_new() {
    let mut from_default: FontCollection = Default::default();
    let mut from_new = FontCollection::new();

    from_default.set_fallback_chain(0x0600..=0x06FF, &["SF Arabic", "Geeza Pro"]);
    from_new.set_fallback_chain(0x0600..=0x06FF, &["SF Arabic", "Geeza Pro"]);
    from_default.set_default_fallback(&["SF Pro Text", "Helvetica"]);
    from_new.set_default_fallback(&["SF Pro Text", "Helvetica"]);

    openapp_text::Font::from_bytes(b"not a ttf").expect_err("invalid font is rejected");
    openapp_text::Font::from_bytes(b"not a ttf").expect_err("invalid font is rejected");

    assert_eq!(
        from_default.resolve_for_locale(0x41, &openapp_geo::Locale::EN_US),
        from_new.resolve_for_locale(0x41, &openapp_geo::Locale::EN_US),
        "default/new fallback parity"
    );
    if let Some(bytes) = host_font_bytes() {
        let data = skia_safe::Data::new_copy(&bytes);
        let mgr = skia_safe::FontMgr::new();
        assert!(
            mgr.new_from_data(data.clone(), None).is_some(),
            "premise: real host font bytes parse, so the \
             default()-constructed collection's font decoding/registration takes the \
             success arm"
        );
        from_default.register_font(
            &openapp_text::Font::from_bytes(&bytes).expect("fixture font decodes"),
            "DefaultBundled",
        );
        from_new.register_font(
            &openapp_text::Font::from_bytes(&bytes).expect("fixture font decodes"),
            "DefaultBundled",
        );
    }
}

#[test]
fn custom_fallback_chain_construct_and_consume_without_panic() {
    let mut fc = FontCollection::with_default_chain();

    fc.set_fallback_chain(0x0600..=0x07BF, &["MyArabicFont", "SF Arabic", "Geeza Pro"]);

    fc.set_fallback_chain(0xE000..=0xF8FF, &["MyPrivateUseFont"]);
    fc.set_fallback_chain(0x2200..=0x22FF, &[]);

    fc.set_default_fallback(&["BrandFont", "SF Pro Text"]);
    fc.set_default_fallback(&[]);

    let _engine = openapp_text::TextLayoutEngine::with_font_collection(fc);

    let mut scratch = FontCollection::new();
    scratch.set_fallback_chain(0x0000..=0x007F, &["AsciiFont"]);
    scratch.set_default_fallback(&["FallbackFont"]);
    let _engine2 = openapp_text::TextLayoutEngine::with_font_collection(scratch);
}
