//! Card `role-valued-colors`, part 1: the cascade's inherited ink has ONE read
//! path, `ComputedStyle::ink(&self, theme: &Theme) -> Color`.
//!
//! Every reader names the theme its node paints under
//! (`PaintCtx::app_theme()`, `GeometryCtx::app_theme`), so an ink that names a
//! colour ROLE resolves against the reading node's theme scope, not the scope
//! that declared it. The compiler enforces the one read path only while the
//! `color` field is not `pub`: a `pub` field lets any crate read the ink raw.
//!
//! Only the cascade itself (`openapp-style`) touches the raw field, to carry it
//! from parent to child.
//!
//! The second half of the file generalises the rule BY CONSTRUCTION to every
//! colour a computed style carries (`background` → `fill`, `border` →
//! `border` + `declared_border`, `outline` → `outline`, …): one theme-taking
//! door per field, no `pub` colour field, and no theme-free getter except a
//! `declared_<field>` accessor that documents what it must not be used for.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::PathBuf;

fn computed_rs() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/computed.rs");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The declaration line of field `name` inside `pub struct ComputedStyle {`.
fn field_line(source: &str, name: &str) -> String {
    let head = "pub struct ComputedStyle {";
    let start = source
        .find(head)
        .expect("`pub struct ComputedStyle {` is in computed.rs");
    for line in openapp_test_source::walk::lex(&source[start + head.len()..])
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
    {
        let t = line.trim();
        if t == "}" {
            break;
        }
        let decl = t
            .strip_prefix("pub(crate) ")
            .or_else(|| t.strip_prefix("pub "))
            .unwrap_or(t);
        if decl.split(':').next().map(str::trim) == Some(name) {
            return t.to_string();
        }
    }
    panic!("`ComputedStyle` declares a `{name}` field");
}

