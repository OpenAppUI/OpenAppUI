//! The platform family aliases (`monospace` → Menlo / Consolas, `Consolas` →
//! Menlo on macOS, …) follow the same rule as an app alias: a family that is
//! present — bundled in the collection the shaper uses, or a host family —
//! always shapes in its own face; the alias applies only to an absent family.
//!
//! The witness bundles a distinctive face (STIX Two Text) under the name
//! "Consolas", a name the platform alias table rewrites on at least one host,
//! and pins the family the shaper reports for a run that names "Consolas".

use openapp_paint::Color;
use openapp_text::{FontCollection, LaidOutParagraph, TextLayoutEngine, TextStyle};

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

fn stix() -> openapp_text::Font {
    openapp_text::Font::from_bytes(include_bytes!("../../test_fonts/STIXTwoText-Italic.otf"))
        .expect("fixture decodes")
}

#[test]
fn a_bundled_face_named_like_an_aliased_platform_family_shapes_itself() {
    openapp_test_worker::on_main(|| {
        let face = stix();
        let family = face.family_name();
        let mut fc = FontCollection::new();
        fc.register_font(&face, "Consolas");
        let engine = TextLayoutEngine::with_font_collection(fc);
        let families = shape(&engine, "abc", "Consolas").font_families();
        assert_eq!(
            families,
            std::slice::from_ref(&family),
            "a run that names the bundled \"Consolas\" shapes in that bundled face ({family}), \
             not in a platform substitute"
        );
    });
}

#[test]
fn a_bundled_face_named_like_an_aliased_generic_shapes_itself() {
    openapp_test_worker::on_main(|| {
        let face = stix();
        let family = face.family_name();
        let mut fc = FontCollection::new();
        fc.register_font(&face, "monospace");
        let engine = TextLayoutEngine::with_font_collection(fc);
        let families = shape(&engine, "abc", "monospace").font_families();
        assert_eq!(
            families,
            std::slice::from_ref(&family),
            "a run that names the bundled \"monospace\" shapes in that bundled face ({family})"
        );
    });
}
