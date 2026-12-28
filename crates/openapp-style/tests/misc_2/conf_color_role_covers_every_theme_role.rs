//! ===========================================================================
//! **`ColorRole` and `Theme`'s colour roles are the SAME set.**
//! ===========================================================================
//!
//! `ColorRole` exists so an app can name a theme colour at BUILD time, before
//! any theme exists. That is only true if the vocabulary is complete: a role a
//! theme has but the enum does not is a colour no app can name, and no
//! compiler complains, because the two live in different types.
//!
//! It already happened. `theme-roles` added `info` / `on_info` to [`Theme`]
//! with the other severity pairs; `role-valued-colors` half 2 then built
//! `ColorRole` from the list it had in front of it and shipped FOURTEEN
//! variants against SIXTEEN fields. Nothing was red — an app simply could not
//! say "informational" — and it took a consumer building on top of the enum to
//! notice. This arm makes that gap unrepresentable instead of relying on the
//! next person to count.
//!
//! # Both directions, and why each one matters
//!
//! * a `Theme` role with no variant → a colour an app cannot name (the defect
//!   above);
//! * a variant with no `Theme` role → `ColorRole::resolve` could not compile,
//!   but the arm names it anyway so the failure reads as the vocabulary
//!   problem it is rather than as a type error two files away.
//!
//! # And the third leg: `resolve` stays exhaustive
//!
//! The bijection is worth nothing if `resolve` carries a `_ =>` fallback: a
//! new variant would then resolve to some other role's colour SILENTLY, which
//! is worse than not existing. The match must stay exhaustive so a new role is
//! a compile error.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use openapp_paint::Color;
use std::path::PathBuf;

