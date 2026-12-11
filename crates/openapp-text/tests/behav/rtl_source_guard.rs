//! Source-only layout guard: follow Rust module declarations, not filename names.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use syn::{
    punctuated::Punctuated,
    visit::{self, Visit},
    Attribute, Meta, Token,
};

#[derive(Default, Debug)]
pub(super) struct Calls {
    pub(super) lays_out: bool,
    pub(super) settles: bool,
    pub(super) native_layout: bool,
    pub(super) engine_layout: bool,
    pub(super) engine_calls: BTreeSet<String>,
}
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if node.method.to_string().starts_with("layout")
            && matches!(node.receiver.as_ref(), syn::Expr::Path(path) if path.path.is_ident("self"))
        {
            self.engine_calls.insert(node.method.to_string());
        }
        if matches!(
            node.method.to_string().as_str(),
            "layout" | "layout_with_first_line_indent"
        ) {
            self.lays_out = true;
            let engine = node.method == "layout"
                && node.args.len() == 4
                && matches!(node.receiver.as_ref(), syn::Expr::Path(path) if path.path.is_ident("self"));
            self.engine_layout |= engine;
            self.native_layout |= !engine;
        }
        visit::visit_expr_method_call(self, node);
    }
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = node.func.as_ref() {
            self.settles |= path.path.segments.last().is_some_and(|s| {
                matches!(
                    s.ident.to_string().as_str(),
                    "settle_right_to_left" | "settle_right_to_left_with_indent"
                )
            });
        }
        visit::visit_expr_call(self, node);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if let Ok(block) = syn::parse_str::<syn::Block>(&format!("{{ {} }}", node.tokens)) {
            self.visit_block(&block);
        }
    }
}

// A cfg requires test only when it cannot be true in a non-test build.
// In particular any(test, feature="__test-support") remains shipping-reachable.
fn requires_test(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) => {
            let nested = list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .expect("valid cfg predicate");
            if list.path.is_ident("all") {
                nested.iter().any(requires_test)
            } else if list.path.is_ident("any") {
                !nested.is_empty() && nested.iter().all(requires_test)
            } else {
                false
            }
        }
        Meta::NameValue(_) => false,
    }
}
fn test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg")
                && requires_test(&attr.parse_args::<Meta>().expect("valid cfg")))
    })
}

#[derive(Default)]
struct Functions {
    calls: BTreeMap<String, Calls>,
}
impl Functions {
    fn record(&mut self, name: String, body: &syn::Block) {
        let mut calls = Calls::default();
        calls.visit_block(body);
        if calls.lays_out || !calls.engine_calls.is_empty() {
            self.calls.insert(name, calls);
        }
    }
}
impl<'ast> Visit<'ast> for Functions {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if !test_only(&node.attrs) {
            self.record(node.sig.ident.to_string(), &node.block);
        }
    }
    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        if !test_only(&node.attrs) {
            self.record(node.sig.ident.to_string(), &node.block);
        }
    }
    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if !test_only(&node.attrs) {
            if let Some(body) = &node.default {
                self.record(node.sig.ident.to_string(), body);
            }
        }
    }
    fn visit_item_mod(&mut self, _: &'ast syn::ItemMod) {
        // The module walker handles its cfg and real source file below.
    }
    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        if !test_only(&node.attrs) {
            visit::visit_item_impl(self, node);
        }
    }
    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        if !test_only(&node.attrs) {
            visit::visit_item_trait(self, node);
        }
    }
}

fn declared_path(module: &syn::ItemMod, path_dir: &Path, module_dir: &Path) -> PathBuf {
    for attr in &module.attrs {
        if attr.path().is_ident("path") {
            let Meta::NameValue(value) = &attr.meta else {
                panic!("invalid module path")
            };
            let syn::Expr::Lit(value) = &value.value else {
                panic!("nonliteral module path")
            };
            let syn::Lit::Str(value) = &value.lit else {
                panic!("nonstring module path")
            };
            return path_dir.join(value.value());
        }
    }
    let stem = module_dir.join(module.ident.to_string());
    let direct = stem.with_extension("rs");
    if direct.is_file() {
        direct
    } else {
        stem.join("mod.rs")
    }
}
fn collect_items(
    items: &[syn::Item],
    source: &Path,
    path_dir: &Path,
    module_dir: &Path,
    visited: &mut BTreeSet<PathBuf>,
    out: &mut BTreeMap<(String, String), Calls>,
    root: &Path,
) {
    let mut functions = Functions::default();
    for item in items {
        functions.visit_item(item);
        let syn::Item::Mod(module) = item else {
            continue;
        };
        if test_only(&module.attrs) {
            continue;
        }
        if let Some((_, inline)) = &module.content {
            let child = module_dir.join(module.ident.to_string());
            collect_items(inline, source, &child, &child, visited, out, root);
        } else {
            collect_file(
                &declared_path(module, path_dir, module_dir),
                visited,
                out,
                root,
            );
        }
    }
    let file = source
        .strip_prefix(root)
        .expect("source inside crate")
        .display()
        .to_string();
    for (name, calls) in functions.calls {
        out.insert((file.clone(), name), calls);
    }
}
fn collect_file(
    file: &Path,
    visited: &mut BTreeSet<PathBuf>,
    out: &mut BTreeMap<(String, String), Calls>,
    root: &Path,
) {
    // Native and portable modules share a declaration under opposite features;
    // the native-only guard retains its original explicit portable exclusion.
    if file
        .file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with("_stub.rs"))
    {
        return;
    }
    if !visited.insert(file.to_owned()) {
        return;
    }
    let text = fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let parsed = syn::parse_file(&text).expect("valid crate source");
    let parent = file.parent().expect("module parent");
    let module_dir = if file
        .file_name()
        .is_some_and(|n| n == "lib.rs" || n == "mod.rs")
    {
        parent.to_owned()
    } else {
        parent.join(file.file_stem().expect("module stem"))
    };
    collect_items(&parsed.items, file, parent, &module_dir, visited, out, root);
}
pub(super) fn callers(root: &Path) -> BTreeMap<(String, String), Calls> {
    let mut result = BTreeMap::new();
    collect_file(
        &root.join("lib.rs"),
        &mut BTreeSet::new(),
        &mut result,
        root,
    );
    result
}

