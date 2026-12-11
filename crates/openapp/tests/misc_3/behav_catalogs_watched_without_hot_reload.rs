//! api-host-neutral: `Catalogs::Watched` exists on every feature set. Without
//! the `hot-reload` feature `WidgetApp::translations` loads the directory
//! ONCE (the documented no-op watcher) instead of watching it.
//!
//! The umbrella's own test targets always build with `hot-reload` on
//! (its dev-dependencies unify the feature), so the feature-off body cannot be
//! RUN here; it is pinned by source presence, the w5-85 way, and the variant's
//! feature-free shape is asserted directly. The watched path itself is
//! covered by the w5-85 disk legs.
#![forbid(unsafe_code)]

use openapp::Catalogs;
use openapp_geo::Locale;

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=shape; mechanism=Catalogs::watched constructs the Watched variant on every feature set and the enum is non_exhaustive
#[test]
fn watched_constructs_the_variant_on_every_feature_set() {
    let catalogs = Catalogs::watched("/tmp/catalogs", [locale("en-US"), locale("de")]);
    match catalogs {
        Catalogs::Watched { dir, locales, .. } => {
            assert_eq!(dir, std::path::PathBuf::from("/tmp/catalogs"));
            assert_eq!(locales, vec![locale("en-US"), locale("de")]);
        }
        Catalogs::Static(_) => panic!("watched() must build the Watched variant"),
        _ => panic!("an unknown Catalogs variant"),
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm; mechanism=the feature-off translations body loads a Watched directory once through FluentTranslator::from_layers + install_translator, under cfg(not(feature = "hot-reload")), and the enum carries #[non_exhaustive] with no cfg on Watched
#[test]
fn the_feature_off_translations_arm_loads_the_directory_once() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/widget_app.rs"),
    )
    .expect("read widget_app.rs");
    let body = src
        .split("pub fn translations<'a>")
        .nth(1)
        .expect("WidgetApp::translations");
    let off = body
        .split("#[cfg(not(feature = \"hot-reload\"))]")
        .nth(1)
        .expect("[api-host-neutral] translations has no feature-off arm for Catalogs::Watched");
    let arm = off.split("};").next().unwrap_or("");
    assert!(
        arm.contains("Catalogs::Watched { dir, locales } =>")
            && arm.contains("FluentTranslator::from_layers(")
            && arm.contains("install_translator("),
        "[api-host-neutral] the feature-off arm must load the directory once through \
         FluentTranslator::from_layers and install it; got:\n{arm}"
    );
    let decl = src
        .split("pub enum Catalogs<'a>")
        .next()
        .expect("the Catalogs declaration");
    let attrs: String = decl.lines().rev().take(3).collect::<Vec<_>>().join("\n");
    assert!(
        attrs.contains("#[non_exhaustive]"),
        "[api-host-neutral] Catalogs must be #[non_exhaustive]; attrs:\n{attrs}"
    );
    let variants = src
        .split("pub enum Catalogs<'a> {")
        .nth(1)
        .and_then(|r| r.split("\n}\n").next())
        .expect("enum body");
    assert!(
        !variants.contains("#[cfg("),
        "[api-host-neutral] no Catalogs variant may be cfg-gated:\n{variants}"
    );
}
