//! **One tree model contract** (card `w6-07a`).
//!
//! `openapp_model::TreeModel` is the ONE contract a Tree and a ColumnView are
//! built on. Before w6-07a the widgets crate carried a second one
//! (`BasicTreeModel` + `BasicTreeNodeView`), so one tree of data needed two
//! model implementations, the stock `MapTreeModel` could not back a Tree, and
//! every model had to write `move_node`. The arms below keep it one:
//!
//! - A1: the removed names (`BasicTreeModel`, `BasicTreeNodeView`, and
//!   `ColumnCell`, now `TreeCell`) appear in no source as code — a tombstone
//!   comment is not an identifier;
//! - A2: the widgets crate declares no trait over `TreeNavigation` /
//!   `TreeModel` (no second tree-model trait can grow back);
//! - A3: Tree's `Widget` and `Renderable` impls are bounded on `TreeModel`;
//! - A4: Tree and ColumnView take their rows from a `cell_template` returning
//!   the SAME cell type, `TreeCell`;
//! - A5: moving is an opt-in extension in the model crate
//!   (`MovableTreeModel: TreeModel` with `can_move` and `move_node`), and a
//!   Tree's row drag-reorder is switched on only through `reorderable`, which
//!   exists only where the model implements it.
//!
//! Source arms (the AP#15 source-presence idiom: the behavioural legs that
//! need the new contract cannot compile before it). Each scanner has a
//! detector witness on a synthetic source.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

use syn::visit::Visit;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(workspace().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("target" | ".git")
            ) {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

/// Every `src/` tree of the workspace's crates and examples.
fn source_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for parent in ["crates", "examples"] {
        let Ok(entries) = std::fs::read_dir(workspace().join(parent)) else {
            continue;
        };
        for entry in entries.flatten() {
            let src = entry.path().join("src");
            if src.is_dir() {
                roots.push(src);
            }
        }
    }
    roots.sort();
    roots
}

fn last_segment(path: &syn::Path) -> String {
    path.segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}

// ── A1 — the removed names ──────────────────────────────────────────────

const REMOVED: [&str; 3] = ["BasicTreeModel", "BasicTreeNodeView", "ColumnCell"];

struct Idents<'n> {
    names: &'n [&'n str],
    found: Vec<String>,
}

impl<'a> Visit<'a> for Idents<'_> {
    fn visit_ident(&mut self, ident: &'a proc_macro2::Ident) {
        let text = ident.to_string();
        if self.names.contains(&text.as_str()) {
            self.found.push(text);
        }
    }
}

