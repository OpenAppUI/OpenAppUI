//! Card `single-channel-roles`: a colour ROLE has ONE channel, the resolved
//! `Theme` (`ctx.app_theme()`, which a `with_theme` scope re-points).
//! `ComputedStyle` carries only real inherited / overlayable `Style`
//! properties, so no widget can read a role off the cascade.
//!
//! Before the card, `ComputedStyle` carried copies of `error`, `accent`
//! (← `primary`), `on_accent` (← `on_primary`) and `surface`. `with_theme` had
//! to install both channels, and readers split between them.
//!
//! Two arms:
//!
//! * **source**: every colour-carrying field of `ComputedStyle` (its type names
//!   a literal colour/paint or an unresolved colour carrier) is a `Style` property of the same name, typed
//!   `Option<that type>`, so a `Style` overlay can set it;
//! * **behaviour**: `ComputedStyle::from_theme` reads no colour role except the
//!   two that seed a property (`background` → `background`, `on_background` →
//!   `color`). Changing any other role leaves the cascade root identical (its
//!   whole `Debug` rendering), and changing a seed does move it. The role list
//!   is checked against every `Color` field of `Theme`, so a new role is
//!   covered or the arm fails.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use openapp_paint::Color;
use openapp_style::{ComputedStyle, Theme};

use super::style_schema_source;

fn src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn field_type(ty: &syn::Type) -> String {
    match ty {
        syn::Type::Path(p) if p.qself.is_none() => {
            let segment = p.path.segments.last().expect("type path");
            let mut out = segment.ident.to_string();
            match &segment.arguments {
                syn::PathArguments::None => {}
                syn::PathArguments::AngleBracketed(args) => {
                    let values: Vec<_> = args
                        .args
                        .iter()
                        .map(|arg| match arg {
                            syn::GenericArgument::Type(t) => field_type(t),
                            syn::GenericArgument::Lifetime(l) => format!("'{}", l.ident),
                            _ => panic!("repoint literal type argument reader"),
                        })
                        .collect();
                    out.push('<');
                    out.push_str(&values.join(","));
                    out.push('>');
                }
                _ => panic!("repoint literal type path reader"),
            }
            out
        }
        syn::Type::Reference(t) => format!("&{}", field_type(&t.elem)),
        syn::Type::Slice(t) => format!("[{}]", field_type(&t.elem)),
        syn::Type::Array(t) => format!("[{}; _]", field_type(&t.elem)),
        syn::Type::Tuple(t) => format!(
            "({})",
            t.elems.iter().map(field_type).collect::<Vec<_>>().join(",")
        ),
        _ => panic!("repoint literal field type reader"),
    }
}

