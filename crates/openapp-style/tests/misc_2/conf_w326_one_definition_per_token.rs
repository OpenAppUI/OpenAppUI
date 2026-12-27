//! **Card `w3-26` — one definition per theme token.**
//!
//! A `Theme` token is ONE line in ONE table (`theme_tokens.rs`, the
//! `theme_tokens!` macro): the field, its stock values, its builder, its TOML
//! address, its diff class, its `MemoEq` row, its colour-role mapping and its
//! accessibility rule are all generated from that line. Before the card each
//! of those was a hand-written copy in its own file (~14 edits in 7 files for
//! one new colour role), and the arms caught an omission only after the fact —
//! two had slipped through: `wash` had no TOML production and `font_family`
//! no `ThemeSpec` builder.
//!
//! R1 — no token is enumerated outside the table (source arm, AP#15 idiom).
//! R2 — every token is reachable from BOTH doors: the `ThemeSpec` builder and
//!      the theme file.
//!
//! The token list is the table itself, as data (`Theme::TOKENS`, generated
//! from the same lines), so a token added tomorrow is swept the day it lands.

use std::path::{Path, PathBuf};

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(src_dir().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Source without line comments, so a doc line naming a token is no site.
fn code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Every `.rs` file of the style crate's `src`, relative.
fn sources() -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("src dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    let mut out = Vec::new();
    walk(&src_dir(), &src_dir(), &mut out);
    out.sort();
    out
}

/// Every token's field name, in table order.
fn theme_fields() -> Vec<String> {
    openapp_style::Theme::TOKENS
        .iter()
        .map(|t| t.name.to_owned())
        .collect()
}

/// `needle` occurs naming the token ITSELF — not followed by a further
/// identifier character or a `.`: `=> theme.wash.hover` is a READER of one
/// step (a stock pack), not an enumeration of the token.
fn names_the_token(src: &str, needle: &str) -> bool {
    // Only a needle that ENDS on the name needs the boundary (`with_x(` ends
    // on its own delimiter).
    let ends_on_name = needle
        .chars()
        .last()
        .is_some_and(|c| c.is_alphanumeric() || c == '_');
    src.match_indices(needle).any(|(i, _)| {
        !ends_on_name
            || src[i + needle.len()..]
                .chars()
                .next()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '.'))
    })
}