#[test]
fn the_cascade_ink_is_read_only_through_computed_style_ink() {
    let source = computed_rs();
    let decl = field_line(&source, "color");
    assert!(
        !decl.starts_with("pub "),
        "`ComputedStyle` declares its ink `{decl}`: a public field lets any crate read the \
         ink raw, bypassing `ComputedStyle::ink(&self, theme: &Theme)`, so an ink that names a \
         colour role would be read unresolved (or resolved against the wrong theme scope). \
         Keep the field crate-private."
    );
    assert!(
        source.contains("pub fn ink(&self, theme: &Theme) -> Color"),
        "`ComputedStyle::ink(&self, theme: &Theme) -> Color` is the one read path for the \
         cascade's ink"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// The GENERAL rule, by construction (role-valued-colors half 2, part B).
//
// The arm above pins the ink by name. The rule it stands for covers every
// colour a computed style carries, and a list of names would miss the next
// field. So this arm reads `ComputedStyle` out of the source and, for EVERY
// colour-bearing field, requires:
//
// * the field is not `pub` — a public field is a raw read past the door;
// * exactly ONE theme-taking door reads it (`pub fn …(&self, theme: &Theme)`)
//   — one role→theme door per field kind;
// * any theme-free `pub fn` that reads it is the declared accessor, named
//   `declared_<field>`, whose rustdoc says what it MUST NOT be used for and
//   names the door. A raw getter under any other name is how a colour gets
//   read unresolved without anyone noticing, so it is named here.
// ─────────────────────────────────────────────────────────────────────────

/// Types that carry a colour — the vocabulary of the widgets-side
/// role-capability arm, plus the style-side carriers themselves.
const COLOUR_BEARING: &[&str] = &[
    "Color",
    "Paint",
    "ThemeColor",
    "Background",
    "Border",
    "Outline",
    "Shadow",
    "ShadowStyle",
];

/// The identifiers a type spells, exactly (`BorderStyle` is not `Border`).
fn idents(t: &str) -> Vec<&str> {
    t.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|s| !s.is_empty())
        .collect()
}

/// `(name, type, is_pub)` for every field of `pub struct ComputedStyle {`.
fn computed_fields(source: &str) -> Vec<(String, String, bool)> {
    let head = "pub struct ComputedStyle {";
    let start = source
        .find(head)
        .expect("`pub struct ComputedStyle {` is in the source");
    let mut out = Vec::new();
    for line in openapp_test_source::walk::lex(&source[start + head.len()..])
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
    {
        let t = line.trim();
        if t == "}" {
            break;
        }
        if t.starts_with('#') || t.is_empty() {
            continue;
        }
        let (is_pub, decl) = if let Some(d) = t.strip_prefix("pub(crate) ") {
            (false, d)
        } else if let Some(d) = t.strip_prefix("pub ") {
            (true, d)
        } else {
            (false, t)
        };
        if let Some((name, ty)) = decl.split_once(':') {
            out.push((
                name.trim().to_string(),
                ty.trim().trim_end_matches(',').to_string(),
                is_pub,
            ));
        }
    }
    out
}

/// The text between the `{` at `open` and its matching `}`.
fn brace_body(text: &str, open: usize) -> &str {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &text[open + 1..open + i];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced braces after byte {open}");
}

/// A `pub fn` of `impl ComputedStyle`.
#[derive(Debug)]
struct Method {
    name: String,
    signature: String,
    rustdoc: String,
    body: String,
}

impl Method {
    fn takes_self(&self) -> bool {
        self.signature.contains("&self")
    }
    fn takes_theme(&self) -> bool {
        self.signature.contains("theme: &Theme")
    }
    /// Whether the body reads `self.<field>` (the whole identifier).
    fn reads(&self, field: &str) -> bool {
        let needle = format!("self.{field}");
        self.body.match_indices(&needle).any(|(i, _)| {
            !self.body[i + needle.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    }
}

/// Every `pub fn` of every `impl ComputedStyle {` block in `source`.
fn computed_methods(source: &str) -> Vec<Method> {
    let head = "impl ComputedStyle {";
    let mut out = Vec::new();
    for (at, _) in source.match_indices(head) {
        let block = brace_body(source, at + head.len() - 1);
        // A method's rustdoc is the doc block the one lexer attaches to it.
        let lexed = openapp_test_source::walk::lex(block).expect("source-presence input must lex");
        let mut offset = 0usize;
        for line in block.split_inclusive('\n') {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("pub fn ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let open = offset + block[offset..].find('{').expect("a fn body");
                out.push(Method {
                    name,
                    signature: block[offset..open].to_string(),
                    rustdoc: lexed
                        .doc_before(offset + line.len() - line.trim_start().len())
                        .iter()
                        .map(|c| format!("{}\n", c.text))
                        .collect(),
                    body: brace_body(block, open).to_string(),
                });
            }
            offset += line.len();
        }
    }
    out
}

/// Every way the colour fields of the `ComputedStyle` in `source` escape the
/// one-door rule, one line each.
fn door_offenders(source: &str) -> Vec<String> {
    let methods = computed_methods(source);
    let mut out = Vec::new();
    for (field, ty, is_pub) in computed_fields(source) {
        if !idents(&ty).iter().any(|i| COLOUR_BEARING.contains(i)) {
            continue;
        }
        if is_pub {
            out.push(format!(
                "ComputedStyle.{field}: {ty} is `pub` — any crate reads the declaration raw, \
                 past the door; make it `pub(crate)`"
            ));
        }
        let readers: Vec<&Method> = methods
            .iter()
            .filter(|m| m.takes_self() && m.reads(&field))
            .collect();
        let doors: Vec<&str> = readers
            .iter()
            .filter(|m| m.takes_theme())
            .map(|m| m.name.as_str())
            .collect();
        match doors.as_slice() {
            [] => out.push(format!(
                "ComputedStyle.{field}: {ty} has no theme-taking door \
                 (`pub fn …(&self, theme: &Theme)` reading `self.{field}`)"
            )),
            [_] => {}
            many => out.push(format!(
                "ComputedStyle.{field}: {ty} has {} theme-taking doors ({}) — one role→theme \
                 door per field kind",
                many.len(),
                many.join(", ")
            )),
        }
        for raw in readers.iter().filter(|m| !m.takes_theme()) {
            let declared = format!("declared_{field}");
            if raw.name != declared {
                out.push(format!(
                    "ComputedStyle::{}: a theme-free read of `{field}` under a name that does not \
                     say so — the only raw accessor is `{declared}()`",
                    raw.name
                ));
            } else if !raw.rustdoc.contains("MUST NOT")
                || !doors.iter().all(|d| raw.rustdoc.contains(d))
            {
                out.push(format!(
                    "ComputedStyle::{declared}: its rustdoc must say what it MUST NOT be used for \
                     and name the door ({})",
                    doors.join(", ")
                ));
            }
        }
    }
    out
}

#[test]
fn every_colour_a_computed_style_carries_is_read_through_one_theme_door() {
    let offenders = door_offenders(&computed_rs());
    assert!(
        offenders.is_empty(),
        "{} colour field(s) of `ComputedStyle` escape the one-door rule. A colour that can \
         name a ROLE is only right once it has met the theme of the node that paints it, so \
         every reader outside the cascade goes through one theme-taking door per field:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The detector against a synthetic `ComputedStyle`: every offence it exists
/// to name, and the clean shape it must accept — so a weakened parser that
/// finds nothing fails here instead of passing the arm above vacuously.
#[test]
fn the_door_detector_names_every_escape_and_accepts_the_ruled_shape() {
    let src = r#"
pub struct ComputedStyle {
    /// A role-capable ink behind its door.
    pub(crate) tint: ThemeColor,
    pub glow: Color,
    pub(crate) rim: Border,
    pub(crate) edge: Border,
    pub(crate) ring: Outline,
    pub(crate) halo: Background,
    pub padding: Insets,
    pub(crate) style: BorderStyle,
}

impl ComputedStyle {
    /// The door.
    pub fn tint_of(&self, theme: &Theme) -> Color {
        self.tint.resolve(theme)
    }

    pub fn glow_of(&self, theme: &Theme) -> Color {
        self.glow
    }

    pub fn edge(&self, theme: &Theme) -> ResolvedBorder {
        self.edge.resolve(theme)
    }

    /// The declaration, for layout. MUST NOT be used to get a colour — that
    /// is `edge(theme)`.
    pub fn declared_edge(&self) -> &Border {
        &self.edge
    }

    pub fn ring(&self, theme: &Theme) -> ResolvedOutline {
        self.ring.resolve(theme)
    }

    pub fn ring_raw(&self) -> &Outline {
        &self.ring
    }

    pub fn halo(&self, theme: &Theme) -> Paint {
        self.halo.resolve(theme)
    }

    pub fn halo_too(&self, theme: &Theme) -> Paint {
        { self.halo.resolve(theme) }
    }
}
"#;
    let found = door_offenders(src);
    let names = |needle: &str| found.iter().any(|o| o.contains(needle));
    assert!(
        names("ComputedStyle.glow: Color is `pub`"),
        "a public colour field: {found:#?}"
    );
    assert!(
        names("ComputedStyle.rim: Border has no theme-taking door"),
        "{found:#?}"
    );
    assert!(
        names("ComputedStyle::ring_raw"),
        "a raw getter under another name: {found:#?}"
    );
    assert!(
        names("halo: Background has 2 theme-taking doors"),
        "{found:#?}"
    );
    assert!(
        !found.iter().any(|o| o.contains("tint")
            || o.contains("edge")
            || o.contains("padding")
            || o.contains("style")),
        "the ruled shape — a door, and a `declared_` accessor that says what it must not \
         be used for — is accepted, and colourless fields are out of scope: {found:#?}"
    );
    assert_eq!(
        found.len(),
        4,
        "exactly the four planted offences: {found:#?}"
    );
    // A `declared_` accessor that does not say what it MUST NOT be used for.
    let quiet = src.replace("MUST NOT be used to get a colour", "is the declaration");
    assert!(
        door_offenders(&quiet)
            .iter()
            .any(|o| o.contains("declared_edge: its rustdoc")),
        "an undocumented declared accessor is named"
    );
}