fn style_src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Code with `//` line comments removed, so a name that appears only in prose
/// cannot stand in for a declaration (AP#15).
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The body of the first `<kind> <name> {` item in `src`, brace-balanced.
fn item_body(src: &str, decl: &str) -> Option<String> {
    let start = src.find(decl)?;
    let open = src[start..].find('{')? + start;
    let mut depth = 0usize;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(src[open + 1..open + i].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

/// The body of method `decl` inside the `impl <ty> {` block that declares it.
///
/// Scoped to the type on purpose: `theme_color.rs` carries more than one
/// `pub fn resolve(self, theme: &Theme) -> Color` (w3-13's `GroundRole` has
/// one, declared ABOVE `ColorRole`'s), and reading the first one in the file
/// judged the wrong match — this arm went red on a correct `ColorRole` the day
/// the two met in one file.
fn method_body(src: &str, ty: &str, decl: &str) -> Option<String> {
    let head = format!("impl {ty} {{");
    src.match_indices(&head).find_map(|(at, _)| {
        let block = item_body(&src[at..], &head)?;
        item_body(&block, decl)
    })
}

/// `PascalCase` → `snake_case` (`OnBackgroundMuted` → `on_background_muted`).
fn snake(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() {
            if i != 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `Theme`'s colour-role fields, as snake_case names: the role lines of the
/// token table (`Theme::TOKENS`, card w3-26).
fn theme_role_fields() -> BTreeSet<String> {
    openapp_style::Theme::TOKENS
        .iter()
        .filter(|t| t.kind == openapp_style::TokenKind::Role)
        .map(|t| t.name.to_string())
        .collect()
}

/// `ColorRole`'s variants, as snake_case names (every variant: `ALL`).
fn color_role_variants() -> BTreeSet<String> {
    openapp_style::ColorRole::all()
        .iter()
        .map(|v| snake(&format!("{v:?}")))
        .collect()
}

#[test]
fn every_theme_colour_role_has_a_color_role_variant_and_back() {
    let fields = theme_role_fields();
    let variants = color_role_variants();

    assert!(
        fields.len() >= 14 && variants.len() >= 14,
        "parser sanity: expected both sets to be substantial, got {} theme \
         field(s) and {} variant(s). A parser that finds nothing would make \
         this arm pass vacuously.",
        fields.len(),
        variants.len()
    );

    let unnameable: Vec<&String> = fields.difference(&variants).collect();
    let orphaned: Vec<&String> = variants.difference(&fields).collect();

    assert!(
        unnameable.is_empty(),
        "{} `Theme` colour role(s) an app cannot name: {unnameable:?}. \
         `ColorRole` is the build-time vocabulary for exactly these fields — a \
         role missing from the enum is a colour no app can reach, and nothing \
         else in the build says so (this is how `info` / `on_info` went \
         missing for a whole card). Add the variant and its `resolve` arm.",
        unnameable.len()
    );
    assert!(
        orphaned.is_empty(),
        "{} `ColorRole` variant(s) name no `Theme` field: {orphaned:?}. The \
         enum's whole definition is the 1:1 mapping; a variant without a field \
         has nothing to resolve to.",
        orphaned.len()
    );
}

#[test]
fn color_role_resolve_has_no_fallback_arm() {
    // Card w3-26: `ColorRole::resolve` is generated by the token table
    // (`src/theme_tokens.rs`); its match is the template every role line
    // expands into.
    let src = strip_line_comments(&style_src("theme_tokens.rs"));
    let body = method_body(
        &src,
        "ColorRole",
        "pub fn resolve(self, theme: &Theme) -> Color",
    )
    .expect("ColorRole::resolve has a body");
    assert!(
        !body.contains("_ =>"),
        "`ColorRole::resolve` must stay EXHAUSTIVE over the enum. A `_ =>` \
         fallback would make a newly added role resolve to some other role's \
         colour silently — worse than the role not existing, because the \
         pixels would look plausible. Keep the match total so a new variant is \
         a compile error here.\nBody was:\n{body}"
    );
    // …and it must actually resolve every variant to ITS field, which is what
    // makes the absence of a fallback meaningful rather than merely tidy: every
    // role gets its own colour, and each variant must read back exactly its own.
    use openapp_style::{Theme, TokenKind};
    let mut theme = Theme::light();
    let roles: Vec<_> = Theme::TOKENS
        .iter()
        .filter(|t| t.kind == TokenKind::Role)
        .collect();
    for (i, token) in roles.iter().enumerate() {
        let i = u8::try_from(i).expect("fewer than 256 roles");
        (token
            .set_role_colour
            .expect("a role line writes its colour"))(&mut theme, Color::rgb(i, 0x40, 0x80));
    }
    for (i, token) in roles.iter().enumerate() {
        let variant = token.role.expect("a role line names its variant");
        let i = u8::try_from(i).expect("fewer than 256 roles");
        assert_eq!(
            variant.resolve(&theme),
            Color::rgb(i, 0x40, 0x80),
            "`ColorRole::{variant:?}.resolve` does not read `theme.{}` — the variant \
             exists but resolves to something else's field",
            token.name
        );
    }
}

/// The parsers see real structure, so a stale one fails here rather than
/// passing the arms above vacuously.
#[test]
fn detectors_read_declarations_not_prose() {
    assert_eq!(snake("OnBackgroundMuted"), "on_background_muted");
    assert_eq!(snake("Primary"), "primary");

    let probe = r#"
pub struct Theme {
    /// A role.
    pub primary: Color,
    // pub commented_out: Color,
    pub font_family: String,
}
pub enum ColorRole {
    Primary,
    OnPrimary,
}
"#;
    // Two `resolve`s in one file, the OTHER type's first: the detector must
    // read `ColorRole`'s, not the first one it meets.
    let two = r#"
impl GroundRole {
    pub fn resolve(self, theme: &Theme) -> Color { self.role().resolve(theme) }
}
impl ColorRole {
    pub const ALL: [ColorRole; 1] = [Self::Primary];
}
impl ColorRole {
    pub fn resolve(self, theme: &Theme) -> Color {
        match self { Self::Primary => theme.primary }
    }
}
"#;
    let body = method_body(
        two,
        "ColorRole",
        "pub fn resolve(self, theme: &Theme) -> Color",
    )
    .expect("the ColorRole block that declares `resolve`");
    assert!(
        body.contains("theme.primary") && !body.contains("self.role()"),
        "read the declaring type's method, not the first `resolve` in the file: {body}"
    );

    let stripped = strip_line_comments(probe);
    let theme_body = item_body(&stripped, "pub struct Theme ").expect("probe struct");
    let colour_fields: Vec<&str> = theme_body
        .lines()
        .filter(|l| l.contains(": Color"))
        .collect();
    assert_eq!(
        colour_fields.len(),
        1,
        "a commented-out field is not a declaration, and a non-Color field is \
         not a role: {colour_fields:?}"
    );

    let fields = theme_role_fields();
    assert!(
        fields.contains("on_background_muted") && !fields.contains("font_family"),
        "the real parser picks `Theme`'s Color fields and nothing else: {fields:?}"
    );
    let variants = color_role_variants();
    assert!(
        variants.contains("on_background_muted"),
        "the real parser picks ColorRole's variants: {variants:?}"
    );
}
