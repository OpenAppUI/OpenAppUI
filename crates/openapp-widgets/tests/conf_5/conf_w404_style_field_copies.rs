//! w4-04 design witness: independent, hand-enumerated style field projections.
//! Every established projection is an explicit, re-pointable source anchor.
#![forbid(unsafe_code)]

use std::{collections::BTreeSet, fs, path::PathBuf};
use syn::visit::{self, Visit};

const MECHANICAL: &[&str] = &[
    "color",
    "font_family",
    "font_weight",
    "font_style",
    "text_align",
    "line_height",
    "letter_spacing",
    "word_spacing",
    "text_decoration",
    "text_transform",
];

#[derive(Default)]
struct Members(BTreeSet<String>);
impl Members {
    fn insert(&mut self, member: &syn::Member) {
        if let syn::Member::Named(name) = member {
            self.0.insert(name.to_string());
        }
    }
}
impl<'ast> Visit<'ast> for Members {
    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        self.insert(&node.member);
        visit::visit_expr_field(self, node);
    }
    fn visit_field_value(&mut self, node: &'ast syn::FieldValue) {
        self.insert(&node.member);
        visit::visit_field_value(self, node);
    }
    fn visit_field_pat(&mut self, node: &'ast syn::FieldPat) {
        self.insert(&node.member);
        visit::visit_field_pat(self, node);
    }
}
fn repeats_fields(block: &syn::Block) -> bool {
    let mut seen = Members::default();
    seen.visit_block(block);
    MECHANICAL.iter().all(|name| seen.0.contains(*name))
}

#[derive(Clone, Copy)]
struct Site<'a> {
    owner: Option<&'a str>,
    trait_name: Option<&'a str>,
    method: &'a str,
}
impl Site<'_> {
    fn label(&self) -> String {
        match (self.owner, self.trait_name) {
            (Some(owner), Some(trait_name)) => {
                format!("<{owner} as {trait_name}>::{}", self.method)
            }
            (Some(owner), None) => format!("{owner}::{}", self.method),
            (None, _) => self.method.to_string(),
        }
    }
}
fn type_name(ty: &syn::Type) -> String {
    match ty {
        syn::Type::Path(path) => path.path.segments.last().unwrap().ident.to_string(),
        _ => "<non-path type>".into(),
    }
}
fn trait_name(path: &syn::Path) -> String {
    let segment = path.segments.last().unwrap();
    let mut name = segment.ident.to_string();
    if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
        let types: Vec<_> = args
            .args
            .iter()
            .filter_map(|arg| match arg {
                syn::GenericArgument::Type(ty) => Some(type_name(ty)),
                _ => None,
            })
            .collect();
        if !types.is_empty() {
            name.push_str(&format!("<{}>", types.join(",")));
        }
    }
    name
}