/// Actual literal fields (ComputedStyle and Theme stay explicit in w4-04).
fn fields(source: &str, strukt: &str) -> Vec<(String, String)> {
    let parsed = syn::parse_file(source).expect("valid source");
    let matches: Vec<_> = parsed
        .items
        .into_iter()
        .filter_map(|i| match i {
            syn::Item::Struct(s) if s.ident == strukt => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(matches.len(), 1, "one real {strukt} declaration required");
    let fields: Vec<_> = matches[0]
        .fields
        .iter()
        .map(|field| {
            (
                field.ident.as_ref().expect("named field").to_string(),
                field_type(&field.ty),
            )
        })
        .collect();
    assert!(!fields.is_empty(), "{strukt} cannot be empty");
    fields
}

fn names_a_colour(ty: &str) -> bool {
    ty.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| {
            matches!(
                w,
                "Color"
                    | "Paint"
                    | "ThemeColor"
                    | "Background"
                    | "Border"
                    | "Outline"
                    | "ShadowStyle"
            )
        })
}

#[test]
fn every_colour_field_of_computed_style_is_an_overlayable_style_property() {
    let computed = fields(&src("src/computed.rs"), "ComputedStyle");
    let style: Vec<_> = style_schema_source::generated_fields(
        &src("src/style.rs"),
        &src("src/style_fields.rs"),
        "Style",
    )
    .expect("live generated Style declaration")
    .into_iter()
    .map(|(name, ty, _)| (name, ty))
    .collect();
    assert!(
        computed.iter().any(|(_, ty)| names_a_colour(ty)),
        "colour-carrier universe must not become empty"
    );
    let mut failures = Vec::new();
    for (name, ty) in computed.iter().filter(|(_, ty)| names_a_colour(ty)) {
        let want = format!("Option<{ty}>");
        match style.iter().find(|(n, _)| n == name) {
            Some((_, sty)) if *sty == want => {}
            Some((_, sty)) => failures.push(format!(
                "ComputedStyle.{name}: {ty} — `Style.{name}` is `{sty}`, want `{want}`"
            )),
            None => failures.push(format!(
                "ComputedStyle.{name}: {ty} — no `Style.{name}` property can set it, so it is a \
                 colour ROLE copied onto the cascade; read the role from `ctx.app_theme()`"
            )),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

type Poke = fn(&mut Theme, Color);

/// Every colour role of `Theme` except the two property seeds.
const ROLES: &[(&str, Poke)] = &[
    ("primary", |t, c| t.primary = c),
    ("secondary", |t, c| t.secondary = c),
    ("surface", |t, c| t.surface = c),
    ("on_primary", |t, c| t.on_primary = c),
    ("on_secondary", |t, c| t.on_secondary = c),
    ("on_background_muted", |t, c| t.on_background_muted = c),
    ("error", |t, c| t.error = c),
    ("on_error", |t, c| t.on_error = c),
    ("success", |t, c| t.success = c),
    ("on_success", |t, c| t.on_success = c),
    ("warning", |t, c| t.warning = c),
    ("on_warning", |t, c| t.on_warning = c),
    ("info", |t, c| t.info = c),
    ("on_info", |t, c| t.on_info = c),
    ("selection", |t, c| t.selection = c),
    ("on_selection", |t, c| t.on_selection = c),
];

/// The two roles that seed a real property of the cascade root.
const SEEDS: &[(&str, Poke)] = &[
    ("background", |t, c| t.background = c),
    ("on_background", |t, c| t.on_background = c),
];

const SENTINEL: Color = Color::rgb(0x01, 0x02, 0x03);

fn root(theme: &Theme) -> String {
    format!("{:?}", ComputedStyle::from_theme(theme))
}

#[test]
fn the_cascade_root_reads_no_colour_role_but_the_two_property_seeds() {
    // Card w3-26: `Theme`'s colour roles are the table's role lines
    // (`Theme::TOKENS`).
    let theme_roles: BTreeSet<String> = Theme::TOKENS
        .iter()
        .filter(|t| t.kind == openapp_style::TokenKind::Role)
        .map(|t| t.name.to_string())
        .collect();
    let covered: BTreeSet<String> = ROLES
        .iter()
        .chain(SEEDS)
        .map(|(n, _)| n.to_string())
        .collect();
    assert_eq!(
        covered, theme_roles,
        "the arm covers every `Color` role of `Theme`"
    );

    let mut failures = Vec::new();
    for base in [Theme::light(), Theme::dark()] {
        let stock = root(&base);
        for (name, poke) in ROLES {
            let mut t = base.clone();
            poke(&mut t, SENTINEL);
            if root(&t) != stock {
                failures.push(format!(
                    "is_dark={}: changing `Theme::{name}` changes `ComputedStyle::from_theme` — \
                     the role rides the cascade as well as the theme",
                    base.is_dark()
                ));
            }
        }
        for (name, poke) in SEEDS {
            let mut t = base.clone();
            poke(&mut t, SENTINEL);
            assert_ne!(
                root(&t),
                stock,
                "is_dark={}: `Theme::{name}` seeds a property of the cascade root",
                base.is_dark()
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
