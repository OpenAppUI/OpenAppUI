//! ===========================================================================
//! **Every colour a style can carry is expressible as a THEME ROLE.**
//! ===========================================================================
//!
//! role-valued-colors half 2. A colour builder that takes only a `Color` makes
//! an app choose between two bad answers: thread a theme signal through its
//! own widget tree, or hard-code a constant that then ignores the theme, every
//! `with_theme` scope, and — the one that matters most — the accessibility
//! adaptation, which runs on the THEME (`Theme::adapted_for_accessibility`)
//! and so reaches a role automatically and a literal never.
//!
//! This arm closes the set BY CONSTRUCTION instead of by a list someone keeps
//! up to date: it reads the colour-bearing fields of `Style`, `StyleProps` and
//! the three part kinds out of the source, and requires each one to be
//! role-capable or to carry a written rejection saying why it cannot be.
//!
//! # The three answers a field may give
//!
//! * **role-capable** — its type names `ThemeColor` (directly, or through
//!   `Background`, the enum whose colour arm holds one), OR it names a struct
//!   declared in `openapp-style` whose every colour field is itself
//!   role-capable (`Border`, `Outline`, `ShadowStyle`). That second route is read from the carrier's own
//!   source, not from a list: `Border` and `Outline` KEEP their names as
//!   role-capable declarations (the ruled arrangement), so no type name can
//!   tell a flipped `Border` from an unflipped one — only its `color` field
//!   can, and a carrier whose colour reverts to a literal stops being accepted
//!   the same day.
//! * **`ROLE-REJECTED: <reason>`** — a marker comment on the field. The one
//!   standing rejection is `openapp_paint::Shadow.color`: `Shadow` lives in
//!   the paint leaf, which knows nothing about themes, and `ShadowKey` hashes
//!   that colour to key its rasters — a cache key may not hold an unresolved
//!   value (see the sibling arm below). Gradient and image paints are rejected
//!   for the same boundary reason: their stops belong to `openapp-paint`.
//! * **`ROLE-PENDING: <reason>`** — a field whose carrier is designed but not
//!   yet built. This arm stays RED on a pending field ON PURPOSE, so the work
//!   cannot be quietly forgotten; it is not an exemption.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use crate::style_schema_source;

/// `(crate-relative label, path, struct name)` for every style carrier whose
/// fields this arm classifies.
const CARRIERS: &[(&str, &str, &str)] = &[
    ("openapp-style", "../openapp-style/src/style.rs", "Style"),
    (
        "openapp-style",
        "../openapp-style/src/style_props.rs",
        "StyleProps",
    ),
    (
        "openapp-widget",
        "../openapp-widget/src/parts.rs",
        "SurfaceStyle",
    ),
    (
        "openapp-widget",
        "../openapp-widget/src/parts.rs",
        "InkSurfaceStyle",
    ),
    (
        "openapp-widget",
        "../openapp-widget/src/parts.rs",
        "HairlineStyle",
    ),
];

/// Types that CARRY a colour. A field whose type names one of these is in
/// scope for the question "can this be a role?".
const COLOUR_BEARING: &[&str] = &[
    "Color",
    "Paint",
    "Border",
    "Outline",
    "Shadow",
    "ShadowStyle",
];

/// Types that make a colour role-capable BY NAME — `ThemeColor` itself and
/// `Background`, an enum (the struct reader below cannot see through it).
///
/// Every style-side STRUCT carrier (`Border`, `Outline`, `ShadowStyle`) is
/// judged by what it holds instead, and deliberately NOT listed: a name here
/// would also make the builder arm demand a colour door for its builder, and
/// a shadow is not a colour. A carrier's role enters through its own
/// constructor, which `every_style_carrier_has_a_constructor_that_takes_a_role`
/// requires.
const ROLE_CAPABLE: &[&str] = &["ThemeColor", "Background"];

/// Looks up a type's `(field, type, notes)` rows by type name, if it is known.
type Carrier = dyn Fn(&str) -> Option<Vec<(String, String, String)>>;

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The `pub <name>: <type>` fields of `struct <name>` in `text`, each with the
/// comment block directly above it (where a marker lives).
fn fields_of(text: &str, name: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let Some(start) = text.find(&format!("pub struct {name} {{")) else {
        panic!("struct {name} not found — this arm's carrier list is stale");
    };
    // The one lexer (`xtask::walk`): fields are read in its comment-blanked
    // view, and a field's notes are the comments (doc or plain) between it and
    // the code line above it.
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let view = lexed.without_comments();
    let notes = |from: usize, to: usize| -> String {
        lexed
            .comments()
            .filter(|c| c.range.start >= from && c.range.end <= to)
            .map(|c| format!("{}\n", c.text.trim()))
            .collect()
    };
    let mut notes_from = start;
    let mut depth = 0usize;
    let mut at = start;
    for line in view[start..].split_inclusive('\n') {
        let line_at = at;
        at += line.len();
        depth += line.matches('{').count();
        depth = depth.saturating_sub(line.matches('}').count());
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub ") {
            if let Some((fname, ftype)) = rest.split_once(':') {
                let ftype = ftype.trim().trim_end_matches(',').to_string();
                if !fname.contains('(') {
                    out.push((fname.trim().to_string(), ftype, notes(notes_from, line_at)));
                    notes_from = at;
                    continue;
                }
            }
        }
        if !trimmed.is_empty() {
            notes_from = at;
        }
        if depth == 0 && trimmed.ends_with('}') {
            break;
        }
    }
    out
}

