//! **style-one-storage — one storage and one resolver behind `Styled` and
//! `Styleable` (source shape).**
//!
//! The card's structure, pinned where it lives:
//!
//! * `MaybeSignal` is defined in openapp-signals (openapp-widget re-exports
//!   it);
//! * `StyleProps` is defined in openapp-style and declares every `Style`
//!   field plus `cursor` — it is the per-STATE declaration;
//! * `StyleSlots` is generic, `StyleSlots<S = Style>` (the stock pack stays
//!   `StyleSlots<Style>`, widgets store `StyleSlots<StyleProps>`);
//! * no widget stores a bare `StyleProps` beside its slots — the property
//!   builders write the declared base slot;
//! * `Styled` has exactly one impl: the blanket over `Styleable`;
//! * the second resolver and the property readers are gone
//!   (`resolve_styled_slots`, `fold_reset_props_into_pack`, `resolve_reset`,
//!   `resolve_inherited`);
//! * the text family no longer re-applies the reading scale to a declared
//!   `font_size` itself (the one resolver scales it once).
//!
//! Production source only: each file up to its first `#[cfg(test)]`, `//`
//! comments stripped. No exemption list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `(path, production text)` for every `.rs` under `crates/<krate>/src`, cut
/// at the first `#[cfg(test)]`, `//` comments stripped. Files named `*tests.rs`
/// are test modules and skipped.
fn production(krate: &str) -> Vec<(String, String)> {
    let root = crates_dir().join(krate).join("src");
    let mut files = Vec::new();
    walk(&root, &mut files);
    files
        .into_iter()
        .filter(|p| {
            !p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.ends_with("tests"))
        })
        .map(|p| {
            let src = fs::read_to_string(&p).expect("read source");
            let mut text = String::new();
            for line in xtask::walk::lex(&src)
                .expect("source-presence input must lex")
                .without_comments()
                .lines()
            {
                if line.trim() == "#[cfg(test)]" {
                    break;
                }
                text.push_str(line);
                text.push('\n');
            }
            let rel = p
                .strip_prefix(crates_dir())
                .unwrap_or(&p)
                .display()
                .to_string();
            (rel, text)
        })
        .collect()
}

const WIDGET_CRATES: [&str; 4] = [
    "openapp-style",
    "openapp-widget",
    "openapp-widgets",
    "openapp",
];

/// Whole-identifier occurrences of `name` in `text`.
fn mentions(text: &str, name: &str) -> bool {
    let b = text.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut from = 0;
    while let Some(off) = text[from..].find(name) {
        let at = from + off;
        from = at + 1;
        let before = at.checked_sub(1).map(|i| b[i]);
        let after = b.get(at + name.len()).copied();
        if !before.is_some_and(ident) && !after.is_some_and(ident) {
            return true;
        }
    }
    false
}

#[test]
fn maybe_signal_is_defined_in_openapp_signals() {
    let in_signals = production("openapp-signals")
        .iter()
        .any(|(_, t)| t.contains("pub struct MaybeSignal<"));
    let in_widget: Vec<String> = production("openapp-widget")
        .into_iter()
        .filter(|(_, t)| t.contains("enum MaybeSignal<") || t.contains("struct MaybeSignal<"))
        .map(|(p, _)| p)
        .collect();
    assert!(
        in_signals && in_widget.is_empty(),
        "`MaybeSignal` must be defined in openapp-signals (defined there: {in_signals}; \
         still defined in openapp-widget: {in_widget:?})"
    );
}

#[test]
fn style_props_is_the_per_state_declaration_in_openapp_style() {
    let root = crates_dir().join("openapp-style/src");
    let schema = std::fs::read_to_string(root.join("style_fields.rs")).expect("live style schema");
    let owner = std::fs::read_to_string(root.join("style.rs")).expect("live Style emitter");
    let props =
        std::fs::read_to_string(root.join("style_props.rs")).expect("live StyleProps emitter");
    let style_fields: Vec<_> = style_schema_source::generated_fields(&owner, &schema, "Style")
        .expect("live Style declaration and its schema must agree")
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    assert!(
        style_fields.len() >= 18,
        "harness control: {style_fields:?}"
    );
    let props_fields = Some(
        style_schema_source::generated_fields(&props, &schema, "StyleProps")
            .expect("live StyleProps declaration and its schema must agree")
            .into_iter()
            .map(|(name, _, _)| name)
            .collect::<Vec<_>>(),
    );
    let elsewhere: Vec<String> = ["openapp-widget", "openapp-widgets", "openapp"]
        .into_iter()
        .flat_map(production)
        .filter(|(_, t)| t.contains("pub struct StyleProps"))
        .map(|(p, _)| p)
        .collect();
    let Some(props_fields) = props_fields else {
        panic!("`StyleProps` must be defined in openapp-style (defined in: {elsewhere:?})");
    };
    assert!(
        elsewhere.is_empty(),
        "a second `StyleProps` definition: {elsewhere:?}"
    );
    let missing: Vec<String> = style_fields
        .into_iter()
        .chain(std::iter::once("cursor".to_string()))
        .filter(|f| !props_fields.contains(f))
        .collect();
    assert!(
        missing.is_empty(),
        "`StyleProps` must declare every `Style` field plus `cursor`; missing: {missing:?}"
    );
}