/// The bodies of every `impl` block whose header names `ThemeSpec` — where a
/// `ThemeSpec` builder lives. A `with_<token>` setter on another type (the
/// `Style` declaration's `with_background`, a P1 setter) is no builder.
fn theme_spec_impls(src: &str) -> String {
    let mut out = String::new();
    for (at, _) in src.match_indices("impl") {
        let boundary = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if !boundary(src[..at].chars().next_back()) || !boundary(src[at + 4..].chars().next()) {
            continue;
        }
        let Some(open) = src[at..].find('{').map(|i| at + i) else {
            continue;
        };
        if !src[at..open].contains("ThemeSpec") {
            continue;
        }
        let mut depth = 0usize;
        for (i, c) in src[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        out.push_str(&src[open..open + i + 1]);
                        out.push('\n');
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The file the table lives in — the one place a token may be enumerated.
const TABLE: &str = "theme_tokens.rs";

// SEAM-TEST-TAXONOMY: cell=THEME × L1; kind=source-arm; mechanism=card w3-26 R1 — no Theme token is enumerated outside the theme_tokens! table: no hand `pub struct Theme`, no `memo_eq_fields!(Theme`, no per-token TOML arm / diff destructure / role resolve / adapt list / ThemeSpec builder in any other file of openapp-style/src
#[test]
fn no_token_is_defined_outside_the_table() {
    let fields = theme_fields();
    assert!(
        fields.len() >= 30,
        "the token list was read ({} fields)",
        fields.len()
    );
    let mut sites: Vec<String> = Vec::new();
    for rel in sources() {
        if rel == TABLE {
            continue;
        }
        let src = code(&read(&rel));
        let mut hit = |what: String| sites.push(format!("{rel}: {what}"));
        if src.contains("pub struct Theme {") {
            hit("the `Theme` struct is written by hand".into());
        }
        if names_the_token(&src, "memo_eq_fields!(Theme") {
            hit("`memo_eq_fields!(Theme …)` lists the tokens by hand".into());
        }
        let mut per_token = std::collections::BTreeMap::<&str, Vec<&str>>::new();
        let spec_impls = theme_spec_impls(&src);
        for f in &fields {
            // A per-token match arm reading / writing the field (a TOML
            // production, a colour-role resolve) or a list of `&mut` fields.
            let checks: [(&str, String); 5] = [
                ("a ThemeSpec builder", format!("pub fn with_{f}(")),
                ("a diff destructure", format!("{f}: a_{f}")),
                ("a match arm", format!("=> theme.{f}")),
                ("a `&mut` list", format!("&mut theme.{f}")),
                ("a `&mut` list", format!("&mut t.{f}")),
            ];
            for (what, needle) in checks.iter() {
                let scope = if needle.starts_with("pub fn with_") {
                    &spec_impls
                } else {
                    &src
                };
                if names_the_token(scope, needle) {
                    per_token.entry(what).or_default().push(f.as_str());
                }
            }
        }
        for (what, tokens) in per_token {
            let mut tokens = tokens;
            tokens.dedup();
            hit(format!("{what} per token, by hand: {}", tokens.join(", ")));
        }
        // A SCALE's sub-keys are enumerated only in its `theme_scale!`
        // invocation (commit 2): no hand theme-file arm or sub-table header
        // for a value token's section, no hand `MemoEq` row for a scale type,
        // no hand-written scale struct (an invocation's sub-key lines carry
        // no `pub`).
        for token in openapp_style::Theme::TOKENS
            .iter()
            .filter(|t| t.kind == openapp_style::TokenKind::Value)
        {
            let Some((section, key)) = token.toml else {
                continue;
            };
            for needle in [format!("(\"{section}\", "), format!("\"{section}.")] {
                if src.contains(&needle) {
                    hit(format!(
                        "`{}`: a hand theme-file arm for `[{section}]` (`{needle}…`)",
                        token.name
                    ));
                }
            }
            if key != "*" {
                continue;
            }
            let ty = token.ty;
            if names_the_token(&src, &format!("memo_eq_fields!({ty}")) {
                hit(format!(
                    "`{}`: a hand `memo_eq_fields!({ty} …)` row",
                    token.name
                ));
            }
            let head = format!("pub struct {ty} {{");
            if let Some(at) = src.find(&head) {
                let first_field = src[at + head.len()..]
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty() && !l.starts_with("#["));
                if first_field.is_some_and(|l| l.starts_with("pub ")) {
                    hit(format!(
                        "`{}`: `{ty}` is written by hand, not by `theme_scale!`",
                        token.name
                    ));
                }
            }
        }
    }
    assert!(
        sites.is_empty(),
        "[w3-26 R1] {} hand-written token enumeration(s) outside `{TABLE}` — each token is ONE line in the table, everything else is generated from it:\n{}",
        sites.len(),
        sites.join("\n")
    );
}

fn write_theme(dir: &tempfile::TempDir, name: &str, contents: &str) -> std::path::PathBuf {
    let path = dir.path().join(format!("{name}.toml"));
    std::fs::write(&path, contents).expect("write theme toml");
    path
}

// SEAM-TEST-TAXONOMY: cell=THEME × L2; kind=behavioural; mechanism=card w3-26 R2 — every Theme token is reachable from BOTH doors: its ThemeSpec builder moves it off stock, and a theme file sets it to the same value (the two doors agree token for token); RED on the card's base for `wash` (no theme-file production) and `font_family` (no builder)
#[cfg(feature = "hot-reload")]
#[test]
fn every_token_is_reachable_from_both_doors() {
    use openapp_style::{Theme, ThemeSpec, TokenKind};
    openapp_test_worker::on_main(|| {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let stock = ThemeSpec::light().resolve();
        let mut missing = Vec::new();
        for token in Theme::TOKENS {
            let Some(spec_sample) = token.spec_sample else {
                missing.push(format!(
                    "`{}`: no builder sample — the builder door is unproven",
                    token.name
                ));
                continue;
            };
            let built = spec_sample(ThemeSpec::light()).resolve();
            if !(token.differs)(&stock, &built) {
                missing.push(format!(
                    "`{}`: its builder (`{}`) does not move it off stock",
                    token.name, token.builder
                ));
            }
            let Some(toml) = token.toml_sample else {
                missing.push(format!(
                    "`{}`: no theme-file production — a theme file cannot set it",
                    token.name
                ));
                continue;
            };
            let parsed =
                match openapp_style::theme_from_path(write_theme(&dir, token.name, &toml())) {
                    Ok(signal) => signal.peek(),
                    Err(e) => {
                        missing.push(format!(
                            "`{}`: its theme file does not parse: {e}",
                            token.name
                        ));
                        continue;
                    }
                };
            if !(token.differs)(&stock, &parsed) {
                missing.push(format!(
                    "`{}`: its theme file does not move it off stock",
                    token.name
                ));
            }
            // The two doors agree on the token they set (the mode bit's file
            // door also swaps the base theme, so only its bit is compared).
            if token.kind != TokenKind::Mode && (token.differs)(&built, &parsed) {
                missing.push(format!(
                    "`{}`: the builder and the theme file set it to different values",
                    token.name
                ));
            }
        }
        assert!(
            missing.is_empty(),
            "[w3-26 R2] {} door(s) missing or disagreeing — every token must be settable by the builder AND by a theme file, to the same value:\n{}",
            missing.len(),
            missing.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L2; kind=behavioural; mechanism=card w3-26 R2 adapt leg — every accessibility rule a table line NAMES changes its token under `adapted_for_accessibility` (increase-contrast on a mid-grey theme whose values sit at their below-floor samples; reduce-transparency on a translucent one; reduce-motion), and a line that names no rule is not touched by that preference — a rule the table does not name does not run
#[test]
fn every_named_adapt_rule_changes_its_token() {
    use openapp_paint::Color;
    use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec, TokenDesc, TokenKind};
    // Every VALUE token at its registry sample (each floor's sample sits
    // below the floor, the motion sample is not instant), then every role
    // mid-grey (no pole, no AA pair) at `alpha`.
    let base = |alpha: u8| {
        let mut spec = ThemeSpec::light();
        for token in Theme::TOKENS.iter().filter(|t| t.kind == TokenKind::Value) {
            spec = (token
                .spec_sample
                .expect("a value line has a builder sample"))(spec);
        }
        let mut theme = spec.resolve();
        for token in Theme::TOKENS.iter().filter(|t| t.kind == TokenKind::Role) {
            (token
                .set_role_colour
                .expect("a role line writes its colour"))(
                &mut theme,
                Color::rgba(0x80, 0x80, 0x80, alpha),
            );
        }
        theme
    };
    let mut contrast = AccessibilityPreferences::default();
    contrast.increase_contrast = true;
    let mut clear = AccessibilityPreferences::default();
    clear.reduce_transparency = true;
    let mut still = AccessibilityPreferences::default();
    still.reduce_motion = true;
    type Named = fn(&TokenDesc) -> bool;
    let mut problems = Vec::new();
    for (leg, prefs, base, named) in [
        (
            "increase-contrast",
            contrast,
            base(0xFF),
            (|t: &TokenDesc| t.contrast.iter().any(|r| *r != "none")) as Named,
        ),
        ("reduce-transparency", clear, base(0x80), |t: &TokenDesc| {
            t.transparency != "keep"
        }),
        ("reduce-motion", still, base(0xFF), |t: &TokenDesc| {
            !t.motion.is_empty()
        }),
    ] {
        let adapted = base.adapted_for_accessibility(&prefs);
        for token in Theme::TOKENS.iter().filter(|t| t.kind != TokenKind::Mode) {
            let moved = (token.differs)(&base, &adapted);
            match (named(token), moved) {
                (true, false) => problems.push(format!(
                    "{leg}: `{}`: its named rule ({:?} / {} / {:?}) did not change it",
                    token.name, token.contrast, token.transparency, token.motion
                )),
                (false, true) => problems.push(format!(
                    "{leg}: `{}`: names no rule for this preference, yet changed",
                    token.name
                )),
                _ => {}
            }
        }
    }
    assert!(
        problems.is_empty(),
        "[w3-26 R2 adapt] {}",
        problems.join("\n")
    );
}

// SEAM-WITNESS-DIAGNOSTIC: feeds a synthetic source to the pure reader; no runtime toggle to revert
#[test]
fn the_builder_arm_reads_only_theme_spec_impls() {
    let src = "impl Style { pub fn with_wash(self) -> Self { self } }\n\
               impl crate::ThemeSpec { pub fn with_wash(self) -> Self { if true { self } else { self } } }\n\
               impl Default for ThemeSpec { fn default() -> Self { todo!() } }\n\
               fn simplement() { let x = 1; }";
    let spec = theme_spec_impls(src);
    assert_eq!(
        spec.matches("pub fn with_wash(").count(),
        1,
        "only the ThemeSpec builder: {spec}"
    );
    assert!(
        spec.contains("fn default()"),
        "a trait impl for ThemeSpec is read too: {spec}"
    );
    assert!(
        !spec.contains("let x"),
        "an identifier merely containing `impl` is no impl: {spec}"
    );
}