// SEAM-TEST-TAXONOMY: cell=D9×SourceAPIs; kind=source-arm; mechanism=both layout and settlement APIs are detected while literal prose is excluded
#[test]
fn layout_api_detector_sees_both_methods_and_ignores_literal_prose() {
    let mut calls = Calls::default();
    calls.visit_block(&syn::parse_str("{ p.layout_with_first_line_indent(w, i); settle_right_to_left_with_indent(p, rtl, i); }").unwrap());
    assert!(calls.lays_out && calls.settles);
    let mut old = Calls::default();
    old.visit_block(&syn::parse_str("{ p.layout(w); settle_right_to_left(p, rtl); }").unwrap());
    assert!(old.lays_out && old.settles);
    let mut prose = Calls::default();
    prose.visit_block(
        &syn::parse_str("{ let text = \"p.layout(w); settle_right_to_left(p, true);\"; }").unwrap(),
    );
    assert!(!prose.lays_out && !prose.settles);
}
// SEAM-TEST-TAXONOMY: cell=D9×SourceCfg; kind=source-arm; mechanism=test-only predicates are distinguished from shipping __test-support and misleading module names
#[test]
fn only_actual_test_cfg_is_excluded() {
    let parsed = syn::parse_file(
        r#"
        #[cfg(test)] mod first;
        #[cfg(all(test, feature="skia"))] mod second;
        #[cfg(any(test, feature="__test-support"))] mod shipping_support;
        mod tests;
    "#,
    )
    .unwrap();
    let excluded: Vec<_> = parsed
        .items
        .iter()
        .map(|item| {
            let syn::Item::Mod(module) = item else {
                panic!("module fixture")
            };
            test_only(&module.attrs)
        })
        .collect();
    assert_eq!(excluded, [true, true, false, false]);
}

// SEAM-TEST-TAXONOMY: cell=D9×SourceModules; kind=source-arm; mechanism=real cfg(test) children are excluded while misleadingly named shipping files and production after test modules remain visible
#[test]
fn module_walk_preserves_shipping_callers_and_skips_only_test_children() {
    let root = std::env::temp_dir().join(format!(
        "openapp-native-layout-source-{}",
        std::process::id()
    ));
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("lib.rs"),
        r#"
        #[cfg(test)] mod arbitrary_test_child;
        #[cfg(all(test, feature="skia"))] mod another_test_child;
        mod tests;
        #[cfg(any(test, feature="__test-support"))] mod support;
        #[cfg(test)] mod inline_test { fn ignored(){ p.layout(w); } }
        fn after_test_module(){ p.layout_with_first_line_indent(w, i); }
    "#,
    )
    .unwrap();
    fs::write(root.join("tests.rs"), "fn shipping(){ p.layout(w); }").unwrap();
    fs::write(
        root.join("support.rs"),
        "fn shipping_support(){ p.layout(w); settle_right_to_left(p, rtl); }",
    )
    .unwrap();
    // No files are created for the actual test-only child declarations.
    let found = callers(&root);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.contains_key(&("lib.rs".into(), "after_test_module".into())));
    assert!(found.contains_key(&("tests.rs".into(), "shipping".into())));
    assert!(found[&("support.rs".into(), "shipping_support".into())].settles);
}

// SEAM-TEST-TAXONOMY: cell=D9×SourceAPIs; kind=source-arm; mechanism=engine delegation is distinct from direct or mixed native layout and cannot excuse an unsettled native call
#[test]
fn engine_delegation_does_not_hide_a_native_layout() {
    let mut delegated = Calls::default();
    delegated
        .visit_block(&syn::parse_str("{ self.layout(text, style, width, direction); }").unwrap());
    assert!(delegated.engine_layout && !delegated.native_layout);
    let mut mixed = Calls::default();
    mixed.visit_block(
        &syn::parse_str("{ self.layout(text, style, width, direction); p.layout(width); }")
            .unwrap(),
    );
    assert!(mixed.engine_layout && mixed.native_layout && !mixed.settles);
}

/// Resolve each real engine forwarding edge to the existing native settlement owner.
pub(super) fn engine_settles(callers: &BTreeMap<(String, String), Calls>, name: &str) -> bool {
    fn follow(
        callers: &BTreeMap<(String, String), Calls>,
        name: &str,
        seen: &mut BTreeSet<String>,
    ) -> bool {
        if !seen.insert(name.to_owned()) {
            return false;
        }
        let Some(body) = callers.get(&("layout.rs".to_owned(), name.to_owned())) else {
            return false;
        };
        body.settles
            || (!body.native_layout
                && !body.engine_calls.is_empty()
                && body
                    .engine_calls
                    .iter()
                    .all(|next| follow(callers, next, &mut seen.clone())))
    }
    follow(callers, name, &mut BTreeSet::new())
}
