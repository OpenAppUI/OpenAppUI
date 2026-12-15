//! w4-03: independent per-frame root lists and repeated origin fallback policy.
//! The witness names real collection reads in the four existing consumers;
//! helper spelling is deliberately not part of the contract.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

const CONSUMERS: [&str; 4] = [
    "produce_disabled_bits",
    "publish_full_ax_tree",
    "ax_hits",
    "paint",
];

fn last(path: &syn::Path) -> String {
    path.segments
        .last()
        .expect("nonempty Rust path")
        .ident
        .to_string()
}

fn peel(mut expr: &syn::Expr) -> &syn::Expr {
    loop {
        expr = match expr {
            syn::Expr::Paren(inner) => &inner.expr,
            syn::Expr::Group(inner) => &inner.expr,
            syn::Expr::Reference(inner) => &inner.expr,
            _ => return expr,
        };
    }
}

#[derive(Default)]
struct CollectionFields(BTreeSet<String>);
impl<'ast> Visit<'ast> for CollectionFields {
    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        if let syn::Expr::Path(base) = peel(&node.base) {
            if base.path.is_ident("self") {
                if let syn::Member::Named(member) = &node.member {
                    if matches!(
                        member.to_string().as_str(),
                        "popup_stack" | "grid_editor_mounts" | "modal_mounts" | "dialog_stack"
                    ) {
                        self.0.insert(member.to_string());
                    }
                }
            }
        }
        visit::visit_expr_field(self, node);
    }
}

#[derive(Default)]
struct RootCollections(BTreeSet<String>);
impl<'ast> Visit<'ast> for RootCollections {
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if matches!(node.method.to_string().as_str(), "iter" | "values" | "keys") {
            let mut fields = CollectionFields::default();
            fields.visit_expr(&node.receiver);
            self.0.extend(fields.0);
        }
        if node.method == "scope_roots" {
            self.0.insert("focus.scope_roots".to_string());
        }
        visit::visit_expr_method_call(self, node);
    }
}

#[derive(Default)]
struct RootCensus {
    owner: String,
    consumer_count: BTreeMap<String, usize>,
    direct: Vec<String>,
    origin_fallbacks: Vec<String>,
    origin_enums: usize,
    method: String,
}
impl<'ast> Visit<'ast> for RootCensus {
    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        if node.ident == "OverlayOrigin" {
            self.origin_enums += 1;
        }
        visit::visit_item_enum(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let name = match node.self_ty.as_ref() {
            syn::Type::Path(path) => last(&path.path),
            _ => "<non-path owner>".to_string(),
        };
        let previous = std::mem::replace(&mut self.owner, name);
        visit::visit_item_impl(self, node);
        self.owner = previous;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let previous = std::mem::replace(&mut self.method, node.sig.ident.to_string());
        if self.owner == "Runtime" && CONSUMERS.contains(&self.method.as_str()) {
            *self.consumer_count.entry(self.method.clone()).or_default() += 1;
            let mut roots = RootCollections::default();
            roots.visit_block(&node.block);
            self.direct.extend(
                roots
                    .0
                    .into_iter()
                    .map(|field| format!("Runtime::{} enumerates {field}", self.method)),
            );
        }
        visit::visit_impl_item_fn(self, node);
        self.method = previous;
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if node.method == "unwrap_or" {
            if let syn::Expr::MethodCall(receiver) = peel(&node.receiver) {
                if receiver.method == "overlay_origin_of" {
                    let window = node.args.first().is_some_and(|arg| {
                        if let syn::Expr::Path(path) = peel(arg) {
                            let names: Vec<_> = path
                                .path
                                .segments
                                .iter()
                                .map(|s| s.ident.to_string())
                                .collect();
                            names.ends_with(&["OverlayOrigin".to_string(), "Window".to_string()])
                        } else {
                            false
                        }
                    });
                    if window {
                        self.origin_fallbacks
                            .push(format!("{}::{}", self.owner, self.method));
                    }
                }
            }
        }
        visit::visit_expr_method_call(self, node);
    }
}

