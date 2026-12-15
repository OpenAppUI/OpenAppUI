//! **API policy P1 (struct half): every field of a `#[non_exhaustive]` input
//! type the app builds has its chainable `with_*` setter.**
//!
//! `Style`, `StyleProps` and the ten `theme_scale!` scales are
//! `#[non_exhaustive]`, so an app builds them from `Default` / `baseline()`
//! and one `with_<field>` setter per field instead of a struct literal. The
//! setters are written by hand (a declarative macro cannot spell
//! `with_<field>`), so a field added to the schema table or to a scale's
//! invocation would otherwise ship with no way for an app to set it. This
//! gate reads the live declarations and fails for any field without its
//! setter in the owning type's `impl` blocks.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::style_schema_source;

fn src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The names of every `fn` in the inherent `impl <owner>` blocks of `source`.
fn inherent_fns(source: &str, owner: &str) -> BTreeSet<String> {
    let file = syn::parse_file(source).expect("source parses");
    let mut out = BTreeSet::new();
    for item in file.items {
        let syn::Item::Impl(block) = item else {
            continue;
        };
        if block.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(ty) = &*block.self_ty else {
            continue;
        };
        if ty.path.segments.last().is_none_or(|s| s.ident != owner) {
            continue;
        }
        for item in block.items {
            if let syn::ImplItem::Fn(f) = item {
                out.insert(f.sig.ident.to_string());
            }
        }
    }
    out
}

fn missing(fields: impl IntoIterator<Item = String>, fns: &BTreeSet<String>) -> Vec<String> {
    fields
        .into_iter()
        .map(|f| format!("with_{f}"))
        .filter(|s| !fns.contains(s))
        .collect()
}

/// `(scale, its sub-keys)` for every `theme_scale!` invocation in `source`.
/// A line is `$(#[doc])* name: Type = kind(sample),`.
fn scales(source: &str) -> Vec<(String, Vec<String>)> {
    let file = syn::parse_file(source).expect("theme.rs parses");
    let mut out = Vec::new();
    for item in file.items {
        let syn::Item::Macro(m) = item else { continue };
        if m.mac
            .path
            .segments
            .last()
            .is_none_or(|s| s.ident != "theme_scale")
        {
            continue;
        }
        let tokens: Vec<TokenTree> = m.mac.tokens.into_iter().collect();
        let at = tokens
            .iter()
            .position(|t| matches!(t, TokenTree::Ident(i) if i == "struct"))
            .expect("theme_scale! declares a struct");
        let (Some(TokenTree::Ident(name)), Some(TokenTree::Group(body))) =
            (tokens.get(at + 1), tokens.get(at + 2))
        else {
            panic!("theme_scale! grammar: `pub struct Name {{ .. }}`");
        };
        assert_eq!(
            body.delimiter(),
            Delimiter::Brace,
            "theme_scale! body is a brace group"
        );
        out.push((name.to_string(), sub_keys(body.stream())));
    }
    out
}

fn sub_keys(body: TokenStream) -> Vec<String> {
    let mut keys = Vec::new();
    let mut line_start = true;
    let mut tokens = body.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            // A doc attribute: `#` then a bracket group.
            TokenTree::Punct(p) if p.as_char() == '#' && line_start => {
                tokens.next();
            }
            TokenTree::Ident(i) if line_start => {
                keys.push(i.to_string());
                line_start = false;
            }
            TokenTree::Punct(p) if p.as_char() == ',' => line_start = true,
            _ => {}
        }
    }
    keys
}

// SEAM-WITNESS-DIAGNOSTIC: reads checked-in source; no runtime toggle to revert
#[test]
fn style_and_style_props_have_a_setter_per_field() {
    let (owner, props_owner, schema) = (
        src("src/style.rs"),
        src("src/style_props.rs"),
        src("src/style_fields.rs"),
    );
    for (name, source) in [("Style", &owner), ("StyleProps", &props_owner)] {
        let fields = style_schema_source::generated_fields(source, &schema, name)
            .unwrap_or_else(|e| panic!("live generated {name} declaration: {e}"));
        assert!(
            !fields.is_empty(),
            "{name} field universe must not be empty"
        );
        let gaps = missing(
            fields.into_iter().map(|(f, _, _)| f),
            &inherent_fns(source, name),
        );
        assert!(
            gaps.is_empty(),
            "{name} is #[non_exhaustive] (P1); add the setters {gaps:?}"
        );
    }
}

// SEAM-WITNESS-DIAGNOSTIC: reads checked-in source; no runtime toggle to revert
#[test]
fn every_theme_scale_has_a_setter_per_sub_key() {
    let theme = src("src/theme.rs");
    let found = scales(&theme);
    assert_eq!(
        found.len(),
        11,
        "theme_scale! invocations in theme.rs: {found:?}"
    );
    let mut gaps = Vec::new();
    for (scale, keys) in found {
        assert!(!keys.is_empty(), "{scale} has no sub-keys");
        for setter in missing(keys, &inherent_fns(&theme, &scale)) {
            gaps.push(format!("{scale}::{setter}"));
        }
    }
    assert!(
        gaps.is_empty(),
        "theme scales are #[non_exhaustive] (P1); add the setters {gaps:?}"
    );
}

// SEAM-WITNESS-DIAGNOSTIC: feeds a synthetic source to the pure reader; no runtime toggle to revert
#[test]
fn the_reader_sees_a_missing_setter() {
    let fixture = r#"
crate::theme_tokens::theme_scale! {
    /// Doc.
    #[derive(Clone)]
    pub struct Probe {
        /// A step.
        a: f32 = positive(1.0),
        b: u8 = alpha(2),
    }
}
impl Probe { pub fn with_a(self, a: f32) -> Self { self } }
impl Clone for Probe { fn with_b(&self) {} }
"#;
    let found = scales(fixture);
    assert_eq!(
        found,
        vec![("Probe".to_string(), vec!["a".to_string(), "b".to_string()])]
    );
    assert_eq!(
        missing(found[0].1.clone(), &inherent_fns(fixture, "Probe")),
        vec!["with_b".to_string()]
    );
}
