//! A [`FontCollection`]'s codepoint-range fallback chain, its catch-all chain
//! and its locale reach the shaper.
//!
//! The invariant: a family named by the chain that covers a codepoint is tried
//! for that codepoint before the platform's own fallback, on every entry point
//! that hands a collection to the shaper (an engine built with
//! [`TextLayoutEngine::with_font_collection`] and the app-wide
//! [`install_font_collection`]). Each shaping witness carries its own control:
//! the same text shaped without the chain must NOT come out in the chain's
//! face, so a green result can only come from the chain.

use openapp_geo::{Locale, Platform};
use openapp_paint::Color;
use openapp_text::{FontCollection, LaidOutParagraph, TextLayoutEngine, TextStyle};
use std::str::FromStr;

const ARABIC: &str = "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627}";

fn shape(engine: &TextLayoutEngine, text: &str, family: &str) -> LaidOutParagraph {
    let mut style = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    style.font_family = family.to_owned();
    engine.layout(
        text,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    )
}

/// The families that shape `text` when nothing but the platform fallback
/// covers it.
fn control_families(text: &str) -> Vec<String> {
    shape(&TextLayoutEngine::new(), text, "").font_families()
}

/// A host family that shapes the Arabic sample on its own and is not the face
/// the platform fallback picks for it. Every supported host ships more than
/// one Arabic-capable family (macOS: Geeza Pro, Al Bayan, Baghdad...; Windows:
/// Segoe UI, Tahoma, Arial...; Linux desktops: DejaVu Sans, Noto Naskh/Kufi).
fn second_arabic_family(control: &[String]) -> String {
    let engine = TextLayoutEngine::new();
    let preferred = [
        "Al Bayan",
        "Baghdad",
        "Damascus",
        "Geeza Pro",
        "Farah",
        "Tahoma",
        "Segoe UI",
        "Arial",
        "Times New Roman",
        "DejaVu Sans",
        "Noto Naskh Arabic",
        "Noto Kufi Arabic",
        "Noto Sans Arabic",
    ];
    let mut candidates: Vec<String> = preferred.iter().map(|s| (*s).to_owned()).collect();
    candidates.extend(openapp_text::available_font_families());
    candidates
        .into_iter()
        .find(|family| {
            !control.contains(family) && {
                let paragraph = shape(&engine, ARABIC, family);
                paragraph.unresolved_codepoints().is_empty()
                    && paragraph.font_families() == [family.clone()]
            }
        })
        .expect("the host must have an Arabic-capable family besides the platform fallback")
}

#[test]
fn arabic_block_chain_changes_the_face_that_shapes_arabic() {
    let control = control_families(ARABIC);
    let chosen = second_arabic_family(&control);
    assert!(
        !control.contains(&chosen),
        "control: the platform fallback did not pick {chosen}"
    );

    let mut fc = FontCollection::new();
    fc.set_fallback_chain(0x0600..=0x06FF, &[chosen.as_str()]);
    let engine = TextLayoutEngine::with_font_collection(fc);
    let paragraph = shape(&engine, ARABIC, "");
    assert_eq!(
        paragraph.font_families(),
        std::slice::from_ref(&chosen),
        "the Arabic block's chain ({chosen}) must shape the Arabic text; the platform fallback chose {control:?}"
    );
}

#[test]
fn chain_covers_only_its_own_range() {
    let control = control_families(ARABIC);
    let chosen = second_arabic_family(&control);
    let mut fc = FontCollection::new();
    // A chain for the Hebrew block says nothing about Arabic text.
    fc.set_fallback_chain(0x0590..=0x05FF, &[chosen.as_str()]);
    let engine = TextLayoutEngine::with_font_collection(fc);
    assert_eq!(shape(&engine, ARABIC, "").font_families(), control);
}