fn census(source: &str) -> RootCensus {
    let file = syn::parse_file(source).expect("valid source Rust");
    let mut found = RootCensus::default();
    found.visit_file(&file);
    found
}

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("required source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

fn source_census() -> RootCensus {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = RootCensus::default();
    for krate in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
    ] {
        let mut paths = Vec::new();
        rust_files(&root.join("crates").join(krate).join("src"), &mut paths);
        assert!(!paths.is_empty(), "missing source coverage for {krate}");
        paths.sort();
        for path in paths {
            let found = census(&fs::read_to_string(&path).expect("read Rust source"));
            let prefix = path
                .strip_prefix(&root)
                .expect("workspace source")
                .display()
                .to_string();
            for (name, count) in found.consumer_count {
                *all.consumer_count.entry(name).or_default() += count;
            }
            all.origin_enums += found.origin_enums;
            all.direct
                .extend(found.direct.into_iter().map(|s| format!("{prefix}: {s}")));
            all.origin_fallbacks.extend(
                found
                    .origin_fallbacks
                    .into_iter()
                    .map(|s| format!("{prefix}: {s}")),
            );
        }
    }
    for consumer in CONSUMERS {
        assert_eq!(
            all.consumer_count.get(consumer),
            Some(&1),
            "Runtime::{consumer} moved or vanished: re-point the existing consumer witness"
        );
    }
    assert_eq!(
        all.origin_enums, 1,
        "OverlayOrigin is the required origin contract; source coverage rotted"
    );
    all
}

#[test]
fn per_frame_consumers_use_one_live_root_enumeration() {
    let found = source_census();
    assert!(
        found.direct.is_empty(),
        "per-frame consumers still reconstruct detached-root lists independently:\n  {}",
        found.direct.join("\n  ")
    );
}

#[test]
fn missing_overlay_origin_has_one_fallback_policy_owner() {
    let found = source_census();
    assert!(found.origin_fallbacks.len() <= 1,
        "the Node/Window fallback policy is repeated at {} callers; resolve it once at the root/origin seam:\n  {}",
        found.origin_fallbacks.len(), found.origin_fallbacks.join("\n  "));
}

#[test]
fn root_parser_sees_chained_borrows_scopes_and_feature_worlds() {
    let found = census(
        r#"
        #[cfg(feature = "devtools")] impl Runtime {
            fn publish_full_ax_tree(&self) {
                let roots = self.root.into_iter().chain(self.popup_stack.borrow().iter().map(id));
            }
            fn produce_disabled_bits(&self) {
                roots.extend(self.grid_editor_mounts.borrow().values().map(id));
                roots.extend(self.focus.scope_roots());
            }
        }
    "#,
    );
    assert_eq!(
        found.direct,
        [
            "Runtime::publish_full_ax_tree enumerates popup_stack",
            "Runtime::produce_disabled_bits enumerates focus.scope_roots",
            "Runtime::produce_disabled_bits enumerates grid_editor_mounts",
        ]
    );
}

#[test]
fn root_parser_ignores_docs_strings_metadata_lookup_and_shared_delegation() {
    let found = census(
        r#"
        impl Runtime {
            fn paint(&self) {
                // self.popup_stack.borrow().iter();
                let doc = "self.grid_editor_mounts.borrow().values()";
                let metadata = self.modal_mounts.borrow().get(&id);
                for root in self.live_roots(Purpose::Paint) { paint(root); }
            }
        }
        impl Other { fn paint(&self) { self.popup_stack.iter(); } }
    "#,
    );
    assert_eq!(found.consumer_count.get("paint"), Some(&1));
    assert!(found.direct.is_empty());
}

#[test]
fn origin_parser_distinguishes_the_origin_fallback_from_unrelated_defaults() {
    let found = census(
        r#"
        impl Runtime {
            fn caller(&self) {
                let a = (self.overlay_origin_of(arena, id)).unwrap_or(crate::OverlayOrigin::Window);
                let b = self.overlay_origin_of(arena, id).unwrap_or(OverlayOrigin::Window);
                let c = self.other_lookup(id).unwrap_or(OverlayOrigin::Window);
                let d = "self.overlay_origin_of(arena,id).unwrap_or(OverlayOrigin::Window)";
            }
        }
    "#,
    );
    assert_eq!(
        found.origin_fallbacks,
        ["Runtime::caller", "Runtime::caller"]
    );
}
