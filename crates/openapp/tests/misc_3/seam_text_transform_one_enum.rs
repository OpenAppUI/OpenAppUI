//! tt-1 — ONE `TextTransform` enum, and the umbrella exports the one
//! `Styled::text_transform` accepts.
//!
//! Before tt-1 the workspace carried two hand-mirrored enums with identical
//! variants: `openapp_style::TextTransform` (the cascaded `Styled` property)
//! and `openapp_text::TextTransform` (which owned `apply`). The umbrella
//! re-exported ONLY the text one, so
//! `text("x").text_transform(openapp::TextTransform::Uppercase)` was a type
//! mismatch and the enum the trait accepts was unreachable from `openapp::`.
//!
//! RED at the base: `openapp::TextTransform` is a different type from
//! `openapp_style::TextTransform`, and `openapp-text` defines a second enum.

use std::any::TypeId;
use std::fs;
use std::path::{Path, PathBuf};

/// The umbrella name resolves to the enum the `Styled` property is typed by.
#[test]
fn umbrella_text_transform_is_the_styled_property_enum() {
    assert_eq!(
        TypeId::of::<openapp::TextTransform>(),
        TypeId::of::<openapp_style::TextTransform>(),
        "`openapp::TextTransform` is `{}`, but `Styled::text_transform` takes \
         `openapp_style::TextTransform`: an umbrella-only app cannot name the \
         enum the trait accepts",
        std::any::type_name::<openapp::TextTransform>(),
    );
}

/// Consumer story, umbrella paths only: the umbrella enum feeds the `Styled`
/// builder, and the prelude brings `apply` (`TextTransformExt`) into scope.
/// Before tt-1 the builder line did not type-check.
#[test]
fn umbrella_enum_feeds_styled_and_the_prelude_brings_apply() {
    // Type-checked, not run: widgets are built inside an app session.
    fn styled_builder_accepts_the_umbrella_enum() -> openapp::Text {
        use openapp::Styled;
        openapp::text("x").text_transform(openapp::TextTransform::Uppercase)
    }
    let _ = styled_builder_accepts_the_umbrella_enum as fn() -> openapp::Text;

    use openapp::prelude::*;
    assert_eq!(TextTransform::Uppercase.apply("straße"), "STRASSE");
    assert!(matches!(
        TextTransform::None.apply("verbatim"),
        std::borrow::Cow::Borrowed("verbatim")
    ));
}

/// **tt-3** — the model↔display map is reachable from the umbrella root and
/// the prelude as the text crate's own types, so an editor built on the
/// umbrella alone maps offsets through the same map the framework editors use.
/// RED before: `openapp::DisplayMap` / `openapp::DisplayFold` did not resolve.
#[test]
fn umbrella_reaches_the_display_map() {
    assert_eq!(
        TypeId::of::<openapp::DisplayMap>(),
        TypeId::of::<openapp_text::DisplayMap>()
    );
    assert_eq!(
        TypeId::of::<openapp::DisplayFold>(),
        TypeId::of::<openapp_text::DisplayFold>()
    );
    use openapp::prelude::*;
    let map = DisplayMap::new("straße", DisplayFold::Case(TextTransform::Uppercase));
    assert_eq!(map.display(), "STRASSE");
    assert_eq!(map.to_model(map.to_display(6)), 6);
}

/// `crates/` of this workspace.
pub(crate) fn workspace_crates_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    dir.canonicalize().expect("canonicalize crates/")
}

/// Every source line under `crates/*/src` whose code (comments blanked by the
/// one lexer) satisfies `hit`, as `crates/<path>:<line>`. Shared with the td-1 witness.
pub(crate) fn scan_crate_sources(crates_dir: &Path, hit: impl Fn(&str) -> bool) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    let mut files = Vec::new();
    for krate in fs::read_dir(crates_dir).expect("read crates/").flatten() {
        walk(&krate.path().join("src"), &mut files);
    }
    files.sort();

    let mut found = Vec::new();
    for file in files {
        let src = fs::read_to_string(&file).expect("read source file");
        for (i, line) in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            if hit(line) {
                let rel = file.strip_prefix(crates_dir).unwrap_or(&file);
                let rel = rel.to_string_lossy().replace('\\', "/");
                found.push(format!("crates/{rel}:{}", i + 1));
            }
        }
    }
    found
}

/// Every `enum <name>` item under `crates/*/src`, as `file:line`.
pub(crate) fn enum_definitions(crates_dir: &Path, name: &str) -> Vec<String> {
    scan_crate_sources(crates_dir, |code| {
        let code = code.trim_start();
        let code = code.strip_prefix("pub ").unwrap_or(code);
        let code = code.strip_prefix("pub(crate) ").unwrap_or(code);
        code.strip_prefix("enum ")
            .and_then(|rest| rest.strip_prefix(name))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '{', '<']))
    })
}

/// Exactly one definition in the workspace, and it is the style layer's.
#[test]
fn exactly_one_text_transform_enum_in_the_workspace() {
    let found = enum_definitions(&workspace_crates_dir(), "TextTransform");
    let only_style = found.len() == 1 && found[0].starts_with("crates/openapp-style/src/style.rs:");
    assert!(
        only_style,
        "expected ONE `enum TextTransform`, in crates/openapp-style/src/style.rs \
         (the cascaded `Styled` property); found {}:\n  {}\nA second enum is a \
         hand-kept mirror the `Styled` builder does not accept",
        found.len(),
        found.join("\n  "),
    );
}

/// Discriminator control: the scan sees a planted mirror and ignores a
/// commented-out one, so a weakened detector fails here.
#[test]
fn detector_sees_a_planted_mirror_enum() {
    let root = std::env::temp_dir().join(format!("tt1_enum_scan_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let write = |rel: &str, body: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    };
    write("a/src/lib.rs", "pub enum TextTransform {\n    None,\n}\n");
    write(
        "b/src/deep/mod.rs",
        "// pub enum TextTransform { None }\nenum TextTransform { None }\n",
    );
    write("c/src/lib.rs", "pub enum TextTransformKind { None }\n");

    let found = enum_definitions(&root, "TextTransform");
    let _ = fs::remove_dir_all(&root);
    assert_eq!(
        found,
        vec![
            "crates/a/src/lib.rs:1".to_owned(),
            "crates/b/src/deep/mod.rs:2".to_owned()
        ],
    );
}