#[test]
fn catch_all_chain_reaches_the_shaper() {
    let control = control_families(ARABIC);
    let chosen = second_arabic_family(&control);
    let mut fc = FontCollection::new();
    fc.set_default_fallback(&[chosen.as_str()]);
    let engine = TextLayoutEngine::with_font_collection(fc);
    assert_eq!(
        shape(&engine, ARABIC, "").font_families(),
        std::slice::from_ref(&chosen),
        "a codepoint no range covers takes the catch-all chain ({chosen})"
    );
}

#[test]
fn installed_chain_only_collection_reaches_every_engine() {
    let control = control_families(ARABIC);
    let chosen = second_arabic_family(&control);
    let mut fc = FontCollection::new();
    fc.set_fallback_chain(0x0600..=0x06FF, &[chosen.as_str()]);
    assert!(
        openapp_text::install_font_collection(&fc),
        "a collection that carries only a fallback chain still has something to install"
    );
    assert_eq!(
        shape(&TextLayoutEngine::new(), ARABIC, "").font_families(),
        [chosen]
    );
}

/// Host-independent: the chain names a BUNDLED face, and the text is a
/// codepoint the requested bundled face lacks.
#[test]
fn bundled_chain_face_shapes_what_the_requested_face_lacks() {
    let sans =
        openapp_text::Font::from_bytes(include_bytes!("../../test_fonts/NotoSans-Regular.ttf"))
            .expect("fixture decodes");
    let stix =
        openapp_text::Font::from_bytes(include_bytes!("../../test_fonts/STIXTwoText-Italic.otf"))
            .expect("fixture decodes");
    let stix_family = stix.family_name();
    let collection = |chain: bool| {
        let mut fc = FontCollection::new();
        fc.register_font(&sans, "WitnessSans");
        fc.register_font(&stix, "WitnessStix");
        if chain {
            fc.set_fallback_chain(0x2400..=0x243F, &["WitnessStix"]);
        }
        fc
    };
    // U+2423 OPEN BOX: in STIX Two Text, not in Noto Sans.
    let text = "a\u{2423}b";
    let without = shape(
        &TextLayoutEngine::with_font_collection(collection(false)),
        text,
        "WitnessSans",
    );
    assert!(
        !without.font_families().contains(&stix_family),
        "control: without the chain the bundled {stix_family} face is never chosen ({:?})",
        without.font_families()
    );
    let with = shape(
        &TextLayoutEngine::with_font_collection(collection(true)),
        text,
        "WitnessSans",
    );
    let families = with.font_families();
    assert!(
        families.contains(&stix_family),
        "the chain's bundled face shapes U+2423: {families:?}"
    );
    assert!(
        families.contains(&sans.family_name()),
        "the requested face still shapes the Latin letters: {families:?}"
    );
}

#[test]
fn resolve_for_locale_reads_its_locale_argument() {
    let fc = FontCollection::platform_default(Platform::Windows);
    let ja = Locale::from_str("ja-JP").unwrap();
    let ko = Locale::from_str("ko-KR").unwrap();
    assert_eq!(fc.resolve_for_locale(0x4E00, &ja)[0], "Yu Gothic UI");
    assert_eq!(fc.resolve_for_locale(0x4E00, &ko)[0], "Malgun Gothic");
    assert_eq!(
        fc.resolve_for_locale(0x4E00, &Locale::EN_US)[0],
        "Microsoft YaHei UI"
    );
}

#[test]
fn locale_preference_does_not_stick_after_the_locale_changes() {
    let mut fc = FontCollection::platform_default(Platform::Windows);
    let authored = fc.resolve_for_locale(0x4E00, &Locale::EN_US).to_vec();
    fc.set_locale(&Locale::from_str("ko-KR").unwrap());
    fc.set_locale(&Locale::EN_US);
    assert_eq!(
        fc.resolve_for_locale(0x4E00, &Locale::EN_US).to_vec(),
        authored,
        "an English locale resolves the Han chain in its authored order"
    );
}