/// Every removed name used as code in `source`, in source order. A source
/// syn cannot parse is an error (never a silent pass).
fn removed_names(source: &str, names: &[&str]) -> Result<Vec<String>, String> {
    let file = syn::parse_file(source).map_err(|e| e.to_string())?;
    let mut v = Idents {
        names,
        found: Vec::new(),
    };
    v.visit_file(&file);
    Ok(v.found)
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=source-arm; mechanism=one tree model contract — the removed second contract and cell name appear in no source
#[test]
fn the_removed_tree_contract_names_appear_in_no_source() {
    let mut findings = Vec::new();
    let mut scanned = 0usize;
    for root in source_roots() {
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        for path in files {
            let source = std::fs::read_to_string(&path).unwrap_or_default();
            scanned += 1;
            // Parsing is slow, and a file without the names has none of them.
            if !REMOVED.iter().any(|name| source.contains(name)) {
                continue;
            }
            let found = match removed_names(&source, &REMOVED) {
                Ok(found) => found,
                Err(e) => {
                    findings.push(format!(
                        "{}: syn cannot parse it ({e}) — the arm cannot read it",
                        path.strip_prefix(workspace()).unwrap_or(&path).display()
                    ));
                    continue;
                }
            };
            let mut names: Vec<&String> = found.iter().collect();
            names.sort();
            names.dedup();
            for name in names {
                let uses = found.iter().filter(|n| *n == name).count();
                findings.push(format!(
                    "{}: `{name}` ×{uses} — removed by w6-07a (`TreeModel` is the one contract; the cell \
                     type is `TreeCell`)",
                    path.strip_prefix(workspace()).unwrap_or(&path).display()
                ));
            }
        }
    }
    assert!(
        scanned > 200,
        "the scan read the workspace's sources ({scanned} files)"
    );
    assert!(findings.is_empty(), "[w6-07a A1]\n{}", findings.join("\n"));
}

#[test]
fn the_removed_name_scanner_sees_code_not_comments() {
    let found = removed_names(
        r#"

        // BasicTreeModel was removed.
        /// `ColumnCell` became `TreeCell`.
        use crate::tree::BasicTreeModel;
        fn f<M: BasicTreeNodeView>() -> ColumnCell { todo!() }
        "#,
        &REMOVED,
    )
    .expect("parses");
    assert_eq!(
        found,
        vec!["BasicTreeModel", "BasicTreeNodeView", "ColumnCell"]
    );
}

// ── A2 — no second tree-model trait in the widgets crate ────────────────

/// The traits in `source` whose supertraits name `TreeNavigation` or
/// `TreeModel` (bounds on associated types included).
fn tree_model_traits(source: &str) -> Vec<String> {
    struct Traits(Vec<String>);
    impl<'a> Visit<'a> for Traits {
        fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
            let names_tree = t.supertraits.iter().any(|b| match b {
                syn::TypeParamBound::Trait(tb) => {
                    matches!(
                        last_segment(&tb.path).as_str(),
                        "TreeNavigation" | "TreeModel"
                    )
                }
                _ => false,
            });
            if names_tree {
                self.0.push(t.ident.to_string());
            }
            syn::visit::visit_item_trait(self, t);
        }
    }
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut v = Traits(Vec::new());
    v.visit_file(&file);
    v.0
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=source-arm; mechanism=no second tree-model trait can grow back in the widgets crate
#[test]
fn the_widgets_crate_declares_no_tree_model_trait() {
    let mut files = Vec::new();
    rust_files(&workspace().join("crates/openapp-widgets/src"), &mut files);
    let mut findings = Vec::new();
    for path in &files {
        for name in tree_model_traits(&std::fs::read_to_string(path).unwrap_or_default()) {
            findings.push(format!(
                "{}: `trait {name}` extends the tree navigation — a second tree-model contract; \
                 models implement `openapp_model::TreeModel` (moving: `MovableTreeModel`)",
                path.strip_prefix(workspace()).unwrap_or(path).display()
            ));
        }
    }
    assert!(
        files.len() > 50,
        "the scan read the widgets crate ({} files)",
        files.len()
    );
    assert!(findings.is_empty(), "[w6-07a A2]\n{}", findings.join("\n"));
}

#[test]
fn the_trait_scanner_sees_a_tree_model_trait() {
    let found = tree_model_traits(
        r#"
        pub trait Plain: Clone {}
        pub trait Second: openapp_model::TreeNavigation<NodeId: Send> { fn move_node(&mut self); }
        pub trait Third: TreeModel {}
        "#,
    );
    assert_eq!(found, vec!["Second".to_string(), "Third".to_string()]);
}

// ── A3 — Tree is bounded on the one contract ────────────────────────────

/// For each `impl <Trait> for Tree<..>` in `source` with `Trait` in `traits`:
/// `(Trait, the bound trait names on its generics)`.
fn tree_impl_bounds(source: &str, traits: &[&str]) -> Vec<(String, Vec<String>)> {
    let file = syn::parse_file(source).expect("parses");
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        let Some((_, path, _)) = &imp.trait_ else {
            continue;
        };
        let trait_name = last_segment(path);
        if !traits.contains(&trait_name.as_str()) {
            continue;
        }
        let syn::Type::Path(ty) = &*imp.self_ty else {
            continue;
        };
        if last_segment(&ty.path) != "Tree" {
            continue;
        }
        let mut bounds = Vec::new();
        let mut take = |b: &syn::TypeParamBound| {
            if let syn::TypeParamBound::Trait(tb) = b {
                bounds.push(last_segment(&tb.path));
            }
        };
        for param in imp.generics.type_params() {
            param.bounds.iter().for_each(&mut take);
        }
        if let Some(wc) = &imp.generics.where_clause {
            for pred in &wc.predicates {
                if let syn::WherePredicate::Type(pt) = pred {
                    pt.bounds.iter().for_each(&mut take);
                }
            }
        }
        out.push((trait_name, bounds));
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=source-arm; mechanism=Tree's widget impls are bounded on openapp_model::TreeModel
#[test]
fn the_tree_widget_is_bounded_on_the_one_tree_model() {
    let wanted = ["Widget", "Renderable"];
    let impls = tree_impl_bounds(&read("crates/openapp-widgets/src/tree/widget.rs"), &wanted);
    let mut findings = Vec::new();
    for name in wanted {
        match impls.iter().find(|(t, _)| t == name) {
            None => findings.push(format!("no `impl {name} for Tree<..>` found in tree/widget.rs")),
            Some((_, bounds)) if !bounds.iter().any(|b| b == "TreeModel") => findings.push(format!(
                "`impl {name} for Tree<..>` is bounded on {bounds:?}, not on `openapp_model::TreeModel`"
            )),
            Some(_) => {}
        }
    }
    assert!(findings.is_empty(), "[w6-07a A3]\n{}", findings.join("\n"));
}

#[test]
fn the_bound_scanner_reads_params_and_where_clauses() {
    let impls = tree_impl_bounds(
        r#"
        impl<N> Widget for Tree<N> where N: BasicTreeModel, N::Node: BasicTreeNodeView {}
        impl<M: openapp_model::TreeModel> Renderable for Tree<M> {}
        impl<M: TreeModel> Renderable for ColumnView<M> {}
        "#,
        &["Widget", "Renderable"],
    );
    assert_eq!(
        impls,
        vec![
            (
                "Widget".to_string(),
                vec![
                    "BasicTreeModel".to_string(),
                    "BasicTreeNodeView".to_string()
                ]
            ),
            ("Renderable".to_string(), vec!["TreeModel".to_string()]),
        ]
    );
}

// ── A4 — one cell type ──────────────────────────────────────────────────

/// The return type names of the cell closures the view's doors take in
/// `source` — the constructors (card w6-07b: `Tree::new` / `tree` /
/// `column_view(model, cell: impl Fn(&Item) -> Cell)`), and any
/// `cell_template` builder.
fn cell_template_returns(source: &str) -> Vec<String> {
    const DOORS: [&str; 4] = ["new", "tree", "column_view", "cell_template"];
    fn fn_returns(sig: &syn::Signature, out: &mut Vec<String>) {
        if !DOORS.iter().any(|d| sig.ident == d) {
            return;
        }
        for input in &sig.inputs {
            let syn::FnArg::Typed(arg) = input else {
                continue;
            };
            let syn::Type::ImplTrait(it) = &*arg.ty else {
                continue;
            };
            for bound in &it.bounds {
                let syn::TypeParamBound::Trait(tb) = bound else {
                    continue;
                };
                let Some(seg) = tb.path.segments.last() else {
                    continue;
                };
                if let syn::PathArguments::Parenthesized(p) = &seg.arguments {
                    if let syn::ReturnType::Type(_, ty) = &p.output {
                        if let syn::Type::Path(tp) = &**ty {
                            out.push(last_segment(&tp.path));
                        }
                    }
                }
            }
        }
    }
    struct Returns(Vec<String>);
    impl<'a> Visit<'a> for Returns {
        fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
            fn_returns(&f.sig, &mut self.0);
            syn::visit::visit_item_fn(self, f);
        }
        fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
            fn_returns(&f.sig, &mut self.0);
            syn::visit::visit_impl_item_fn(self, f);
        }
    }
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut v = Returns(Vec::new());
    v.visit_file(&file);
    v.0
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=source-arm; mechanism=Tree and ColumnView rows come from a cell template returning the one cell type
#[test]
fn tree_and_column_view_rows_have_one_cell_type() {
    let mut findings = Vec::new();
    for (widget, rel) in [
        ("Tree", "crates/openapp-widgets/src/tree/widget.rs"),
        ("ColumnView", "crates/openapp-widgets/src/column_view.rs"),
    ] {
        let returns = cell_template_returns(&read(rel));
        if returns.is_empty() || returns.iter().any(|r| r != "TreeCell") {
            findings.push(format!(
                "{widget} ({rel}): its cell closures return {returns:?}; want every door's \
                 cell (`{widget}` constructor, card w6-07b) to be `impl Fn(&Item) -> TreeCell`"
            ));
        }
    }
    assert!(findings.is_empty(), "[w6-07a A4]\n{}", findings.join("\n"));
}

#[test]
fn the_cell_scanner_reads_the_closure_return_type() {
    let found = cell_template_returns(
        r#"
        impl<M: TreeModel> ColumnView<M> {
            pub fn cell_template(mut self, f: impl Fn(&M::Item) -> ColumnCell + 'static) -> Self { self }
            pub fn other(self, f: impl Fn(&M::Item) -> Nope) -> Self { self }
        }
        "#,
    );
    assert_eq!(found, vec!["ColumnCell".to_string()]);
}

// ── A5 — moving is opt-in, switched on by the app, possible only by type ─

/// The trait bound names on the generics of every inherent `impl … Tree<..>`
/// block that declares `fn <name>`.
fn tree_fn_impl_bounds(source: &str, name: &str) -> Vec<Vec<String>> {
    let file = syn::parse_file(source).expect("parses");
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(ty) = &*imp.self_ty else {
            continue;
        };
        if last_segment(&ty.path) != "Tree" {
            continue;
        }
        let declares = imp
            .items
            .iter()
            .any(|i| matches!(i, syn::ImplItem::Fn(f) if f.sig.ident == name));
        if !declares {
            continue;
        }
        let mut bounds = Vec::new();
        for param in imp.generics.type_params() {
            for b in &param.bounds {
                if let syn::TypeParamBound::Trait(tb) = b {
                    bounds.push(last_segment(&tb.path));
                }
            }
        }
        if let Some(wc) = &imp.generics.where_clause {
            for pred in &wc.predicates {
                if let syn::WherePredicate::Type(pt) = pred {
                    for b in &pt.bounds {
                        if let syn::TypeParamBound::Trait(tb) = b {
                            bounds.push(last_segment(&tb.path));
                        }
                    }
                }
            }
        }
        out.push(bounds);
    }
    out
}

/// `(supertraits, fn names)` of `pub trait <name>` in `source`, if declared.
fn trait_shape(source: &str, name: &str) -> Option<(Vec<String>, Vec<String>)> {
    let file = syn::parse_file(source).ok()?;
    file.items.iter().find_map(|item| match item {
        syn::Item::Trait(t) if t.ident == name => Some((
            t.supertraits
                .iter()
                .filter_map(|b| match b {
                    syn::TypeParamBound::Trait(tb) => Some(last_segment(&tb.path)),
                    _ => None,
                })
                .collect(),
            t.items
                .iter()
                .filter_map(|i| match i {
                    syn::TraitItem::Fn(f) => Some(f.sig.ident.to_string()),
                    _ => None,
                })
                .collect(),
        )),
        _ => None,
    })
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=source-arm; mechanism=row drag-reorder is possible only through the MovableTreeModel extension and switched on by the app
#[test]
fn moving_is_an_opt_in_extension_switched_on_by_the_app() {
    let mut findings = Vec::new();
    let mut model_files = Vec::new();
    rust_files(
        &workspace().join("crates/openapp-model/src"),
        &mut model_files,
    );
    let shape = model_files.iter().find_map(|p| {
        trait_shape(
            &std::fs::read_to_string(p).unwrap_or_default(),
            "MovableTreeModel",
        )
    });
    match shape {
        None => findings.push("openapp-model declares no `pub trait MovableTreeModel`".to_string()),
        Some((supers, fns)) => {
            if !supers.iter().any(|s| s == "TreeModel") {
                findings.push(format!(
                    "`MovableTreeModel` extends {supers:?}, not `TreeModel`"
                ));
            }
            for f in ["can_move", "move_node"] {
                if !fns.iter().any(|x| x == f) {
                    findings.push(format!("`MovableTreeModel` has no `fn {f}` (has {fns:?})"));
                }
            }
        }
    }
    let doors = tree_fn_impl_bounds(
        &read("crates/openapp-widgets/src/tree/widget.rs"),
        "reorderable",
    );
    if doors.len() != 1 {
        findings.push(format!(
            "tree/widget.rs declares `fn reorderable` in {} inherent Tree impl block(s); want exactly one",
            doors.len()
        ));
    }
    for bounds in &doors {
        if !bounds.iter().any(|b| b == "MovableTreeModel") {
            findings.push(format!(
                "`Tree::reorderable` is declared in an impl bounded on {bounds:?} — a model that cannot \
                 move could switch drag-reorder on"
            ));
        }
    }
    assert!(findings.is_empty(), "[w6-07a A5]\n{}", findings.join("\n"));
}

#[test]
fn the_door_scanners_see_bounds_and_trait_shape() {
    let doors = tree_fn_impl_bounds(
        r#"
        impl<M: TreeModel> Tree<M> { pub fn new(m: M) -> Self { todo!() } }
        impl<M> Tree<M> where M: MovableTreeModel { pub fn reorderable(self) -> Self { self } }
        "#,
        "reorderable",
    );
    assert_eq!(doors, vec![vec!["MovableTreeModel".to_string()]]);
    let shape = trait_shape(
        "pub trait MovableTreeModel: TreeModel { fn can_move(&self) -> bool { true } fn move_node(&mut self) -> Result<(), MoveRefused>; }",
        "MovableTreeModel",
    );
    assert_eq!(
        shape,
        Some((
            vec!["TreeModel".to_string()],
            vec!["can_move".to_string(), "move_node".to_string()]
        ))
    );
}