/// Follow actual same-source struct composition without erasing its field path.
/// Leaf docs remain on the leaf; an outer comment cannot exempt nested colours.
fn composed_fields(text: &str, name: &str) -> Vec<(String, String, String)> {
    fn spelling(ty: &syn::Type) -> String {
        let syn::Type::Path(ty) = ty else {
            panic!("unsupported carrier field type")
        };
        assert!(
            ty.qself.is_none(),
            "qualified-self carrier type needs explicit resolution"
        );
        ty.path
            .segments
            .iter()
            .map(|segment| {
                let args = match &segment.arguments {
                    syn::PathArguments::None => String::new(),
                    syn::PathArguments::AngleBracketed(args) => format!(
                        "<{}>",
                        args.args
                            .iter()
                            .map(|arg| {
                                let syn::GenericArgument::Type(ty) = arg else {
                                    panic!("unsupported carrier type argument")
                                };
                                spelling(ty)
                            })
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                    _ => panic!("unsupported parenthesized carrier type"),
                };
                format!("{}{args}", segment.ident)
            })
            .collect::<Vec<_>>()
            .join("::")
    }
    let parsed = syn::parse_file(text).expect("valid carrier source");
    let mut structs = std::collections::BTreeMap::new();
    for item in &parsed.items {
        if let syn::Item::Struct(item) = item {
            assert!(
                structs.insert(item.ident.to_string(), item).is_none(),
                "duplicate carrier declaration: {}",
                item.ident
            );
        }
    }
    fn collect(
        structs: &std::collections::BTreeMap<String, &syn::ItemStruct>,
        name: &str,
        prefix: &str,
        active: &mut Vec<String>,
    ) -> Vec<(String, String, String)> {
        assert!(
            !active.iter().any(|item| item == name),
            "cyclic carrier composition: {active:?} -> {name}"
        );
        let item = structs
            .get(name)
            .expect("real composed carrier declaration");
        assert!(
            matches!(item.vis, syn::Visibility::Public(_)),
            "carrier must remain public: {name}"
        );
        active.push(name.to_string());
        let mut result = Vec::new();
        for field in item
            .fields
            .iter()
            .filter(|field| matches!(field.vis, syn::Visibility::Public(_)))
        {
            let field_name = field
                .ident
                .as_ref()
                .expect("named public carrier field")
                .to_string();
            let path = if prefix.is_empty() {
                field_name
            } else {
                format!("{prefix}.{field_name}")
            };
            let nested = match &field.ty {
                syn::Type::Path(ty) if ty.qself.is_none() && ty.path.segments.iter().all(|part|
                    matches!(part.arguments, syn::PathArguments::None)) =>
                    ty.path.segments.last().map(|part| part.ident.to_string()).filter(|part| structs.contains_key(part)).map(|part| {
                        assert!(ty.path.leading_colon.is_none() && (ty.path.segments.len() == 1
                            || (ty.path.segments.len() == 2 && ty.path.segments[0].ident == "self")),
                            "qualified composed carrier needs explicit source resolution: {part}");
                        part
                    }),
                _ => None,
            };
            if let Some(nested) = nested {
                result.extend(collect(structs, &nested, &path, active));
            } else {
                let mut notes = String::new();
                for attr in field
                    .attrs
                    .iter()
                    .filter(|attr| attr.path().is_ident("doc"))
                {
                    let syn::Meta::NameValue(meta) = &attr.meta else {
                        panic!("literal carrier field docs required")
                    };
                    let syn::Expr::Lit(value) = &meta.value else {
                        panic!("literal carrier field docs required")
                    };
                    let syn::Lit::Str(value) = &value.lit else {
                        panic!("string carrier field docs required")
                    };
                    notes.push_str(&value.value());
                    notes.push('\n');
                }
                result.push((path, spelling(&field.ty), notes));
            }
        }
        assert!(!result.is_empty(), "empty composed carrier: {name}");
        let _ = active.pop();
        result
    }
    collect(&structs, name, "", &mut Vec::new())
}

/// Read the two generated carriers through their actual invocation/emitter.
/// Literal carriers follow their real composed fields to the same leaf reader.
fn carrier_fields(text: &str, name: &str) -> Vec<(String, String, String)> {
    if matches!(name, "Style" | "StyleProps") {
        style_schema_source::generated_fields(
            text,
            &read("../openapp-style/src/style_fields.rs"),
            name,
        )
        .unwrap_or_else(|e| panic!("{name} generated declaration: {e}"))
    } else {
        composed_fields(text, name)
    }
}

/// Where a style-side colour CARRIER may be declared: a field whose type names
/// a struct declared here is classified THROUGH that struct's own fields.
const CARRIER_SOURCES: &str = "../openapp-style/src";

/// The identifiers a type spells, EXACTLY — `BorderStyle` is not `Border`,
/// and `ThemeColor` is not `Color`. Substring matching would have recursed
/// into the stroke-pattern enum and let `ThemeColor` count as a bare colour.
fn idents(ftype: &str) -> Vec<&str> {
    ftype
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Whether a type is in scope: it names a colour, or a carrier of one.
fn colour_bearing(ids: &[&str]) -> bool {
    ids.iter()
        .any(|i| COLOUR_BEARING.contains(i) || ROLE_CAPABLE.contains(i))
}

/// The fields of the struct `name` as declared in openapp-style, or `None`
/// when openapp-style declares no such struct — a leaf (`Color`, `Paint`) or
/// a type across the theme boundary (`openapp_paint::Shadow`).
fn style_carrier(name: &str) -> Option<Vec<(String, String, String)>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(CARRIER_SOURCES);
    let mut stack = vec![dir];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)
            .expect("read_dir openapp-style/src")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("read carrier source");
                if text.contains(&format!("pub struct {name} {{")) {
                    return Some(fields_of(&text, name));
                }
            }
        }
    }
    None
}

