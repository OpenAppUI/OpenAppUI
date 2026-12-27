//! The crate's rustdoc describes the code as it is: the platform readers the
//! hosts register, the precedence the resolver applies, the field counts of
//! the structs it names, the colour keys a style file accepts, and only the
//! theme roles and builder calls that exist.
//!
//! Source-presence over doc comments (`///`, `//!`), plus the theme token
//! table for the style-file example.

use std::path::Path;

fn read(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel))
        .expect("source file is readable")
}

fn lexed(source: &str) -> openapp_test_source::walk::Lexed {
    openapp_test_source::walk::lex(source).expect("source lexes")
}

/// The outer doc block of the item on the line at byte `at` of the code view.
fn doc_block_at(lexed: &openapp_test_source::walk::Lexed, at: usize) -> String {
    let line_start = lexed.code()[..at].rfind('\n').map_or(0, |n| n + 1);
    lexed
        .doc_before(line_start)
        .iter()
        .map(|c| c.text.trim())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The doc-comment block of the first item whose code contains `item`, read
/// through the one source lexer.
fn doc_above(source: &str, item: &str) -> String {
    let lexed = lexed(source);
    let at = lexed
        .code()
        .find(item)
        .unwrap_or_else(|| panic!("`{item}` is in its file"));
    doc_block_at(&lexed, at)
}

fn module_doc(source: &str) -> String {
    lexed(source)
        .comments()
        .filter(|c| c.kind == openapp_test_source::walk::CommentKind::InnerDoc)
        .map(|c| c.text.trim().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

fn number_word(word: &str) -> Option<usize> {
    [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ]
    .iter()
    .position(|w| w.eq_ignore_ascii_case(word))
}

/// Number of `pub` fields of `pub struct <name> {`.
fn pub_field_count(source: &str, name: &str) -> usize {
    let start = source
        .find(&format!("pub struct {name} {{"))
        .unwrap_or_else(|| panic!("struct {name}"));
    let body = &source[start..];
    let end = body.find("\n}").expect("struct body closes");
    body[..end]
        .lines()
        .filter(|l| l.starts_with("    pub "))
        .count()
}

#[test]
fn theme_system_names_the_windows_and_linux_readers() {
    let doc = doc_above(&read("theme.rs"), "pub fn system() -> Self");
    assert!(
        !doc.contains("v0.2"),
        "Theme::system still schedules a host reader for a later release:\n{doc}"
    );
    assert!(
        !doc.contains("returns `Theme::light()` on those targets"),
        "Theme::system says Windows/Linux return light; both hosts register readers"
    );
    assert!(
        doc.contains("Windows") && doc.contains("Linux"),
        "Theme::system names each host's reader"
    );
}

#[test]
fn accessibility_preferences_doc_counts_the_fields_the_struct_has() {
    let text = read("accessibility.rs");
    let fields = pub_field_count(&text, "AccessibilityPreferences");
    let docs = format!(
        "{}\n{}",
        module_doc(&text),
        doc_above(&text, "pub struct AccessibilityPreferences")
    );
    let words: Vec<&str> = docs
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    for pair in words.windows(2) {
        if pair[1] == "fields"
            && let Some(n) = number_word(pair[0])
        {
            assert_eq!(
                n, fields,
                "AccessibilityPreferences docs say {} fields; the struct has {fields}",
                pair[0]
            );
        }
    }
    for stale in ["v0.2", "v0.3", "Windows / Linux / web"] {
        assert!(
            !docs.contains(stale),
            "AccessibilityPreferences docs still say `{stale}`; every host has a reader"
        );
    }
}

#[test]
fn selected_style_doc_states_the_resolver_precedence() {
    let doc = doc_above(&read("style_slots.rs"), "fn selected_style(");
    assert!(
        !doc.contains("ABOVE `:active`"),
        "selected_style says it applies above :active; the resolver applies selected first (below hover/focus/active)"
    );
}

#[test]
fn the_style_file_example_uses_only_known_colour_keys() {
    let module = module_doc(&read("hot_reload/style_sheet.rs"));
    let mut checked = 0;
    for line in module.lines() {
        let body = line.trim();
        for key in ["background", "color"] {
            let Some(rest) = body.strip_prefix(key) else {
                continue;
            };
            let Some(value) = rest.trim_start().strip_prefix('=') else {
                continue;
            };
            let Some(quoted) = value.trim().strip_prefix('"') else {
                continue;
            };
            let name = &quoted[..quoted.find('"').expect("closing quote")];
            if name.starts_with('#') {
                continue;
            }
            checked += 1;
            assert!(
                openapp_style::Theme::TOKENS
                    .iter()
                    .any(|t| t.toml == Some(("colors", name)) && t.role.is_some()),
                "the style-file example sets `{key} = \"{name}\"`, which is not a theme colour key"
            );
        }
    }
    assert!(
        checked > 0,
        "the example names at least one theme colour key"
    );
}

#[test]
fn theme_file_parser_doc_names_no_retired_palette() {
    let theme = read("theme.rs");
    assert!(
        !theme.contains("pub buttons"),
        "the premise: Theme carries no buttons palette"
    );
    let doc = doc_above(
        &read("hot_reload/toml_parser.rs"),
        "pub fn parse_theme_toml(",
    );
    assert!(
        !doc.contains("buttons"),
        "parse_theme_toml doc names a `buttons` palette Theme no longer has"
    );
}

#[test]
fn theme_dark_doc_names_only_existing_roles() {
    // `Theme::dark` is the `dark()` whose doc introduces the dark default
    // (theme.rs holds another type's `dark()` first).
    let lexed = lexed(&read("theme.rs"));
    let doc = lexed
        .code()
        .match_indices("pub fn dark() -> Self")
        .map(|(at, _)| doc_block_at(&lexed, at))
        .find(|d| d.contains("Dark-mode default"))
        .expect("Theme::dark carries its doc");
    for role in ["`accent`", "`on_accent`"] {
        assert!(
            !doc.contains(role),
            "Theme::dark names the {role} role; ColorRole has no such role"
        );
    }
}

#[test]
fn theme_from_path_example_uses_the_real_app_builder() {
    let doc = doc_above(&read("hot_reload.rs"), "pub fn theme_from_path<");
    assert!(
        !doc.contains("app().theme("),
        "theme_from_path example calls an `app()` builder that does not exist"
    );
}

#[test]
fn font_size_field_doc_matches_its_type() {
    let text = read("style_fields.rs");
    let start = text
        .find("(font_size: $crate::FontSize")
        .expect("the font_size field row");
    let row = &text[start..start + text[start..].find("(font_weight").expect("next row")];
    assert!(
        !row.contains("Font size in logical pixels"),
        "font_size is a FontSize (pixels or a type step), not pixels only"
    );
}
