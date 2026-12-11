//! td-1 — ONE `TextDecoration` enum: the text engine shapes with the enum the
//! `Styled` property carries, and the umbrella exports it.
//!
//! Before td-1 `openapp_style::TextDecoration` (the cascaded `Styled`
//! property) and `openapp_text::TextDecoration` (the `TextStyle.decoration`
//! shaping input) were two enums with identical variants, joined by a
//! hand-written variant bridge in each of the four text editors. The umbrella
//! re-exported only the text one, which `Styled::text_decoration` does not
//! accept.
//!
//! RED at the base: the umbrella and `TextStyle.decoration` name a different
//! type from `openapp_style::TextDecoration`, `openapp-text` defines a second
//! enum, and the four bridges exist.

use std::any::TypeId;
use std::fs;
use std::path::Path;

use super::seam_text_transform_one_enum::{
    enum_definitions, scan_crate_sources, workspace_crates_dir,
};

fn type_id_of<T: 'static>(_: &T) -> TypeId {
    TypeId::of::<T>()
}

/// The umbrella name resolves to the enum the `Styled` property is typed by.
#[test]
fn umbrella_text_decoration_is_the_styled_property_enum() {
    assert_eq!(
        TypeId::of::<openapp::TextDecoration>(),
        TypeId::of::<openapp_style::TextDecoration>(),
        "`openapp::TextDecoration` is `{}`, but `Styled::text_decoration` takes \
         `openapp_style::TextDecoration`: an umbrella-only app cannot name the \
         enum the trait accepts",
        std::any::type_name::<openapp::TextDecoration>(),
    );
}

/// The text engine shapes with the same enum: `TextStyle.decoration` is typed
/// by it, and `openapp_text` re-exports it because it is a `TextStyle` field.
#[test]
fn text_style_decoration_is_the_styled_property_enum() {
    let style = openapp_text::TextStyle::plain(14.0, openapp::Color::rgb(0, 0, 0));
    assert_eq!(
        type_id_of(&style.decoration),
        TypeId::of::<openapp_style::TextDecoration>(),
        "`TextStyle.decoration` is `{}`, not `openapp_style::TextDecoration`: \
         every widget needs a variant bridge from the cascaded value",
        std::any::type_name_of_val(&style.decoration),
    );
    assert_eq!(
        TypeId::of::<openapp_text::TextDecoration>(),
        TypeId::of::<openapp_style::TextDecoration>(),
        "`openapp_text::TextDecoration` must be the style enum, re-exported",
    );
}

/// Consumer story, umbrella paths only: the umbrella enum feeds the `Styled`
/// builder AND a `TextStyle` with no conversion. Before td-1 the builder line
/// did not type-check.
#[test]
fn umbrella_enum_feeds_styled_and_text_style_unbridged() {
    // Type-checked, not run: widgets are built inside an app session.
    fn styled_builder_accepts_the_umbrella_enum() -> openapp::Text {
        use openapp::Styled;
        openapp::text("x").text_decoration(openapp::TextDecoration::Underline)
    }
    let _ = styled_builder_accepts_the_umbrella_enum as fn() -> openapp::Text;

    let cascaded: openapp::TextDecoration = openapp::TextDecoration::Strikethrough;
    let mut style = openapp::TextStyle::plain(14.0, openapp::Color::rgb(0, 0, 0));
    style.decoration = cascaded;
    assert_eq!(style.decoration, openapp::TextDecoration::Strikethrough);
}

/// Exactly one definition in the workspace, and it is the style layer's.
#[test]
fn exactly_one_text_decoration_enum_in_the_workspace() {
    let found = enum_definitions(&workspace_crates_dir(), "TextDecoration");
    let only_style = found.len() == 1 && found[0].starts_with("crates/openapp-style/src/style.rs:");
    assert!(
        only_style,
        "expected ONE `enum TextDecoration`, in crates/openapp-style/src/style.rs \
         (the cascaded `Styled` property); found {}:\n  {}\nA second enum is a \
         hand-kept mirror that needs a variant bridge at every use",
        found.len(),
        found.join("\n  "),
    );
}

/// Every line that bridges the two paths: names both crates' `TextDecoration`,
/// or defines a `map_text_decoration`.
fn decoration_bridges(crates_dir: &Path) -> Vec<String> {
    scan_crate_sources(crates_dir, |code| {
        (code.contains("openapp_style::TextDecoration")
            && code.contains("openapp_text::TextDecoration"))
            || code.contains("fn map_text_decoration")
    })
}

/// With one enum there is nothing to bridge.
#[test]
fn no_text_decoration_variant_bridge() {
    let found = decoration_bridges(&workspace_crates_dir());
    assert!(
        found.is_empty(),
        "{} line(s) bridge `openapp_style::TextDecoration` to \
         `openapp_text::TextDecoration`; with one enum the cascaded value is the \
         shaping value:\n  {}",
        found.len(),
        found.join("\n  "),
    );
}

/// Discriminator control for the bridge scan: a planted bridge is seen, a
/// line naming one path is not, and a commented-out bridge is not.
#[test]
fn detector_sees_a_planted_decoration_bridge() {
    let root = std::env::temp_dir().join(format!("td1_bridge_scan_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let write = |rel: &str, body: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    write(
        "a/src/lib.rs",
        "fn map_text_decoration(d: X) -> Y {\n    match d {\n        \
         openapp_style::TextDecoration::None => openapp_text::TextDecoration::None,\n    }\n}\n",
    );
    write(
        "b/src/lib.rs",
        "let d = openapp_style::TextDecoration::None;\n\
         // openapp_style::TextDecoration::None => openapp_text::TextDecoration::None\n",
    );

    let found = decoration_bridges(&root);
    let _ = fs::remove_dir_all(&root);
    assert_eq!(
        found,
        vec![
            "crates/a/src/lib.rs:1".to_owned(),
            "crates/a/src/lib.rs:3".to_owned()
        ],
    );
}