/// Whether the type spelled by `ids` can carry a ROLE: it names `ThemeColor`
/// or a listed carrier, or EVERY colour-bearing name in it is a struct (found
/// by `carrier`) whose every colour field is itself role-capable.
fn role_capable(ids: &[&str], carrier: &Carrier, depth: usize) -> bool {
    if ids.iter().any(|i| ROLE_CAPABLE.contains(i)) {
        return true;
    }
    if depth > 4 {
        return false;
    }
    let bearing: Vec<&&str> = ids.iter().filter(|i| COLOUR_BEARING.contains(i)).collect();
    !bearing.is_empty()
        && bearing.iter().all(|name| {
            let Some(fields) = carrier(name) else {
                return false;
            };
            let colours: Vec<_> = fields
                .iter()
                .filter(|(_, t, _)| colour_bearing(&idents(t)))
                .collect();
            !colours.is_empty()
                && colours
                    .iter()
                    .all(|(_, t, _)| role_capable(&idents(t), carrier, depth + 1))
        })
}

/// Classify one field. `None` ⇒ it carries no colour and is out of scope.
fn verdict(field: &str, ftype: &str, notes: &str) -> Option<Result<String, String>> {
    verdict_with(field, ftype, notes, &style_carrier)
}

/// [`verdict`] over an explicit carrier lookup, so the detector's own arm can
/// feed it synthetic carriers.
fn verdict_with(
    field: &str,
    ftype: &str,
    notes: &str,
    carrier: &Carrier,
) -> Option<Result<String, String>> {
    let ids = idents(ftype);
    if !colour_bearing(&ids) {
        return None;
    }
    if role_capable(&ids, carrier, 0) {
        return Some(Ok(format!("{field}: {ftype}")));
    }
    if let Some(i) = notes.find("ROLE-REJECTED:") {
        let reason = notes[i..].lines().next().unwrap_or("").trim();
        return Some(Ok(format!("{field}: {reason}")));
    }
    if let Some(i) = notes.find("ROLE-PENDING:") {
        let reason = notes[i..].lines().next().unwrap_or("").trim();
        return Some(Err(format!(
            "{field}: {ftype} — {reason} (a PENDING field stays red on purpose)"
        )));
    }
    Some(Err(format!(
        "{field}: {ftype} — carries a colour that cannot be named as a theme \
         role, and says nothing about why"
    )))
}

