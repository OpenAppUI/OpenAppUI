//! **`conf_3` — every theme token has a production reader (w3-02).**
//!
//! [`openapp_style::Theme`] IS the framework's token vocabulary: the type /
//! spacing / radius / elevation ramps, the focus ring, the sixteen colour
//! roles. A step nobody reads is not a token — it is a promise the doc comment
//! makes and the pixels do not keep, and a themer who moves it watches nothing
//! happen. (Both holes this arm found at w3-02 were exactly that: `radius.sm`
//! was documented as "the slider track", but the track is
//! `TRACK_THICKNESS * 0.5` — a capsule that COINCIDES with `2.0` without ever
//! reading it; `type_scale.heading` had no door at all, `Text` offering
//! `title_size` / `caption_size` and no heading sibling.)
//!
//! The token list is derived FROM THE STRUCT DEFINITIONS, so a step added
//! tomorrow is swept the day it lands and no list here can rot.
//!
//! **What counts as a reader.** The scan covers the crates that turn a token
//! into pixels — `openapp-widget`, `openapp-widgets`, `openapp` — plus
//! `openapp-style`'s stock packs (`defaults.rs`), which is how a token reaches
//! a widget that never names it. The scope is stated POSITIVELY (no exemption
//! list): `theme.rs` and the hot-reload parser are the definition rather than a
//! reader, and `theme_diff.rs` / `accessibility_adapt.rs` / `memo_eq_impls.rs`
//! enumerate every field of `Theme` mechanically — a `Theme` in, a `Theme` out.
//! Counting those would make this arm vacuous: every field would pass by
//! virtue of being a field.
//!
//! A read must be rooted on a THEME-typed receiver (`theme.primary`,
//! `ctx.app_theme().on_error`, `app_theme.surface`) — a bare `.background` /
//! `.error` / `.focus_ring` is `Style`'s field, `Result`'s variant and the
//! pseudo-state record's flag far more often than it is the token, and
//! accepting it would pass every colour role vacuously. A ramp step is rooted
//! on the ramp's own name (`radius.sm`, `spacing.md`), which also accepts the
//! `defaults` pack helpers that take a `&SpacingScale` / `&RadiusScale`
//! directly.
//!
//! [`control_token_scan_reader`] pins the recogniser itself.
//!
//! **Standing RED (w3-02): `type_scale.heading`.** Nothing paints at 24 and
//! `Text`'s `title_size` / `caption_size` are crate-private override plumbing
//! for FormDialog / Dialog, not public face selectors — so the heading step has
//! no door an app author can open. Its reader arrives with the card
//! `token-valued-lengths`, which makes `.font_size(..)` take a ramp STEP the
//! way `.gap(..)` already takes a `SpacingStep`; three `heading()` / `title()` /
//! `caption()` builders would be an informal side path beside the `Styled`
//! axis. The arm stays red until then — deliberately, because a token with no
//! door is exactly what it exists to report.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::style_support::scan::production_lines;

/// The workspace `crates/` directory.
fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/openapp-widgets has a parent")
        .to_path_buf()
}

/// The token DEFINITION — `Theme` and the ramp structs.
fn theme_source() -> String {
    fs::read_to_string(crates_dir().join("openapp-style/src/theme.rs"))
        .expect("openapp-style/src/theme.rs is readable")
}

/// Every field `<name>: <type>` of `pub struct <name>` in `src`, in order — a
/// plain struct's `pub name: Type,` or a `theme_scale!` sub-key line
/// `name: Type = kind(sample),` (card w3-26: each scale is one `theme_scale!`
/// invocation).
fn struct_fields(src: &str, name: &str) -> Vec<(String, String)> {
    let head = format!("pub struct {name} {{");
    // The one lexer's comment-blanked view (`xtask::walk`): comment lines are blank.
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let view = lexed.without_comments();
    let at = view
        .find(&head)
        .unwrap_or_else(|| panic!("`{head}` is in openapp-style/src/theme.rs"));
    let body = &view[at + head.len()..];
    let end = body.find("\n}").unwrap_or(body.len());
    body[..end]
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let decl = l.strip_prefix("pub ").unwrap_or(l);
            let (field, rest) = decl.split_once(':')?;
            let ty = rest
                .split(" = ")
                .next()
                .unwrap_or(rest)
                .trim()
                .trim_end_matches(',')
                .trim();
            (!field.contains(' ') && !field.is_empty())
                .then(|| (field.trim().to_string(), ty.to_string()))
        })
        .collect()
}

/// One swept token: the `Theme` field, and the ramp step when it has one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Token {
    field: String,
    step: Option<String>,
}

