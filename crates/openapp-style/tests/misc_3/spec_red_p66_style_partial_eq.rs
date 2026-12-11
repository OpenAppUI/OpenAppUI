//! Phase6.6 C1's value-equality cut point, re-pointed through the private
//! w4-04 schema. Style's exhaustive ordinary comparison must reach its
//! Background carrier and the single conservative paint_eq policy. Paint
//! itself remains non-PartialEq. Historical test names remain unchanged.
#![forbid(unsafe_code)]
use std::{fs, path::PathBuf};
use syn::visit::Visit;
#[path = "../support/style_schema_source.rs"]
mod style_schema_source;

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
fn generated() -> Vec<(String, String, String)> {
    style_schema_source::generated_fields(
        &read("src/style.rs"),
        &read("src/style_fields.rs"),
        "Style",
    )
    .expect("live Style declaration and exhaustive equality chain")
}
fn style_crate_files() -> Vec<(PathBuf, syn::File)> {
    let mut stack = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut files = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir).expect("read style source tree") {
            let path = entry.expect("source entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let parsed = syn::parse_file(&fs::read_to_string(&path).expect("source file"))
                    .expect("valid Rust source");
                files.push((path, parsed));
            }
        }
    }
    assert!(!files.is_empty(), "missing style source universe");
    files
}
struct PaintFunctions<'a>(Vec<&'a syn::ItemFn>);
impl<'a> Visit<'a> for PaintFunctions<'a> {
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        if f.sig.ident == "paint_eq" {
            self.0.push(f);
        }
        syn::visit::visit_item_fn(self, f);
    }
}
fn paint_home(files: &[(PathBuf, syn::File)]) -> (&syn::File, &syn::ItemFn) {
    let mut homes = Vec::new();
    for (_, file) in files {
        let mut functions = PaintFunctions(Vec::new());
        functions.visit_file(file);
        homes.extend(functions.0.into_iter().map(|f| (file, f)));
    }
    assert_eq!(
        homes.len(),
        1,
        "the actual style source universe owns exactly one paint_eq"
    );
    homes[0]
}
fn named_type(ty: &syn::Type, name: &str) -> bool {
    matches!(ty, syn::Type::Path(p) if p.qself.is_none() && p.path.segments.last().is_some_and(|s| s.ident == name))
}
fn carrier_reaches_policy(file: &syn::File) -> bool {
    file.items.iter().any(|item| {
        let syn::Item::Impl(i) = item else {
            return false;
        };
        if !named_type(&i.self_ty, "Background")
            || !i
                .trait_
                .as_ref()
                .is_some_and(|(_, p, _)| p.is_ident("PartialEq"))
        {
            return false;
        }
        i.items.iter().any(|member| {
            let syn::ImplItem::Fn(f) = member else {
                return false;
            };
            if f.sig.ident != "eq" {
                return false;
            }
            let [syn::Stmt::Expr(syn::Expr::Match(m), None)] = f.block.stmts.as_slice() else {
                return false;
            };
            let syn::Expr::Tuple(receivers) = m.expr.as_ref() else {
                return false;
            };
            if receivers.elems.len() != 2
                || !receivers
                    .elems
                    .iter()
                    .zip(["self", "other"])
                    .all(|(expr, name)| matches!(expr, syn::Expr::Path(p) if p.path.is_ident(name)))
            {
                return false;
            }
            m.arms.iter().any(|arm| {
                if arm.guard.is_some() {
                    return false;
                }
                let syn::Pat::Tuple(pair) = &arm.pat else {
                    return false;
                };
                if pair.elems.len() != 2 {
                    return false;
                }
                let mut bindings = Vec::new();
                for pattern in &pair.elems {
                    let syn::Pat::TupleStruct(t) = pattern else {
                        return false;
                    };
                    if t.path
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect::<Vec<_>>()
                        != ["Self", "Paint"]
                        || t.elems.len() != 1
                    {
                        return false;
                    }
                    let syn::Pat::Ident(binding) = &t.elems[0] else {
                        return false;
                    };
                    if binding.subpat.is_some() {
                        return false;
                    }
                    bindings.push(binding.ident.to_string());
                }
                let syn::Expr::Call(call) = arm.body.as_ref() else {
                    return false;
                };
                matches!(call.func.as_ref(), syn::Expr::Path(p) if p.path.is_ident("paint_eq"))
                    && call.args.len() == 2
                    && call.args.iter().zip(&bindings).all(|(arg, binding)|
                        matches!(arg, syn::Expr::Path(p) if p.path.is_ident(binding.as_str())))
            })
        })
    })
}
/// Style's `paint_eq` is one call of `Paint::value_eq` on its two arguments:
/// `Paint` is a growable enum, matched only in its home crate (policy P1 /
/// home match (e)), so the conservative policy lives there.
fn delegates_to_value_eq(function: &syn::ItemFn) -> bool {
    let [syn::Stmt::Expr(syn::Expr::MethodCall(call), None)] = function.block.stmts.as_slice()
    else {
        return false;
    };
    call.method == "value_eq"
        && call.args.len() == 1
        && matches!(call.receiver.as_ref(), syn::Expr::Path(p) if p.path.is_ident("a"))
        && matches!(&call.args[0], syn::Expr::Path(p) if p.path.is_ident("b"))
}
/// `Paint::value_eq` in openapp-paint: one `match` over `(self, other)` whose
/// final arm is unguarded, takes ANY second paint (`(…, _)`), and returns
/// `false` — the conservative arm every unequal kind and every image falls to.
fn conservative(function: &syn::ImplItemFn) -> bool {
    let [syn::Stmt::Expr(syn::Expr::Match(m), None)] = function.block.stmts.as_slice() else {
        return false;
    };
    m.arms.last().is_some_and(|arm| arm.guard.is_none()
        && matches!(&arm.pat, syn::Pat::Tuple(t) if t.elems.len() == 2 && matches!(t.elems[1], syn::Pat::Wild(_)))
        && matches!(arm.body.as_ref(), syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Bool(b), .. }) if !b.value))
}
fn paint_value_eq(parsed: &syn::File) -> Vec<&syn::ImplItemFn> {
    parsed
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Impl(i) if named_type(&i.self_ty, "Paint") && i.trait_.is_none() => Some(i),
            _ => None,
        })
        .flat_map(|i| {
            i.items.iter().filter_map(|member| match member {
                syn::ImplItem::Fn(f) if f.sig.ident == "value_eq" => Some(f),
                _ => None,
            })
        })
        .collect()
}
#[test]
fn style_has_impl_partial_eq() {
    assert_eq!(generated().len(), 22);
}
#[test]
fn style_has_paint_eq_helper() {
    assert!(
        generated()
            .iter()
            .any(|(name, ty, _)| name == "background" && ty == "Option<Background>"),
        "generated Style equality reaches the actual background carrier"
    );
    let files = style_crate_files();
    let (home, _) = paint_home(&files);
    assert!(
        carrier_reaches_policy(home),
        "Background::eq must call the unique policy on its Paint arm"
    );
}
#[test]
fn paint_eq_has_conservative_false_arm() {
    let files = style_crate_files();
    let (_, function) = paint_home(&files);
    assert!(
        delegates_to_value_eq(function),
        "paint_eq must delegate to the home policy `Paint::value_eq`"
    );
    let paint =
        syn::parse_file(&read("../openapp-paint/src/paint.rs")).expect("valid paint source");
    let homes = paint_value_eq(&paint);
    assert_eq!(
        homes.len(),
        1,
        "openapp-paint owns exactly one Paint::value_eq"
    );
    assert!(
        conservative(homes[0]),
        "Paint::value_eq's final arm must return false for any other paint"
    );
}
#[test]
fn green_guard_paint_stays_non_partial_eq_at_the_cut_point() {
    let parsed =
        syn::parse_file(&read("../openapp-paint/src/paint.rs")).expect("valid paint source");
    let enums: Vec<_> = parsed
        .items
        .iter()
        .filter_map(|i| match i {
            syn::Item::Enum(e) if e.ident == "Paint" => Some(e),
            _ => None,
        })
        .collect();
    assert_eq!(enums.len(), 1, "real Paint enum required");
    for attr in &enums[0].attrs {
        if attr.path().is_ident("derive") {
            let paths = attr
                .parse_args_with(
                    syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated,
                )
                .expect("derive paths");
            assert!(
                !paths.iter().any(|p| p.is_ident("PartialEq")),
                "Paint must remain non-PartialEq"
            );
        }
    }
    assert!(
        !parsed.items.iter().any(
            |i| matches!(i, syn::Item::Impl(i) if named_type(&i.self_ty, "Paint")
        && i.trait_.as_ref().is_some_and(|(_, p, _)| p.is_ident("PartialEq")))
        ),
        "no hand-written Paint PartialEq either"
    );
}
#[test]
fn generated_reader_rejects_missing_rows_schema_callbacks_and_literal_decoys() {
    let owner = read("src/style.rs");
    let schema = read("src/style_fields.rs");
    assert_eq!(
        style_schema_source::generated_fields(&owner, &schema, "Style")
            .unwrap()
            .len(),
        22
    );
    let props = read("src/style_props.rs");
    assert_eq!(
        style_schema_source::generated_fields(&props, &schema, "StyleProps")
            .unwrap()
            .len(),
        23
    );
    for broken in [
        String::new(),
        schema.replace(
            "macro_rules! with_style_fields",
            "macro_rules! wrong_schema",
        ),
        schema.replace(
            "macro_rules! with_style_fields",
            "#[macro_export]\nmacro_rules! with_style_fields",
        ),
        format!(
            "{schema}\n{}",
            &schema[schema
                .find("macro_rules! with_style_fields")
                .expect("actual schema definition")..]
        ),
        schema.replace("(color:", "(missing_color:"),
        schema.replace("resolve copy;", "resolve unknown;"),
        format!("// {schema:?}\nconst DECOY: &str = {schema:?};"),
    ] {
        assert!(
            style_schema_source::generated_fields(&owner, &broken, "Style").is_err(),
            "bad schema cannot pass"
        );
    }
    for broken in [
        String::new(),
        owner.replace("declare_style;", "absent_callback;"),
        owner.replace("pub struct Style {", "pub struct WrongOwner {"),
        owner.replace("Option<$decl>", "Option<f32>"),
        owner.replace("$(&& *$field == ($right).$field)*", ""),
        format!("// {owner:?}\nconst DECOY: &str = {owner:?};"),
    ] {
        assert!(
            style_schema_source::generated_fields(&broken, &schema, "Style").is_err(),
            "bad owner/emitter cannot pass"
        );
    }
    let wrong_props = props.replace("Option<MaybeSignal<$decl>>", "Option<$decl>");
    assert_ne!(wrong_props, props, "control mutates the real emitter");
    assert!(style_schema_source::generated_fields(&wrong_props, &schema, "StyleProps").is_err());
}
#[test]
fn paint_policy_detector_rejects_unreachable_or_nonconservative_decoys() {
    let source = read("src/background.rs");
    let real = syn::parse_file(&source).unwrap();
    assert!(carrier_reaches_policy(&real));
    for changed in [
        source.replace("=> paint_eq(a, b)", "=> true"),
        source.replace("match (self, other)", "match (self, self)"),
        source.replace(
            "paint_eq(a, b)",
            "paint_eq(&Paint::TRANSPARENT, &Paint::TRANSPARENT)",
        ),
        source.replace("paint_eq(a, b)", "paint_eq(a, a)"),
    ] {
        assert_ne!(changed, source, "control changes a real policy path");
        assert!(!carrier_reaches_policy(&syn::parse_file(&changed).unwrap()));
    }
    // Style's half: `paint_eq` is exactly `a.value_eq(b)`.
    for body in [
        "match(a,b) { _ => true }",
        "let _ = \"_ => false\"; true",
        "true /* _ => false */",
        "a.value_eq(a)",
        "b.value_eq(a)",
        "a.solid_eq(b)",
        "a.value_eq(b) || true",
    ] {
        let f: syn::ItemFn = syn::parse_str(&format!(
            "fn paint_eq(a: &Paint,b: &Paint)->bool {{ {body} }}"
        ))
        .unwrap();
        assert!(
            !delegates_to_value_eq(&f),
            "decoy delegation accepted: {body}"
        );
    }
    // Paint's half: the home `match` ends in an unguarded `(…, _) => false`.
    let real = syn::parse_file(&read("../openapp-paint/src/paint.rs")).unwrap();
    assert!(
        conservative(paint_value_eq(&real)[0]),
        "control: the real value_eq passes"
    );
    for body in [
        "match (self, other) { _ => true }",
        "match (self, other) { (Paint::Solid(_), _) => true }",
        "match (self, other) { (Paint::Solid(_), _) if true => false }",
        "match (self, other) { _ => false }",
        "let _ = \"(_, _) => false\"; true",
    ] {
        let f: syn::ImplItemFn = syn::parse_str(&format!(
            "fn value_eq(&self, other: &Self) -> bool {{ {body} }}"
        ))
        .unwrap();
        assert!(!conservative(&f), "decoy policy accepted: {body}");
    }
}
