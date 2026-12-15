//! w4-06: the two part kinds must not own independent copies of box storage.
#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};
use syn::visit::{self, Visit};

fn fields(source: &str, name: &str) -> BTreeSet<String> {
    let parsed = syn::parse_file(source).expect("valid part declarations");
    let item = parsed
        .items
        .into_iter()
        .find_map(|item| match item {
            syn::Item::Struct(s) if s.ident == name => Some(s),
            _ => None,
        })
        .expect("both named part kinds must remain present");
    item.fields
        .iter()
        .filter_map(|f| f.ident.as_ref().map(ToString::to_string))
        .collect()
}
fn duplicate_storage(source: &str) -> Vec<String> {
    let surface = fields(source, "SurfaceStyle");
    let ink = fields(source, "InkSurfaceStyle");
    assert!(
        !surface.is_empty() && !ink.is_empty(),
        "empty kinds are not composition"
    );
    surface.intersection(&ink).cloned().collect()
}
#[derive(Default)]
struct DirectReads(BTreeSet<String>);
impl<'ast> Visit<'ast> for DirectReads {
    fn visit_expr_field(&mut self, expr: &'ast syn::ExprField) {
        if let syn::Expr::Path(base) = expr.base.as_ref() {
            if base.path.is_ident("self") {
                if let syn::Member::Named(field) = &expr.member {
                    self.0.insert(field.to_string());
                }
            }
        }
        visit::visit_expr_field(self, expr);
    }
}
fn copied_resolvers(source: &str) -> Vec<String> {
    let mut reads = BTreeMap::<String, BTreeMap<String, BTreeSet<String>>>::new();
    for item in syn::parse_file(source).expect("valid part methods").items {
        let syn::Item::Impl(i) = item else { continue };
        let syn::Type::Path(ty) = i.self_ty.as_ref() else {
            continue;
        };
        let owner = ty.path.segments.last().unwrap().ident.to_string();
        if !["SurfaceStyle", "InkSurfaceStyle"].contains(&owner.as_str()) {
            continue;
        }
        for item in i.items {
            let syn::ImplItem::Fn(f) = item else { continue };
            if !f.sig.ident.to_string().starts_with("resolve_") {
                continue;
            }
            let mut direct = DirectReads::default();
            direct.visit_block(&f.block);
            reads
                .entry(owner.clone())
                .or_default()
                .insert(f.sig.ident.to_string(), direct.0);
        }
    }
    let mut copies = Vec::new();
    if let (Some(surface), Some(ink)) = (reads.get("SurfaceStyle"), reads.get("InkSurfaceStyle")) {
        for (method, direct) in surface {
            if !direct.is_empty() && ink.get(method) == Some(direct) {
                copies.push(method.clone());
            }
        }
    }
    copies
}
fn parts() -> String {
    fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src/parts.rs"),
    )
    .expect("read parts")
}
#[test]
fn surface_and_ink_surface_do_not_duplicate_box_storage() {
    let duplicate = duplicate_storage(&parts());
    assert!(
        duplicate.is_empty(),
        "SurfaceStyle and InkSurfaceStyle both own box fields: {duplicate:?}"
    );
}
#[test]
fn surface_and_ink_surface_do_not_resolve_independent_box_fields() {
    let copies = copied_resolvers(&parts());
    assert!(
        copies.is_empty(),
        "both part kinds directly resolve their own box storage: {copies:?}"
    );
}
#[test]
fn detector_distinguishes_composition_from_storage_and_resolver_copies() {
    let duplicate = "struct SurfaceStyle { background: u8 } struct InkSurfaceStyle { background: u8, color: u8 }
        impl SurfaceStyle { fn resolve_background(&self) { self.background; } }
        impl InkSurfaceStyle { fn resolve_background(&self) { self.background; } }";
    assert_eq!(duplicate_storage(duplicate), vec!["background"]);
    assert_eq!(copied_resolvers(duplicate), vec!["resolve_background"]);
    let composed = "struct SurfaceStyle { background: u8 } struct InkSurfaceStyle { surface: SurfaceStyle, color: u8 }
        impl SurfaceStyle { fn resolve_background(&self) { self.background; } }
        impl InkSurfaceStyle { fn resolve_background(&self) { self.surface.resolve_background(); } }";
    assert!(duplicate_storage(composed).is_empty());
    assert!(copied_resolvers(composed).is_empty());
}