impl Token {
    fn path(&self) -> String {
        match &self.step {
            Some(step) => format!("{}.{step}", self.field),
            None => self.field.clone(),
        }
    }
}

/// Every token of `Theme`, the four ramps expanded into their steps.
///
/// The `Theme` fields come from its token table as data (`Theme::TOKENS`,
/// card w3-26 — the struct is generated, no source spells it); a ramp's steps
/// from its `theme_scale!` invocation in `src`.
fn theme_tokens(src: &str) -> Vec<Token> {
    openapp_style::Theme::TOKENS
        .iter()
        .map(|t| (t.name.to_string(), t.ty.to_string()))
        .flat_map(|(field, ty)| {
            let ramp = ty.trim_start_matches('&');
            if ramp.ends_with("Scale") {
                struct_fields(src, ramp)
                    .into_iter()
                    .map(|(step, _)| Token {
                        field: field.clone(),
                        step: Some(step),
                    })
                    .collect()
            } else {
                vec![Token { field, step: None }]
            }
        })
        .collect()
}

/// Does `s` end with the identifier `word` (not the tail of a longer one)?
fn ends_with_ident(s: &str, word: &str) -> bool {
    s.strip_suffix(word).is_some_and(|before| {
        !before
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

/// Is the text before a `.` a THEME-typed receiver?
///
/// The spellings a widget actually holds a `Theme` under: the cascade-resolved
/// `app_theme()` call, a binding whose name is or ends in `theme`, the `app`
/// the chrome helpers bind it to, and the `Theme::light()` / `dark()` /
/// `system()` constructors the packs test against.
fn theme_receiver(before: &str) -> bool {
    let b = before.trim_end();
    // A borrowed theme is the same typed source.
    if let Some(receiver) = b.strip_suffix(".borrow()") {
        return theme_receiver(receiver);
    }
    ["app_theme()", "light()", "dark()", "system()"]
        .iter()
        .any(|call| b.ends_with(call))
        || b.ends_with("_theme")
        || ends_with_ident(b, "theme")
        || ends_with_ident(b, "app")
}

/// Does `text` (production lines only) read `token`?
fn reads_token(text: &str, token: &Token) -> bool {
    let (anchor, member) = match &token.step {
        // A ramp step is rooted on the ramp's own name — `radius.sm`, and the
        // `&RadiusScale` a `defaults` helper takes under that same name.
        Some(step) => (token.field.as_str(), step.as_str()),
        // A leaf token is rooted on a theme-typed receiver.
        None => ("", token.field.as_str()),
    };
    let pattern = format!(".{member}");
    text.match_indices(&pattern).any(|(at, _)| {
        let tail = &text[at + pattern.len()..];
        if tail
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            return false; // `.smart_thing` is not `.sm`
        }
        let before = &text[..at];
        if anchor.is_empty() {
            theme_receiver(before)
        } else {
            ends_with_ident(before.trim_end(), anchor)
        }
    })
}

/// The production sources a token can reach the pixels through: the widget /
/// app crates, and `openapp-style`'s stock packs.
fn reader_sources() -> Vec<(String, String)> {
    fn walk(dir: &PathBuf, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = fs::read_to_string(&p).unwrap();
                out.push((p.display().to_string(), text));
            }
        }
    }
    let mut out = Vec::new();
    for crate_name in ["openapp-widget", "openapp-widgets", "openapp"] {
        walk(&crates_dir().join(crate_name).join("src"), &mut out);
    }
    // Token declarations resolve to concrete geometry in this production
    // module; it is a reader, unlike Theme's definition/serialization code.
    let values = crates_dir().join("openapp-style/src/lengths.rs");
    out.push((
        values.display().to_string(),
        fs::read_to_string(&values).unwrap(),
    ));
    let packs = crates_dir().join("openapp-style/src/defaults.rs");
    out.push((
        packs.display().to_string(),
        fs::read_to_string(&packs).expect("openapp-style/src/defaults.rs is readable"),
    ));
    out
}