#[test]
fn style_slots_is_generic_over_the_declaration() {
    let generic = production("openapp-style")
        .iter()
        .any(|(_, t)| t.contains("pub struct StyleSlots<S = Style>"));
    assert!(
        generic,
        "`StyleSlots` must be `StyleSlots<S = Style>`: the stock pack stays \
         `StyleSlots<Style>`, a widget stores `StyleSlots<StyleProps>`"
    );
}

/// A struct field typed `StyleProps` (bare, or path-qualified) in widget code:
/// the property builders must write the declared BASE slot instead.
#[test]
fn no_widget_stores_style_props_beside_its_slots() {
    let mut offenders = Vec::new();
    for krate in ["openapp-widget", "openapp-widgets", "openapp"] {
        for (path, text) in production(krate) {
            for (n, line) in text.lines().enumerate() {
                let t = line.trim();
                let Some((lhs, ty)) = t.split_once(':') else {
                    continue;
                };
                let lhs = lhs
                    .trim()
                    .trim_start_matches("pub(crate) ")
                    .trim_start_matches("pub ");
                let is_field = !lhs.is_empty()
                    && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && t.ends_with(',');
                let ty = ty.trim().trim_end_matches(',').trim();
                let bare = ty
                    .rsplit("::")
                    .next()
                    .is_some_and(|last| last == "StyleProps");
                if is_field && bare {
                    offenders.push(format!("{path}:{}: `{t}`", n + 1));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget field(s) store a bare `StyleProps` — store `StyleSlots<StyleProps>` \
         (the properties are its base slot):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn styled_is_one_blanket_over_styleable() {
    let mut impls = Vec::new();
    for krate in WIDGET_CRATES {
        for (path, text) in production(krate) {
            for (n, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.starts_with("impl") && t.contains("Styled for ") {
                    impls.push(format!("{path}:{}: `{t}`", n + 1));
                }
            }
        }
    }
    let blanket =
        impls.len() == 1 && impls[0].contains("Styleable") && impls[0].contains("Styled for T");
    assert!(
        blanket,
        "`Styled` must have exactly one impl, the blanket `impl<T: Styleable> Styled for T`; \
         found {}:\n  {}",
        impls.len(),
        impls.join("\n  ")
    );
}

#[test]
fn the_second_resolver_and_the_property_readers_are_gone() {
    let mut offenders = Vec::new();
    for krate in WIDGET_CRATES {
        for (path, text) in production(krate) {
            for name in [
                "resolve_styled_slots",
                "fold_reset_props_into_pack",
                "resolve_reset",
                "resolve_inherited",
            ] {
                if mentions(&text, name) {
                    offenders.push(format!("{path}: `{name}`"));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} use(s) of a retired resolver path — resolve through the one resolver \
         (`resolve_style_slots` over `StyleSlots<StyleProps>`):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn the_text_family_does_not_rescale_a_declared_font_size() {
    let mut offenders = Vec::new();
    for (path, text) in production("openapp-widgets") {
        let file = Path::new(&path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if ![
            "text.rs",
            "text_field.rs",
            "text_area.rs",
            "rich_text_field.rs",
            "rich_text_area.rs",
        ]
        .contains(&file.as_str())
        {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            if line.contains("text_scale") {
                offenders.push(format!("{path}:{}: `{}`", n + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} per-widget reading-scale read(s) — a declared `font_size` enters the one \
         resolver's base cascade, which scales it once:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[path = "../../../openapp-style/tests/support/style_schema_source.rs"]
mod style_schema_source;

#[test]
fn generated_declaration_reader_rejects_missing_emitters_rows_and_literal_decoys() {
    let root = crates_dir().join("openapp-style/src");
    let owner = std::fs::read_to_string(root.join("style.rs")).unwrap();
    let props = std::fs::read_to_string(root.join("style_props.rs")).unwrap();
    let schema = std::fs::read_to_string(root.join("style_fields.rs")).unwrap();
    assert!(style_schema_source::generated_fields(&owner, &schema, "Style").is_ok());
    assert!(style_schema_source::generated_fields(&props, &schema, "StyleProps").is_ok());
    for broken in [
        String::new(),
        schema.replace("(color:", "(missing_color:"),
        schema.replace("resolve copy;", "resolve unknown;"),
        format!("// {schema:?}\nconst DECOY: &str = {schema:?};"),
    ] {
        assert!(style_schema_source::generated_fields(&owner, &broken, "Style").is_err());
    }
    for broken in [
        String::new(),
        owner.replace("declare_style;", "missing_callback;"),
        owner.replace("Option<$decl>", "Option<f32>"),
        format!("// {owner:?}\nconst DECOY: &str = {owner:?};"),
    ] {
        assert!(style_schema_source::generated_fields(&broken, &schema, "Style").is_err());
    }
    let wrong = props.replace("Option<MaybeSignal<$decl>>", "Option<$decl>");
    assert_ne!(wrong, props);
    assert!(style_schema_source::generated_fields(&wrong, &schema, "StyleProps").is_err());
}