#[test]
fn every_colour_a_style_carries_is_expressible_as_a_role() {
    let mut offenders: Vec<String> = Vec::new();
    for (krate, rel, name) in CARRIERS {
        let text = read(rel);
        let fields = carrier_fields(&text, name);
        assert!(
            !fields.is_empty(),
            "{krate}::{name} parsed to no fields — the parser is stale, not the source"
        );
        for (field, ftype, notes) in fields {
            if let Some(Err(why)) = verdict(&field, &ftype, &notes) {
                offenders.push(format!("{krate}::{name}.{why}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} style colour(s) an app cannot name as a theme role. A literal \
         ignores the theme, every `with_theme` scope, and the accessibility \
         adaptation that runs on the theme — so an app that wants \"muted ink\" \
         has to thread a theme signal or hard-code a constant. Make each one \
         role-capable, or write a `ROLE-REJECTED: <reason>` on the field:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The detector reads real source: it finds the colour-bearing fields and
/// ignores the rest, so a weakened parser (one that finds nothing) fails here
/// rather than passing the arm above vacuously.
#[test]
fn detector_classifies_the_three_answers_and_ignores_colourless_fields() {
    let src = r#"
pub struct Probe {
    /// A role-capable colour.
    pub color: Option<ThemeColor>,
    /// ROLE-REJECTED: the paint leaf is theme-ignorant.
    pub shadow: Option<Shadow>,
    /// ROLE-PENDING: the carrier is designed, not built.
    pub glow: Option<Color>,
    /// A bare colour with nothing said about it.
    pub tint: Option<Color>,
    /// Not a colour at all.
    pub padding: Option<Insets>,
}
"#;
    let fields = fields_of(src, "Probe");
    assert_eq!(fields.len(), 5, "every `pub` field is read: {fields:?}");
    let verdicts: Vec<_> = fields.iter().map(|(f, t, n)| verdict(f, t, n)).collect();
    assert!(
        verdicts[0].as_ref().expect("in scope").is_ok(),
        "ThemeColor is role-capable"
    );
    assert!(
        verdicts[1].as_ref().expect("in scope").is_ok(),
        "a written rejection is an answer"
    );
    assert!(
        verdicts[2].as_ref().expect("in scope").is_err(),
        "PENDING stays red"
    );
    assert!(
        verdicts[3].as_ref().expect("in scope").is_err(),
        "a silent bare colour is an offender"
    );
    assert!(verdicts[4].is_none(), "a colourless field is out of scope");
}

/// A carrier that KEEPS ITS NAME is judged by what it holds. `Border` became
/// a role-capable declaration without changing its name, so this arm feeds the
/// detector the same field type over two carriers — one holding a
/// `ThemeColor`, one holding a bare `Color` — and requires opposite answers.
/// A detector that trusted names (the shape that hid the flipped `Border` from
/// this arm once) answers both the same and fails here.
#[test]
fn a_carrier_that_keeps_its_name_is_judged_by_what_it_holds() {
    let flipped = r#"
pub struct Border {
    pub color: ThemeColor,
    pub width: f32,
    pub style: BorderStyle,
}
"#;
    let reverted = flipped.replace("pub color: ThemeColor", "pub color: Color");
    let lookup =
        |src: String| move |name: &str| (name == "Border").then(|| fields_of(&src, "Border"));
    let ty = "Option<MaybeSignal<Border>>";
    assert!(
        verdict_with("border", ty, "", &lookup(flipped.to_string()))
            .expect("a border carries a colour")
            .is_ok(),
        "a carrier whose colour field is a `ThemeColor` is role-capable"
    );
    assert!(
        verdict_with("border", ty, "", &lookup(reverted))
            .expect("a border carries a colour")
            .is_err(),
        "the SAME name over a bare `Color` is an offender again"
    );
    assert!(
        verdict_with("border", ty, "", &|_: &str| None)
            .expect("a border carries a colour")
            .is_err(),
        "a carrier the style crate does not declare (across the theme \
         boundary, like `openapp_paint::Shadow`) is never role-capable by name"
    );
    assert!(
        verdict_with("style", "Option<BorderStyle>", "", &|_: &str| None).is_none(),
        "`BorderStyle` is not `Border`: identifiers match exactly"
    );
    // Non-vacuity: the REAL lookup finds the real declaration and its colour.
    let real = style_carrier("Border").expect("openapp-style declares `pub struct Border`");
    assert!(
        real.iter().any(|(f, _, _)| f == "color"),
        "the real `Border` parsed to a colour field: {real:?}"
    );
    assert!(
        style_carrier("Shadow").is_none(),
        "`Shadow` lives in the paint leaf, not in openapp-style"
    );
}

/// Every style-side STRUCT carrier the arm above accepts reaches a role
/// through its OWN constructor — `Border::solid(w, ColorRole::Primary)`,
/// `Outline::new(.., role)`, `ShadowStyle::new(.., role)`. Its builders take
/// the carrier, not a colour, so this is where "an app can name the role the
/// field promises" is proved for them. Derived, not listed: the carriers are
/// exactly the ones the classifier resolved structurally.
#[test]
fn every_style_carrier_has_a_constructor_that_takes_a_role() {
    let mut carriers: Vec<String> = Vec::new();
    for (_, path, name) in CARRIERS {
        for (_, ftype, _) in carrier_fields(&read(path), name) {
            for id in idents(&ftype) {
                if COLOUR_BEARING.contains(&id)
                    && !carriers.iter().any(|c| c == id)
                    && style_carrier(id).is_some()
                {
                    carriers.push(id.to_string());
                }
            }
        }
    }
    assert!(
        carriers.len() >= 3,
        "expected the struct carriers Border / Outline / ShadowStyle, found \
         {carriers:?} — the classifier or the carrier reader is stale"
    );
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(CARRIER_SOURCES);
    let sources: Vec<String> = std::fs::read_dir(&dir)
        .expect("read_dir openapp-style/src")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .map(|p| std::fs::read_to_string(p).expect("read carrier source"))
        .collect();
    let mut offenders = Vec::new();
    for carrier in &carriers {
        let head = format!("impl {carrier} {{");
        let takes_role = sources.iter().any(|text| {
            text.match_indices(&head).any(|(at, _)| {
                let rest = &text[at..];
                let block = &rest[..rest.find("\n}").unwrap_or(rest.len())];
                block.lines().any(|l| {
                    let l = l.trim();
                    l.starts_with("pub fn ")
                        && (l.contains("impl Into<ThemeColor>")
                            || l.contains("impl IntoThemeColor"))
                })
            })
        });
        if !takes_role {
            offenders.push(carrier.clone());
        }
    }
    assert!(
        offenders.is_empty(),
        "style carrier(s) {offenders:?} hold a role-capable colour but offer no \
         `pub fn` taking `impl Into<ThemeColor>` / `impl IntoThemeColor`, so an \
         app can only reach the role by a struct literal spelling `ThemeColor` \
         by hand"
    );
}

/// Crates and modules whose types are CACHE KEYS or raster keys.
const KEY_SOURCES: &[&str] = &[
    "../openapp-paint/src",
    "../openapp-widgets/src/field_paragraph_cache.rs",
];

#[test]
fn no_paint_or_raster_cache_key_names_an_unresolved_colour() {
    // Every ink-keyed cache in the framework keys on the RESOLVED colour:
    // `PaintCacheKey` (`color_rgba_u32`), `ShadowKey` (hashes the shadow's
    // RGBA), `field_paragraph_cache::TypographyKey` (resolved colour packed as
    // RGBA), `Text::cached_paragraph` (documented to match `PaintCacheKey`),
    // and the icon C1a raster cache (`(size, scale_factor, tint)`).
    //
    // Once a style colour can be a ROLE, two roles that resolve differently
    // under two themes compare EQUAL while unresolved — so a cache that keyed
    // on the style side would serve one theme's pixels for another's. The
    // boundary that makes this impossible is simple and worth holding: the
    // paint layer never learns the word.
    let mut offenders: Vec<String> = Vec::new();
    for rel in KEY_SOURCES {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
        let files: Vec<PathBuf> = if root.is_dir() {
            let mut v = Vec::new();
            let mut stack = vec![root.clone()];
            while let Some(dir) = stack.pop() {
                for entry in std::fs::read_dir(&dir).expect("read_dir").flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().is_some_and(|e| e == "rs") {
                        v.push(p);
                    }
                }
            }
            v
        } else {
            vec![root]
        };
        for f in files {
            let text = std::fs::read_to_string(&f).expect("read");
            for (i, line) in xtask::walk::lex(&text)
                .expect("source-presence input must lex")
                .without_comments()
                .lines()
                .enumerate()
            {
                let code = line;
                if code.contains("ThemeColor") {
                    offenders.push(format!("{}:{}", f.display(), i + 1));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} place(s) where the paint layer or a cache key names an UNRESOLVED \
         colour. A cache key must hold the resolved value: two roles compare \
         equal across a theme change, so a style-keyed cache would serve one \
         theme's pixels under another. Resolve first, then key:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// THE DOOR — a role-capable FIELD is worth nothing if its BUILDER is not
// ─────────────────────────────────────────────────────────────────────────────

/// The files that define the colour builders of the three style axes.
const BUILDER_SOURCES: &[&str] = &[
    "../openapp-widget/src/styled.rs",
    "../openapp-widget/src/parts.rs",
];

/// The ONE colour door. `impl Into<MaybeSignal<ThemeColor>>` cannot express it
/// (the orphan rule refuses `From<Color> for MaybeSignal<ThemeColor>`), so a
/// local trait is the shape, and there must be exactly one of it.
const DOOR: &str = "impl IntoThemeColor";

/// The style crate, where a delegating door would have to live.
const STYLE_SRC: &str = "../openapp-style/src";

/// Doors a builder may take INSTEAD of [`DOOR`] — and only those that provably
/// reach it.
///
/// A background is not only a colour: it may be a gradient or an image, which
/// no theme role can name, so its builder takes a wider trait. That is safe
/// exactly when the wider trait's colour half is a BLANKET impl over
/// [`DOOR`]'s trait — `impl<T: IntoThemeColor> IntoBackground for T` — because
/// then every shape the one door admits reaches the field automatically and
/// nothing can reach it another way. A trait that merely lists some colour
/// shapes by hand is NOT accepted here: it would drift.
///
/// Read from source, so a delegating door added by a later commit
/// (`ShadowStyle`) is recognised the day it appears, and one whose blanket
/// impl is later narrowed stops being recognised the day that happens.
fn delegating_doors() -> Vec<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(STYLE_SRC);
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)
            .expect("read_dir openapp-style/src")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read");
            for line in xtask::walk::lex(&text)
                .expect("source-presence input must lex")
                .without_comments()
                .lines()
            {
                let code = line.trim();
                // `impl<T: IntoThemeColor> IntoBackground for T {`
                let Some(rest) = code.strip_prefix("impl<T: IntoThemeColor>") else {
                    continue;
                };
                let Some(name) = rest.split_whitespace().next() else {
                    continue;
                };
                if rest.trim_end_matches(" {").ends_with("for T") {
                    out.push(format!("impl {name}"));
                }
            }
        }
    }
    out
}

fn assigned_self_field(code: &str, signature: &str) -> Option<String> {
    fn path(expr: &syn::Expr) -> Option<Vec<String>> {
        match expr {
            syn::Expr::Path(value) if value.path.is_ident("self") => Some(Vec::new()),
            syn::Expr::Field(value) => {
                let syn::Member::Named(field) = &value.member else {
                    return None;
                };
                let mut parts = path(&value.base)?;
                parts.push(field.to_string());
                Some(parts)
            }
            _ => None,
        }
    }
    let syn::Expr::Assign(assign) = syn::parse_str::<syn::Expr>(code.trim_end_matches(';')).ok()?
    else {
        return None;
    };
    let mut target = path(&assign.left)?;
    if target.is_empty() {
        return None;
    }
    if let syn::Expr::MethodCall(call) = assign.right.as_ref() {
        let function = syn::parse_str::<syn::ImplItemFn>(&format!("{signature} }}")).ok()?;
        let inputs: Vec<_> = function
            .sig
            .inputs
            .iter()
            .filter_map(|input| match input {
                syn::FnArg::Typed(input) => Some(input.pat.as_ref()),
                _ => None,
            })
            .collect();
        let forwards_input = match (inputs.as_slice(), call.args.first()) {
            ([syn::Pat::Ident(input)], Some(syn::Expr::Path(argument))) if call.args.len() == 1 => {
                argument.path.is_ident(&input.ident)
            }
            _ => false,
        };
        if path(&call.receiver).as_ref() == Some(&target) && forwards_input {
            target.push(call.method.to_string());
        }
    }
    Some(target.join("."))
}
fn missing_composed_builders(
    expected: &[(String, String)],
    seen: &[(String, String)],
) -> Vec<(String, String)> {
    expected
        .iter()
        .filter(|(_, field)| field.contains('.'))
        .filter(|pair| !seen.contains(pair))
        .cloned()
        .collect()
}

/// `(signature, carrier type, assigned field)` for every builder method in
/// `text` that writes a style field.
///
/// The CARRIER is read from the source, not assumed: a write through
/// `base(&mut self)` targets the `StyleProps` that helper returns, and a write
/// through `self` targets the type of the enclosing `impl`. Pairing a builder
/// with its carrier is what keeps `HairlineStyle::color` from being judged by
/// what `Style::color` happens to be.
fn builders_assigning(rel: &str, text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut signature = String::new();
    let mut in_signature = false;
    let mut enclosing = String::new();
    // The one lexer's comment-blanked view (`xtask::walk`): a commented-out
    // builder is no builder.
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    for line in lexed.without_comments().lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("impl ")
            .or_else(|| trimmed.strip_prefix("pub trait "))
            .or_else(|| trimmed.strip_prefix("trait "))
        {
            enclosing = rest
                .split([' ', '<', '{', ':'])
                .find(|t| !t.is_empty())
                .unwrap_or("")
                .to_string();
        }
        if trimmed.contains("fn ") && trimmed.contains('(') {
            signature.clear();
            in_signature = true;
        }
        if in_signature {
            signature.push_str(trimmed);
            signature.push(' ');
            if trimmed.ends_with('{') || trimmed.ends_with(';') {
                in_signature = false;
            }
            continue;
        }
        let assign = |lhs: &str| -> Option<String> {
            let i = trimmed.find(lhs)?;
            let rest = &trimmed[i + lhs.len()..];
            let field: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let after = rest[field.len()..].trim_start();
            (!field.is_empty() && after.starts_with('=') && !after.starts_with("=="))
                .then_some(field)
        };
        if let Some(field) = assign("base(&mut self).") {
            out.push((
                format!("{rel}: {}", signature.trim()),
                String::from("StyleProps"),
                field,
            ));
        } else if let Some(field) = assigned_self_field(trimmed, &signature) {
            out.push((
                format!("{rel}: {}", signature.trim()),
                enclosing.clone(),
                field,
            ));
        }
    }
    out
}

/// A field that CAN name a role but whose builder still takes a bare colour
/// leaves the role unreachable from app code — the field's type would be a
/// promise the public surface does not keep.
#[test]
fn every_role_capable_field_has_a_builder_that_accepts_a_role() {
    // The (carrier, field) set is DERIVED, not listed: it is exactly what the
    // arm above certified role-capable. When the next commit widens a field,
    // this arm starts demanding its builder on the same day.
    let mut role_capable: Vec<(String, String)> = Vec::new();
    for (_, path, name) in CARRIERS {
        for (field, ftype, _) in carrier_fields(&read(path), name) {
            // Background is a direct role door too; its name contains neither
            // Color nor Paint. Struct carriers retain their constructor arm.
            if idents(&ftype).iter().any(|id| ROLE_CAPABLE.contains(id)) {
                role_capable.push(((*name).to_string(), field));
            }
        }
    }
    assert!(
        !role_capable.is_empty(),
        "no role-capable field found — the carrier list or the field parser \
         is stale, and this arm would pass vacuously"
    );

    let doors = delegating_doors();
    let mut found = 0usize;
    let mut seen = Vec::new();
    let mut offenders: Vec<String> = Vec::new();
    for rel in BUILDER_SOURCES {
        for (signature, carrier, field) in builders_assigning(rel, &read(rel)) {
            if !role_capable
                .iter()
                .any(|(c, f)| *c == carrier && *f == field)
            {
                continue;
            }
            found += 1;
            seen.push((carrier.clone(), field.clone()));
            if !signature.contains(DOOR) && !doors.iter().any(|d| signature.contains(d)) {
                offenders.push(format!("{signature}  [writes `{carrier}.{field}`]"));
            }
        }
    }
    let missing = missing_composed_builders(&role_capable, &seen);
    assert!(
        missing.is_empty(),
        "composed role fields lost their actual builder forwarding: {missing:?}"
    );
    assert!(
        found > 0,
        "no builder assigns any of {role_capable:?} — the detector found \
         nothing to check, which is not the same as finding nothing wrong"
    );
    assert!(
        offenders.is_empty(),
        "{} colour builder(s) write a role-capable field but take neither \
         `{DOOR}` nor a door that delegates to it {doors:?}, so an app cannot \
         reach the role the field's own type promises:\n{}",
        offenders.len(),
        offenders.join("\n")
    );
}

/// The delegating-door reader finds a real one and rejects a hand-written
/// look-alike — otherwise the arm above would accept any trait whose name
/// happened to appear in a signature.
#[test]
fn a_delegating_door_is_recognised_only_when_it_blankets_the_one_door() {
    let doors = delegating_doors();
    assert!(
        doors.iter().any(|d| d == "impl IntoBackground"),
        "`IntoBackground`'s colour half is `impl<T: IntoThemeColor> \
         IntoBackground for T` in openapp-style, so it must be read as a \
         delegating door; got {doors:?}"
    );
    for d in &doors {
        assert!(
            d.starts_with("impl "),
            "a door is matched as a signature fragment: {d:?}"
        );
    }
}

/// The detector sees a builder that takes the door and one that does not.
#[test]
fn builder_detector_reads_multi_line_signatures() {
    let src = r#"
pub trait Styled {
    fn color(mut self, value: impl IntoThemeColor) -> Self
    where
        Self: Sized,
    {
        base(&mut self).color = Some(value.into_theme_color());
        self
    }
}

impl HairlineStyle {
    pub fn color(mut self, value: impl Into<MaybeSignal<Color>>) -> Self {
        self.color = Some(value.into());
        self
    }
}
"#;
    let found = builders_assigning("probe.rs", src);
    assert_eq!(found.len(), 2, "both builders are seen; got {found:?}");
    assert!(found[0].0.contains(DOOR), "the first takes the door");
    assert_eq!(
        (found[0].1.as_str(), found[0].2.as_str()),
        ("StyleProps", "color"),
        "a `base(&mut self)` write is attributed to StyleProps"
    );
    assert!(
        !found[1].0.contains(DOOR),
        "the second does not, and is an offender"
    );
    assert_eq!(
        (found[1].1.as_str(), found[1].2.as_str()),
        ("HairlineStyle", "color"),
        "a `self` write is attributed to the enclosing impl, so a part kind \
         is never judged by what `Style::color` happens to be"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// THE SEVEN SHAPES — compiled, not described
// ─────────────────────────────────────────────────────────────────────────────

/// Every input `IntoThemeColor` documents reaches a REAL builder call.
///
/// The rustdoc table on the trait lists seven accepted shapes. A table is
/// prose; this is the same seven rows as code, so the table cannot drift from
/// what the door actually admits — dropping an impl, or narrowing the bound to
/// something a `Signal<Color>` no longer satisfies, stops this compiling.
///
/// Four existing AP#18 pins already depend on the signal rows (`behav_31`'s
/// progressbar and text colour-signal repaint edges, `behav_32`'s
/// reactive-parity Divider, the styleable roster's `PaintSignal`), so the
/// signal shapes are load-bearing, not decoration.
#[test]
fn all_seven_declaration_shapes_compile_at_a_real_builder() {
    use openapp_paint::Color;
    use openapp_signals::{MaybeSignal, Signal, SignalScope};
    use openapp_style::{ColorRole, ThemeColor};
    use openapp_widget::Styled;
    use openapp_widgets::container;

    SignalScope::new().run(|| {
        openapp_widget::build_arena::paint_build(|| {
            // 1. a literal
            let _ = container().color(Color::rgb(0x33, 0x33, 0x33));
            // 2. a role
            let _ = container().color(ColorRole::OnBackgroundMuted);
            // 3. a wash of a role
            let _ = container().color(ThemeColor::RoleAlpha(ColorRole::Primary, 0x20));
            // 4. a bound `Signal<Color>`
            let sig: Signal<Color> = Signal::new(Color::rgb(1, 2, 3));
            let _ = container().color(sig);
            // 5. a `MaybeSignal<Color>` passed through
            let _ = container().color(MaybeSignal::value(Color::rgb(4, 5, 6)));
            // 6. a `Signal<ThemeColor>` — an app swapping a ROLE at runtime
            let role_sig: Signal<ThemeColor> = Signal::new(ColorRole::Error.into());
            let _ = container().color(role_sig);
            // 7. a `MaybeSignal<ThemeColor>` forwarded verbatim
            let _ = container().color(MaybeSignal::value(ThemeColor::Role(ColorRole::Success)));
            container()
        });
    });
}

/// The same seven shapes reach `.background(..)` — and the four a colour can
/// never be reach it too.
///
/// `background` takes the WIDER `IntoBackground` door, and the arm above
/// accepts that because its colour half is a blanket impl over
/// `IntoThemeColor`. This is that claim COMPILED: if the blanket were ever
/// replaced by a hand-written subset, the rows below start failing one by one
/// instead of the source-level check quietly going on passing.
#[test]
fn every_background_shape_compiles_including_the_ones_no_role_can_name() {
    use openapp_paint::{Color, Paint};
    use openapp_signals::{MaybeSignal, Signal, SignalScope};
    use openapp_style::{ColorRole, ThemeColor};
    use openapp_widget::Styled;
    use openapp_widgets::container;

    SignalScope::new().run(|| {
        openapp_widget::build_arena::paint_build(|| {
            // The seven colour shapes, through the blanket impl.
            let _ = container().background(Color::rgb(0x33, 0x33, 0x33));
            let _ = container().background(ColorRole::Surface);
            let _ = container().background(ThemeColor::RoleAlpha(ColorRole::Primary, 0x20));
            let colour: Signal<Color> = Signal::new(Color::rgb(1, 2, 3));
            let _ = container().background(colour);
            let _ = container().background(MaybeSignal::value(Color::rgb(4, 5, 6)));
            let role_sig: Signal<ThemeColor> = Signal::new(ColorRole::Error.into());
            let _ = container().background(role_sig);
            let _ =
                container().background(MaybeSignal::value(ThemeColor::Role(ColorRole::Success)));

            // And the paint shapes — a gradient or an image is why the door is
            // wider than the colour one. Every pre-card call site is one of
            // these, so they are also the compatibility pin.
            let _ = container().background(Paint::Solid(Color::rgb(7, 8, 9)));
            let paint: Signal<Paint> = Signal::new(Paint::TRANSPARENT);
            let _ = container().background(paint.clone());
            let _ = container().background(paint.read_only());
            let _ = container().background(MaybeSignal::value(Paint::TRANSPARENT));
            container()
        });
    });
}

/// The PART axis has its own builders — the same doors must open there.
///
/// `Styled` and the part kinds are separate surfaces: a door proved on one
/// says nothing about the other, which is exactly the mistake the carrier
/// attribution in `builders_assigning` exists to prevent. So the shapes are
/// compiled at a real part builder too, including the one a part can take and
/// a colour cannot (a `Paint`).
#[test]
fn every_part_kind_builder_takes_a_role_at_the_call_site() {
    use openapp_paint::{Color, Paint};
    use openapp_signals::{MaybeSignal, Signal, SignalScope};
    use openapp_style::{ColorRole, ThemeColor};
    use openapp_widget::{HairlineStyle, InkSurfaceStyle, SurfaceStyle};

    SignalScope::new().run(|| {
        // SURFACE — background only.
        let _ = SurfaceStyle::new().background(ColorRole::Surface);
        let _ = SurfaceStyle::new().background(ThemeColor::RoleAlpha(ColorRole::Primary, 0x20));
        let _ = SurfaceStyle::new().background(Paint::TRANSPARENT);
        let bg: Signal<Paint> = Signal::new(Paint::TRANSPARENT);
        let _ = SurfaceStyle::new().background(bg);

        // INK SURFACE — background AND colour.
        let _ = InkSurfaceStyle::new()
            .background(ColorRole::Surface)
            .color(ColorRole::OnBackgroundMuted);
        let ink: Signal<Color> = Signal::new(Color::rgb(1, 2, 3));
        let _ = InkSurfaceStyle::new().color(ink);
        let _ =
            InkSurfaceStyle::new().color(MaybeSignal::value(ThemeColor::Role(ColorRole::Error)));

        // SHADOW — a carrier: the role enters through `ShadowStyle::new`, and
        // a literal `Shadow` (every pre-card call site) still fits the door.
        let lifted = openapp_style::ShadowStyle::new(
            openapp_geo::Point::new(0.0, 2.0),
            4.0,
            0.0,
            ColorRole::OnBackground,
        );
        let _ = SurfaceStyle::new().shadow(lifted);
        let _ = InkSurfaceStyle::new().shadow(openapp_paint::Shadow::NONE);
        let lifted_sig: Signal<openapp_style::ShadowStyle> = Signal::new(lifted);
        let _ = SurfaceStyle::new().shadow(lifted_sig);

        // HAIRLINE — colour only.
        let _ = HairlineStyle::new().color(ColorRole::OnBackgroundMuted);
        let _ = HairlineStyle::new().color(Color::rgb(4, 5, 6));
        let role: Signal<ThemeColor> = Signal::new(ColorRole::Warning.into());
        let _ = HairlineStyle::new().color(role);
    });
}

#[test]
fn carrier_reader_follows_composition_and_rejects_nested_literal_colour() {
    let source = "pub struct SurfaceStyle {\n    pub background: Option<Background>,\n}\n\
        pub struct InkSurfaceStyle {\n    pub surface: SurfaceStyle,\n    pub color: Option<ThemeColor>,\n}\n";
    let fields = composed_fields(source, "InkSurfaceStyle");
    assert_eq!(
        fields
            .iter()
            .map(|(name, _, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["surface.background", "color"]
    );
    assert!(fields
        .iter()
        .all(|(name, ty, docs)| verdict_with(name, ty, docs, &|_| None).unwrap().is_ok()));
    let reverted = source.replace("Option<Background>", "Option<Color>");
    let fields = composed_fields(&reverted, "InkSurfaceStyle");
    assert!(
        verdict_with(&fields[0].0, &fields[0].1, &fields[0].2, &|_| None)
            .unwrap()
            .is_err(),
        "a literal colour inside the composed surface remains an offender"
    );
    for decoy in [
        format!("const DECOY: &str = {source:?};\n{reverted}"),
        format!("/* {source} */\n{reverted}"),
    ] {
        let fields = composed_fields(&decoy, "InkSurfaceStyle");
        assert!(
            verdict_with(&fields[0].0, &fields[0].1, &fields[0].2, &|_| None)
                .unwrap()
                .is_err(),
            "strings and comments cannot supply a fake role-capable field type"
        );
    }
    let cyclic = source.replace("Option<Background>", "InkSurfaceStyle");
    assert!(std::panic::catch_unwind(|| composed_fields(&cyclic, "InkSurfaceStyle")).is_err());
    let foreign = source.replace("surface: SurfaceStyle", "surface: other::SurfaceStyle");
    assert!(std::panic::catch_unwind(|| composed_fields(&foreign, "InkSurfaceStyle")).is_err());
}
#[test]
fn composed_builder_reader_keeps_the_role_door_and_requires_real_forwarding() {
    let source = "impl InkSurfaceStyle {\n    pub fn background(mut self, value: impl IntoBackground) -> Self {\n\
        self.surface = self.surface.background(value);\n        self\n    }\n}\n";
    let expected = vec![(
        "InkSurfaceStyle".to_string(),
        "surface.background".to_string(),
    )];
    let found = builders_assigning("probe", source);
    assert_eq!(found.len(), 1);
    assert!(found[0].0.contains("impl IntoBackground"));
    assert!(missing_composed_builders(
        &expected,
        &found
            .iter()
            .map(|(_, owner, field)| (owner.clone(), field.clone()))
            .collect::<Vec<_>>()
    )
    .is_empty());
    let renamed = source.replace("value", "declaration");
    assert_eq!(
        builders_assigning("probe", &renamed)[0].2,
        "surface.background"
    );
    let bare = source.replace("impl IntoBackground", "Color");
    let found = builders_assigning("probe", &bare);
    assert_eq!((&found[0].1, &found[0].2), (&expected[0].0, &expected[0].1));
    assert!(!found[0].0.contains(DOOR) && !found[0].0.contains("impl IntoBackground"));
    for broken in [
        source.replace(
            "self.surface.background(value)",
            "self.other.background(value)",
        ),
        source.replace(
            "self.surface = self.surface.background(value);",
            "self.surface.background(value);",
        ),
        source.replace("background(value)", "background(Color::BLACK)"),
    ] {
        let found = builders_assigning("probe", &broken);
        assert_eq!(
            missing_composed_builders(
                &expected,
                &found
                    .iter()
                    .map(|(_, owner, field)| (owner.clone(), field.clone()))
                    .collect::<Vec<_>>()
            ),
            expected
        );
    }
}