#[test]
fn every_theme_token_has_a_production_reader() {
    let sources: Vec<(String, String)> = reader_sources()
        .into_iter()
        .map(|(name, text)| {
            let code: String = production_lines(&text)
                .into_iter()
                .map(|(_, l)| format!("{l}\n"))
                .collect();
            (name, code)
        })
        .collect();
    let tokens = theme_tokens(&theme_source());
    assert!(
        tokens.len() >= 30,
        "the token list is derived from `Theme::TOKENS` — {} tokens is a read failure, \
         not a slim theme",
        tokens.len()
    );
    let mut holes = Vec::new();
    for token in &tokens {
        if !sources.iter().any(|(_, code)| reads_token(code, token)) {
            holes.push(token.path());
        }
    }
    assert!(
        holes.is_empty(),
        "{} theme token(s) have no production reader — nothing in `openapp-widget` / \
         `openapp-widgets` / `openapp` / the `openapp_style::defaults` stock packs names \
         them, so moving the token moves no pixel. Give the token the consumer its doc \
         comment promises, or retire the token:\n  {}",
        holes.len(),
        holes.join("\n  ")
    );
}

#[test]
fn control_token_scan_reader() {
    let src = theme_source();
    let tokens = theme_tokens(&src);
    let paths: Vec<String> = tokens.iter().map(Token::path).collect();
    for expected in [
        "radius.sm",
        "radius.xl",
        "type_scale.body",
        "spacing.md",
        "elevation.menu",
        "primary",
        "on_background_muted",
        "focus_ring",
        "font_family",
    ] {
        assert!(
            paths.iter().any(|p| p == expected),
            "the definition-derived token list is missing {expected:?}: {paths:?}"
        );
    }
    assert!(
        !paths.iter().any(|p| p.contains("fn ") || p.contains('(')),
        "only fields, never methods: {paths:?}"
    );

    let leaf = Token {
        field: "primary".into(),
        step: None,
    };
    let step = Token {
        field: "radius".into(),
        step: Some("sm".into()),
    };
    // A theme-typed receiver reads the token…
    for good in [
        "let c = theme.primary;\n",
        "let c = ctx.app_theme().primary;\n",
        "let c = app_theme.primary;\n",
        "let c = self.app_theme.borrow().primary;\n",
        "let c = app.primary;\n",
        "let c = Theme::light().primary;\n",
    ] {
        assert!(reads_token(good, &leaf), "{good:?} reads `primary`");
    }
    // …and no other receiver does.
    for bad in [
        "let c = style.primary;\n",
        "let c = self.primary;\n",
        "let c = psr.primary;\n",
        "let c = slots.primary;\n",
        "let c = slots.borrow().primary;\n",
    ] {
        assert!(!reads_token(bad, &leaf), "{bad:?} does not read the TOKEN");
    }
    assert!(
        reads_token("corner_radius: Some(theme.radius.sm),\n", &step),
        "a ramp step is rooted on the ramp"
    );
    assert!(
        reads_token(
            "fn inset(radius: &RadiusScale) -> f32 { radius.sm }\n",
            &step
        ),
        "a pack helper holding the ramp itself reads it"
    );
    assert!(
        !reads_token("let r = self.sm;\n", &step),
        "a bare `.sm` is not the ramp step"
    );
    assert!(
        !reads_token("let r = theme.radius.small;\n", &step),
        "`.small` is not `.sm`"
    );
    // The scan sees production lines only: `production_lines` strips comments
    // and the in-file `#[cfg(test)] mod tests`, so a token named in a doc
    // comment or a unit test is still a hole.
    let commented: String = production_lines("// theme.primary is nice\nlet x = 1;\n")
        .into_iter()
        .map(|(_, l)| format!("{l}\n"))
        .collect();
    assert!(
        !reads_token(&commented, &leaf),
        "a doc comment is not a reader"
    );
}

#[test]
fn control_theme_struct_parse() {
    let src = theme_source();
    let ramps: BTreeMap<String, usize> =
        ["TypeScale", "SpacingScale", "RadiusScale", "ElevationScale"]
            .into_iter()
            .map(|n| (n.to_string(), struct_fields(&src, n).len()))
            .collect();
    assert_eq!(
        ramps,
        BTreeMap::from([
            ("TypeScale".to_string(), 5),
            ("SpacingScale".to_string(), 5),
            ("RadiusScale".to_string(), 4),
            // w3-02 retired `none`: the absence of elevation is not a value;
            // w3-04 added `page` / `drag` / `floating` (private shadows that
            // left widget bodies), each with its production reader.
            ("ElevationScale".to_string(), 5),
        ]),
        "the ramp structs parse into their steps"
    );
    let fields = struct_fields(
        "pub struct T {\n    /// doc\n    pub a: f32,\n    #[cfg(x)]\n    pub b_c: Color,\n}\n",
        "T",
    );
    assert_eq!(
        fields,
        vec![
            ("a".to_string(), "f32".to_string()),
            ("b_c".to_string(), "Color".to_string())
        ],
        "doc comments and attributes are not fields"
    );
}