fn inspect_items(items: &[syn::Item], site: Site<'_>, found: &mut usize, manual: &mut bool) {
    for item in items {
        match item {
            syn::Item::Fn(f) if site.owner.is_none() && f.sig.ident == site.method => {
                *found += 1;
                *manual |= repeats_fields(&f.block);
            }
            syn::Item::Impl(i) => {
                let owner = type_name(&i.self_ty);
                let implemented = i.trait_.as_ref().map(|(_, path, _)| trait_name(path));
                if site.owner != Some(owner.as_str()) || site.trait_name != implemented.as_deref() {
                    continue;
                }
                for member in &i.items {
                    if let syn::ImplItem::Fn(f) = member {
                        if f.sig.ident == site.method {
                            *found += 1;
                            *manual |= repeats_fields(&f.block);
                        }
                    }
                }
            }
            syn::Item::Mod(module) => {
                if let Some((_, items)) = &module.content {
                    inspect_items(items, site, found, manual);
                }
            }
            _ => {}
        }
    }
}
fn manual_sites(source: &str, sites: &[Site<'_>]) -> Vec<String> {
    let parsed = syn::parse_file(source).expect("valid Rust source");
    let mut offenders = Vec::new();
    for &site in sites {
        let (mut found, mut manual) = (0, false);
        inspect_items(&parsed.items, site, &mut found, &mut manual);
        assert_eq!(
            found,
            1,
            "projection anchor {} must occur exactly once; a move or generated item \
            requires re-pointing this witness, never a silent green",
            site.label()
        );
        if manual {
            offenders.push(site.label());
        }
    }
    offenders
}

#[test]
fn style_projections_do_not_repeat_the_mechanical_field_roster() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-style/src");
    let sites: &[(&str, &[Site<'_>])] = &[
        (
            "cascade.rs",
            &[
                Site {
                    owner: None,
                    trait_name: None,
                    method: "cascade",
                },
                Site {
                    owner: None,
                    trait_name: None,
                    method: "cascade_inherited",
                },
                Site {
                    owner: None,
                    trait_name: None,
                    method: "merge_overlay",
                },
            ],
        ),
        (
            "style_props.rs",
            &[Site {
                owner: Some("StyleProps"),
                trait_name: Some("From<Style>"),
                method: "from",
            }],
        ),
        (
            "memo_eq_impls.rs",
            &[Site {
                owner: Some("Style"),
                trait_name: Some("MemoEq"),
                method: "memo_eq",
            }],
        ),
        (
            "computed.rs",
            &[Site {
                owner: Some("ComputedStyle"),
                trait_name: Some("PartialEq"),
                method: "eq",
            }],
        ),
    ];
    let mut offenders = Vec::new();
    for (file, sites) in sites {
        let source = fs::read_to_string(root.join(file)).expect("read projection owner");
        for site in manual_sites(&source, sites) {
            offenders.push(format!(
                "{file}::{site}: independently enumerates {MECHANICAL:?}"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "style field classification/projection is hand-copied:\n{}",
        offenders.join("\n")
    );
    assert_architecture(&root);
}

const PROJECT: Site<'static> = Site {
    owner: None,
    trait_name: None,
    method: "project",
};

#[test]
fn detector_rejects_a_manual_projection_but_accepts_a_shared_projection() {
    let manual = format!(
        "fn project(s: S) {{ {} }}",
        MECHANICAL
            .iter()
            .map(|f| format!("let _ = s.{f};"))
            .collect::<String>()
    );
    assert_eq!(manual_sites(&manual, &[PROJECT]), vec!["project"]);
    assert!(manual_sites("fn project(s: S) { generated_projection!(s); }", &[PROJECT]).is_empty());
    assert!(manual_sites(
        "fn project(s: S) { let _ = s.font_size.raw(&s.type_scale); }",
        &[PROJECT]
    )
    .is_empty());
}

#[test]
fn comments_and_strings_cannot_fake_a_projection() {
    let names = MECHANICAL
        .iter()
        .map(|f| format!("s.{f}"))
        .collect::<Vec<_>>()
        .join(" ");
    let source = format!("fn project() {{ /* {names} */ let _ = {names:?}; }}");
    assert!(manual_sites(&source, &[PROJECT]).is_empty());
}

#[test]
fn missing_or_wrong_owner_and_trait_cannot_silently_remove_projection_coverage() {
    assert!(std::panic::catch_unwind(|| manual_sites("fn renamed() {}", &[PROJECT])).is_err());
    let from = Site {
        owner: Some("StyleProps"),
        trait_name: Some("From<Style>"),
        method: "from",
    };
    for wrong in [
        "impl From<Style> for Other { fn from(s: Style) -> Self { todo!() } }",
        "impl From<Other> for StyleProps { fn from(s: Other) -> Self { todo!() } }",
        "impl StyleProps { fn from(s: Style) -> Self { todo!() } }",
    ] {
        assert!(std::panic::catch_unwind(|| manual_sites(wrong, &[from])).is_err());
    }
    assert!(manual_sites("mod nested { impl From<Style> for StyleProps { fn from(s: Style) -> Self { generated!(s) } } }", &[from]).is_empty());
}

use crate::style_schema_source;
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Law {
    Construct(&'static str),
    Assign,
    Presence(&'static str),
    Declared,
    Compare(&'static str),
}
#[derive(Clone, Copy)]
struct Projection {
    site: Site<'static>,
    callback: &'static str,
    law: Law,
}
fn projection(
    owner: Option<&'static str>,
    implemented: Option<&'static str>,
    method: &'static str,
    callback: &'static str,
    law: Law,
) -> Projection {
    Projection {
        site: Site {
            owner,
            trait_name: implemented,
            method,
        },
        callback,
        law,
    }
}

fn blocks_at<'a>(items: &'a [syn::Item], site: Site<'_>, blocks: &mut Vec<&'a syn::Block>) {
    for item in items {
        match item {
            syn::Item::Fn(f) if site.owner.is_none() && f.sig.ident == site.method => {
                blocks.push(&f.block)
            }
            syn::Item::Impl(i)
                if site.owner == Some(type_name(&i.self_ty).as_str())
                    && site.trait_name
                        == i.trait_.as_ref().map(|(_, p, _)| trait_name(p)).as_deref() =>
            {
                for member in &i.items {
                    if let syn::ImplItem::Fn(f) = member {
                        if f.sig.ident == site.method {
                            blocks.push(&f.block);
                        }
                    }
                }
            }
            syn::Item::Mod(m) => {
                if let Some((_, items)) = &m.content {
                    blocks_at(items, site, blocks);
                }
            }
            _ => {}
        }
    }
}
#[derive(Default)]
struct Macros<'a> {
    definitions: BTreeMap<String, Vec<&'a syn::ItemMacro>>,
    calls: Vec<&'a syn::Macro>,
}
impl<'ast> Visit<'ast> for Macros<'ast> {
    fn visit_item_macro(&mut self, item: &'ast syn::ItemMacro) {
        if item.mac.path.is_ident("macro_rules") {
            if let Some(name) = &item.ident {
                self.definitions
                    .entry(name.to_string())
                    .or_default()
                    .push(item);
            }
        } else {
            visit::visit_item_macro(self, item);
        }
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.calls.push(mac);
    }
}
fn arms(tokens: TokenStream) -> Result<Vec<(TokenStream, TokenStream)>, String> {
    let mut tokens = tokens.into_iter().peekable();
    let mut out = Vec::new();
    while tokens.peek().is_some() {
        let Some(TokenTree::Group(pattern)) = tokens.next() else {
            return Err("macro matcher is not a group".into());
        };
        if !matches!(tokens.next(), Some(TokenTree::Punct(p)) if p.as_char() == '=')
            || !matches!(tokens.next(), Some(TokenTree::Punct(p)) if p.as_char() == '>')
        {
            return Err("macro arm lacks =>".into());
        }
        let Some(TokenTree::Group(body)) = tokens.next() else {
            return Err("macro arm has no expansion".into());
        };
        out.push((pattern.stream(), body.stream()));
        if matches!(tokens.peek(), Some(TokenTree::Punct(p)) if matches!(p.as_char(), ';' | ',')) {
            tokens.next();
        }
    }
    if out.is_empty() {
        return Err("empty macro definition".into());
    }
    Ok(out)
}
// Rust lexing drops comments. Literals (including #[doc = "..."]) contribute
// no identifiers or fake macro calls, unlike a raw source substring census.
fn flat(tokens: TokenStream, out: &mut Vec<String>) {
    for token in tokens {
        match token {
            TokenTree::Ident(id) => out.push(id.to_string()),
            TokenTree::Punct(p) => out.push(p.as_char().to_string()),
            TokenTree::Group(g) => {
                let (a, b) = match g.delimiter() {
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::None => ("", ""),
                };
                out.push(a.into());
                flat(g.stream(), out);
                out.push(b.into());
            }
            TokenTree::Literal(_) => {}
        }
    }
}
fn macro_calls(tokens: TokenStream, out: &mut BTreeSet<String>) {
    let tokens: Vec<_> = tokens.into_iter().collect();
    for (i, token) in tokens.iter().enumerate() {
        if let TokenTree::Ident(id) = token {
            if matches!(tokens.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '!')
                && matches!(tokens.get(i + 2), Some(TokenTree::Group(_)))
            {
                out.insert(id.to_string());
            }
        }
        if let TokenTree::Group(group) = token {
            macro_calls(group.stream(), out);
        }
    }
}
fn field_bindings(pattern: TokenStream) -> BTreeSet<String> {
    let tokens: Vec<_> = pattern.into_iter().collect();
    let Some(fields) = tokens
        .windows(2)
        .find_map(|pair| match (&pair[0], &pair[1]) {
            (TokenTree::Ident(id), TokenTree::Group(g)) if id == "fields" => Some(g.stream()),
            _ => None,
        })
    else {
        return BTreeSet::new();
    };
    let mut values = Vec::new();
    flat(fields, &mut values);
    values
        .windows(5)
        .filter(|w| w[0] == "$" && w[2] == ":" && w[3] == "ident" && w[4] == ":")
        .map(|w| w[1].clone())
        .collect()
}
fn collect_expansions(
    name: &str,
    definitions: &BTreeMap<String, Vec<&syn::ItemMacro>>,
    active: &mut BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    all: &mut Vec<String>,
) -> Result<(), String> {
    if active.contains(name) {
        return Err(format!("recursive callback helper {name}"));
    }
    if !seen.insert(name.into()) {
        return Ok(());
    }
    let defs = definitions
        .get(name)
        .ok_or_else(|| format!("undefined callback/helper {name}"))?;
    if defs.len() != 1 {
        return Err(format!(
            "callback/helper {name} has {} definitions",
            defs.len()
        ));
    }
    active.insert(name.into());
    for (_, body) in arms(defs[0].mac.tokens.clone())? {
        flat(body.clone(), all);
        let mut calls = BTreeSet::new();
        macro_calls(body, &mut calls);
        for call in calls {
            collect_expansions(&call, definitions, active, seen, all)?;
        }
    }
    active.remove(name);
    Ok(())
}
// Value projections must supply the returned value, not a discarded marker.
// The only intermediate form here is a named value normalized before return.
fn schema_result_is_returned(block: &syn::Block) -> bool {
    let is_schema = |expr: &syn::Expr| {
        matches!(expr, syn::Expr::Macro(m)
        if m.mac.path.segments.last().is_some_and(|s| s.ident == "with_style_fields"))
    };
    let Some(syn::Stmt::Expr(tail, None)) = block.stmts.last() else {
        return false;
    };
    if is_schema(tail) {
        return true;
    }
    let syn::Expr::Path(tail) = tail else {
        return false;
    };
    let Some(returned) = tail.path.get_ident() else {
        return false;
    };
    let bindings: Vec<_> = block.stmts.iter().filter_map(|stmt| match stmt {
        syn::Stmt::Local(local) if matches!(&local.pat, syn::Pat::Ident(id) if id.ident == *returned) => Some(local),
        _ => None,
    }).collect();
    bindings.len() == 1
        && bindings[0]
            .init
            .as_ref()
            .is_some_and(|init| is_schema(&init.expr))
}
fn linked_projection(source: &str, expected: Projection) -> Result<(), String> {
    let file = syn::parse_file(source).map_err(|e| e.to_string())?;
    let mut blocks = Vec::new();
    blocks_at(&file.items, expected.site, &mut blocks);
    if blocks.len() != 1 {
        return Err(format!(
            "{}: expected one owner, got {}",
            expected.site.label(),
            blocks.len()
        ));
    }
    if repeats_fields(blocks[0]) {
        return Err("manual owner roster".into());
    }
    if !matches!(expected.law, Law::Assign) && !schema_result_is_returned(blocks[0]) {
        return Err("schema result does not reach the returned projection".into());
    }
    let mut uses = Macros::default();
    uses.visit_block(blocks[0]);
    let calls: Vec<_> = uses
        .calls
        .iter()
        .filter(|mac| {
            mac.path
                .segments
                .last()
                .is_some_and(|s| s.ident == "with_style_fields")
        })
        .collect();
    if calls.len() != 1 {
        return Err(format!(
            "{} must invoke the schema exactly once",
            expected.site.label()
        ));
    }
    let path: Vec<_> = calls[0]
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    if path != ["crate", "style_fields", "with_style_fields"] {
        return Err("wrong table path".into());
    }
    let args: Vec<_> = calls[0].tokens.clone().into_iter().collect();
    if !matches!(args.first(), Some(TokenTree::Ident(id)) if id == expected.callback)
        || !matches!(args.get(1), Some(TokenTree::Punct(p)) if p.as_char() == ';')
    {
        return Err("wrong projection callback".into());
    }
    let mut macros = Macros::default();
    macros.visit_file(&file);
    let defs = macros
        .definitions
        .get(expected.callback)
        .ok_or("missing projection callback")?;
    if defs.len() != 1 {
        return Err("projection callback is not unique".into());
    }
    let callback_arms = arms(defs[0].mac.tokens.clone())?;
    if callback_arms.len() != 1 {
        return Err("projection callback must consume one full schema arm".into());
    }
    let bindings = field_bindings(callback_arms[0].0.clone());
    if bindings.is_empty() {
        return Err("callback does not bind common schema rows".into());
    }
    let mut callback_body = Vec::new();
    flat(callback_arms[0].1.clone(), &mut callback_body);
    if !callback_body
        .windows(2)
        .any(|w| w[0] == "$" && bindings.contains(&w[1]))
    {
        return Err("callback ignores its actual field bindings".into());
    }
    let mut expanded = Vec::new();
    collect_expansions(
        expected.callback,
        &macros.definitions,
        &mut BTreeSet::new(),
        &mut BTreeSet::new(),
        &mut expanded,
    )?;
    if MECHANICAL
        .iter()
        .all(|name| expanded.iter().any(|token| token == name))
    {
        return Err("reachable callback helpers hide a manual complete roster".into());
    }
    let contains = |name: &str| expanded.iter().any(|token| token == name);
    let sequence = |parts: &[&str]| {
        expanded
            .windows(parts.len())
            .any(|w| w.iter().map(String::as_str).eq(parts.iter().copied()))
    };
    let implements = match expected.law {
        Law::Construct(ty) => sequence(&[ty, "{"]),
        Law::Assign => {
            bindings.iter().any(|field| sequence(&["$", field, "="]))
                || (contains("mut") && sequence(&["$", "take", "("]))
        }
        Law::Presence(method) => contains(method),
        Law::Declared => contains("is_some") && contains("StyleField"),
        Law::Compare(method) => contains(method),
    };
    if !implements {
        return Err("callback/helper chain has no actual projection operation".into());
    }
    Ok(())
}
fn read_style_source(root: &std::path::Path, name: &str) -> String {
    fs::read_to_string(root.join(name)).expect("read style owner")
}
fn assert_architecture(root: &std::path::Path) {
    let s = |owner, implemented, method, callback, law| {
        projection(owner, implemented, method, callback, law)
    };
    let owners = [
        (
            "cascade.rs",
            vec![
                s(
                    None,
                    None,
                    "cascade",
                    "cascade_fields",
                    Law::Construct("ComputedStyle"),
                ),
                s(
                    None,
                    None,
                    "cascade_inherited",
                    "inherited_fields",
                    Law::Assign,
                ),
                s(
                    None,
                    None,
                    "merge_overlay",
                    "overlay_fields",
                    Law::Construct("ComputedStyle"),
                ),
            ],
        ),
        (
            "style.rs",
            vec![s(
                Some("Style"),
                Some("PartialEq"),
                "eq",
                "style_partial_eq",
                Law::Compare("Style"),
            )],
        ),
        (
            "style_props.rs",
            vec![
                s(
                    Some("StyleProps"),
                    Some("From<Style>"),
                    "from",
                    "style_props_from",
                    Law::Construct("StyleProps"),
                ),
                s(
                    Some("StyleProps"),
                    None,
                    "read",
                    "read_style_props",
                    Law::Construct("Style"),
                ),
                s(
                    Some("StyleProps"),
                    None,
                    "is_empty",
                    "style_props_empty",
                    Law::Presence("is_none"),
                ),
                s(
                    Some("StyleProps"),
                    None,
                    "overlay",
                    "overlay_style_props",
                    Law::Assign,
                ),
                s(
                    Some("StyleProps"),
                    None,
                    "read_declared",
                    "declared_style_fields",
                    Law::Declared,
                ),
                s(
                    Some("StyleProps"),
                    None,
                    "inherited",
                    "inherited_style_props",
                    Law::Construct("Style"),
                ),
                s(
                    Some("StyleProps"),
                    None,
                    "declares_painted_style",
                    "painted_style_props",
                    Law::Presence("is_some"),
                ),
                s(
                    Some("StyleProps"),
                    None,
                    "declares_inherited",
                    "inherited_style_declared",
                    Law::Presence("is_some"),
                ),
            ],
        ),
        (
            "memo_eq_impls.rs",
            vec![s(
                Some("Style"),
                Some("MemoEq"),
                "memo_eq",
                "style_fields_memo_eq",
                Law::Compare("memo_eq"),
            )],
        ),
        (
            "computed.rs",
            vec![s(
                Some("ComputedStyle"),
                Some("PartialEq"),
                "eq",
                "computed_fields_eq",
                Law::Compare("memo_eq"),
            )],
        ),
    ];
    for (file, projections) in owners {
        let source = read_style_source(root, file);
        for projection in projections {
            linked_projection(&source, projection)
                .unwrap_or_else(|error| panic!("{file}::{}: {error}", projection.site.label()));
        }
    }
    let schema = read_style_source(root, "style_fields.rs");
    let mut pending = vec![root.to_owned()];
    let mut table_definitions = 0;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).expect("read style source tree") {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = fs::read_to_string(&path).unwrap();
                let file = syn::parse_file(&source).expect("valid style source");
                let mut macros = Macros::default();
                macros.visit_file(&file);
                if let Some(defs) = macros.definitions.get("with_style_fields") {
                    for def in defs {
                        table_definitions += 1;
                        assert!(
                            def.attrs.iter().all(|a| !a.path().is_ident("macro_export")),
                            "the schema must remain private"
                        );
                        assert_eq!(
                            path,
                            root.join("style_fields.rs"),
                            "only the shared schema owns this table"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(
        table_definitions, 1,
        "one private field table across all style source/cfg paths"
    );
    // The shared schema also owns backdrop material and composition isolation.
    for (file, name, count) in [
        ("style.rs", "Style", 22),
        ("style_props.rs", "StyleProps", 23),
    ] {
        let fields =
            style_schema_source::generated_fields(&read_style_source(root, file), &schema, name)
                .unwrap_or_else(|error| panic!("actual generated {name} declaration: {error}"));
        assert_eq!(
            fields.len(),
            count,
            "the generated declaration is not an empty substitute"
        );
    }
}

#[test]
fn linked_projection_rejects_missing_wrong_and_noop_callbacks() {
    let source = r#"
        macro_rules! emit { (context { $source:ident } fields { $(($field:ident: $ty:ty))* }
            computed_companions $companions:tt props_only $only:tt) => { S { $($field: $source.$field,)* } }; }
        fn project(s: S) -> S { crate::style_fields::with_style_fields!(emit; s) }
    "#;
    let expected = projection(None, None, "project", "emit", Law::Construct("S"));
    assert!(
        linked_projection(source, expected).is_ok(),
        "real row-driven positive control"
    );
    let local = source.replace(
        "{ crate::style_fields::with_style_fields!(emit; s) }",
        "{ let mut out = crate::style_fields::with_style_fields!(emit; s); out.finitize(); out }",
    );
    assert!(
        linked_projection(&local, expected).is_ok(),
        "normalizing the actual result preserves its linkage"
    );
    let discarded = source.replace(
        "{ crate::style_fields::with_style_fields!(emit; s) }",
        "{ let _ = crate::style_fields::with_style_fields!(emit; s); S::default() }",
    );
    assert!(
        linked_projection(&discarded, expected).is_err(),
        "a discarded marker invocation is not a projection"
    );
    assert!(linked_projection(
        &source.replace("with_style_fields!(emit; s)", "other!(emit; s)"),
        expected
    )
    .is_err());
    assert!(linked_projection(
        &source.replace(
            "with_style_fields!(emit; s)",
            "with_style_fields!(wrong; s)"
        ),
        expected
    )
    .is_err());
    assert!(linked_projection(
        &source.replace("macro_rules! emit", "macro_rules! missing"),
        expected
    )
    .is_err());
    let delegated = source.replace(
        "S { $($field: $source.$field,)* }",
        "delegate!($($field),*)",
    );
    let noop = format!(
        "{delegated} macro_rules! delegate {{ ($($field:ident),*) => {{ S::default() }}; }}"
    );
    assert!(
        linked_projection(&noop, expected).is_err(),
        "a row-forwarding wrapper cannot hide an inert helper"
    );
}
#[test]
fn reachable_macro_helpers_cannot_hide_manual_rosters_or_token_decoys() {
    let names = MECHANICAL
        .iter()
        .map(|name| format!("let _ = s.{name};"))
        .collect::<String>();
    let source = format!(
        r#"
        macro_rules! emit {{ (context {{ $source:ident }} fields {{ $(($field:ident: $ty:ty))* }}
            computed_companions $companions:tt props_only $only:tt) => {{ S {{ $($field: helper!($source),)* }} }}; }}
        macro_rules! helper {{ ($source:ident) => {{ {names} Default::default() }}; }}
        fn project(s: S) -> S {{ crate::style_fields::with_style_fields!(emit; s) }}
    "#
    );
    let expected = projection(None, None, "project", "emit", Law::Construct("S"));
    assert!(linked_projection(&source, expected)
        .unwrap_err()
        .contains("manual complete roster"));
    let decoy = source.replace(&names, &format!("/* {names} */ let _ = {names:?};"));
    assert!(
        linked_projection(&decoy, expected).is_ok(),
        "comments/string contents are never field identifiers"
    );
}
