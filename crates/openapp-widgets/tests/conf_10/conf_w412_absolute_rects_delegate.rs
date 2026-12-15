//! w4-12 RED: test-only absolute geometry must use the existing production
//! walk with empty previous bounds, not a second origin-accumulation loop.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

fn unwrapped(expr: &syn::Expr) -> &syn::Expr {
    match expr {
        syn::Expr::Reference(e) => unwrapped(&e.expr),
        syn::Expr::Paren(e) => unwrapped(&e.expr),
        syn::Expr::Group(e) => unwrapped(&e.expr),
        _ => expr,
    }
}
fn named_field(expr: &syn::Expr, name: &str) -> bool {
    matches!(unwrapped(expr), syn::Expr::Field(field)
        if matches!(&field.member, syn::Member::Named(member) if member == name))
}
fn location_axis(expr: &syn::Expr, axis: &str) -> bool {
    matches!(unwrapped(expr), syn::Expr::Field(field)
        if matches!(&field.member, syn::Member::Named(member) if member == axis)
            && named_field(&field.base, "location"))
}
fn empty_bounds(expr: &syn::Expr) -> bool {
    let syn::Expr::Call(call) = unwrapped(expr) else {
        return false;
    };
    let syn::Expr::Path(path) = &*call.func else {
        return false;
    };
    let mut segments = path.path.segments.iter().rev();
    call.args.is_empty()
        && segments.next().is_some_and(|s| s.ident == "new")
        && segments.next().is_some_and(|s| s.ident == "PopupBounds")
}

fn delegate_output(expr: &syn::Expr) -> bool {
    let syn::Expr::Field(field) = unwrapped(expr) else {
        return false;
    };
    if !matches!(&field.member, syn::Member::Named(member) if member == "out") {
        return false;
    }
    let syn::Expr::MethodCall(call) = unwrapped(&field.base) else {
        return false;
    };
    call.method == "absolute_rects_pruned"
        && call.args.len() == 2
        && call.args.first().is_some_and(empty_bounds)
}
fn returns_empty_delegate(block: &syn::Block) -> bool {
    match block.stmts.last() {
        Some(syn::Stmt::Expr(syn::Expr::Return(ret), _)) => ret
            .expr
            .as_ref()
            .is_some_and(|value| delegate_output(value)),
        Some(syn::Stmt::Expr(expr, None)) => delegate_output(expr),
        _ => false,
    }
}

#[derive(Default)]
struct Body {
    layout: bool,
    children: bool,
    pop: bool,
    insert: bool,
    add_x: bool,
    add_y: bool,
    empty_delegate_results: usize,
    returns_empty_delegate: bool,
    loops: usize,
    references: BTreeSet<String>,
}
impl Body {
    fn accumulates_geometry(&self) -> bool {
        self.layout && self.children && self.pop && self.insert && self.add_x && self.add_y
    }
}
impl<'ast> Visit<'ast> for Body {
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if let Some(segment) = path.path.segments.last() {
            self.references.insert(segment.ident.to_string());
        }
        visit::visit_expr_path(self, path);
    }
    fn visit_macro(&mut self, item: &'ast syn::Macro) {
        macro_references(item.tokens.clone(), &mut self.references);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.references.insert(call.method.to_string());
        if named_field(&call.receiver, "tree") {
            self.layout |= call.method == "layout";
            self.children |= call.method == "children";
        }
        self.pop |= call.method == "pop";
        self.insert |= call.method == "insert";
        visit::visit_expr_method_call(self, call);
    }
    fn visit_expr_binary(&mut self, expr: &'ast syn::ExprBinary) {
        if matches!(expr.op, syn::BinOp::Add(_)) {
            self.add_x |= location_axis(&expr.left, "x") || location_axis(&expr.right, "x");
            self.add_y |= location_axis(&expr.left, "y") || location_axis(&expr.right, "y");
        }
        visit::visit_expr_binary(self, expr);
    }
    fn visit_expr_field(&mut self, field: &'ast syn::ExprField) {
        if matches!(&field.member, syn::Member::Named(member) if member == "out") {
            if let syn::Expr::MethodCall(call) = unwrapped(&field.base) {
                if call.method == "absolute_rects_pruned"
                    && call.args.len() == 2
                    && call.args.first().is_some_and(empty_bounds)
                {
                    self.empty_delegate_results += 1;
                }
            }
        }
        visit::visit_expr_field(self, field);
    }
    fn visit_expr_for_loop(&mut self, expr: &'ast syn::ExprForLoop) {
        self.loops += 1;
        visit::visit_expr_for_loop(self, expr);
    }
    fn visit_expr_while(&mut self, expr: &'ast syn::ExprWhile) {
        self.loops += 1;
        visit::visit_expr_while(self, expr);
    }
    fn visit_expr_loop(&mut self, expr: &'ast syn::ExprLoop) {
        self.loops += 1;
        visit::visit_expr_loop(self, expr);
    }
}
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.parse_args::<syn::Path>()
                .is_ok_and(|p| p.is_ident("test"))
    })
}
#[derive(Default)]
struct Functions {
    owner: String,
    bodies: Vec<(String, Body)>,
}
impl Functions {
    fn inspect(&mut self, name: &syn::Ident, block: &syn::Block) {
        let mut body = Body::default();
        body.visit_block(block);
        body.returns_empty_delegate = returns_empty_delegate(block);
        self.bodies.push((format!("{}{}", self.owner, name), body));
    }
}
impl<'ast> Visit<'ast> for Functions {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !test_only(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if test_only(&item.attrs) {
            return;
        }
        let saved = self.owner.clone();
        if let syn::Type::Path(ty) = &*item.self_ty {
            self.owner = format!("{}::", ty.path.segments.last().unwrap().ident);
        }
        visit::visit_item_impl(self, item);
        self.owner = saved;
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !test_only(&item.attrs) {
            self.inspect(&item.sig.ident, &item.block);
        }
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !test_only(&item.attrs) {
            self.inspect(&item.sig.ident, &item.block);
        }
    }
}
fn functions(source: &str) -> Vec<(String, Body)> {
    let mut scan = Functions::default();
    scan.visit_file(&syn::parse_file(source).expect("valid Rust source"));
    scan.bodies
}
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source directory exists") {
        let path = entry.expect("read source entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}
fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn absolute_rect_origin_accumulation_has_one_implementation() {
    let root = source_root();
    let mut files = Vec::new();
    for package in [
        "openapp-widget",
        "openapp-widgets",
        "openapp-widgets-testkit",
        "openapp-devtools",
    ] {
        rust_files(&root.join("crates").join(package).join("src"), &mut files);
    }
    files.sort();
    assert!(
        files.len() > 100,
        "source census unexpectedly empty/truncated"
    );
    let mut implementations = Vec::new();
    for file in files {
        for (name, body) in functions(&std::fs::read_to_string(&file).expect("read source")) {
            if body.accumulates_geometry() {
                implementations.push(format!(
                    "{}::{name}",
                    file.strip_prefix(&root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                ));
            }
        }
    }
    assert_eq!(
        implementations,
        ["crates/openapp-widget/src/shadow.rs::ShadowTree::accumulate_subtree_pruned"],
        "duplicate absolute-geometry accumulation loops (or the production core is missing)"
    );
}

#[test]
fn full_absolute_rects_delegates_with_fresh_empty_previous_bounds() {
    let file = source_root().join("crates/openapp-widget/src/shadow.rs");
    let all = functions(&std::fs::read_to_string(file).expect("shadow source exists"));
    let wrappers: Vec<_> = all
        .iter()
        .filter(|(name, _)| name == "ShadowTree::absolute_rects")
        .collect();
    assert_eq!(
        wrappers.len(),
        1,
        "the full-map accessor must remain present"
    );
    let body = &wrappers[0].1;
    assert!(body.empty_delegate_results == 1 && body.returns_empty_delegate && body.loops == 0,
        "ShadowTree::absolute_rects: {} empty-prev delegate .out results, returned={}, and {} loops; return the existing walk with fresh PopupBounds, never committed previous bounds",
        body.empty_delegate_results, body.returns_empty_delegate, body.loops);
}

#[test]
fn detector_distinguishes_the_geometry_loop_from_other_tree_walks() {
    let source = r#"
        impl ShadowTree {
            fn renamed(&self) {
                while let Some((node, at)) = stack.pop() {
                    let layout = self.tree.layout(node).unwrap();
                    let origin = Point { x: at.x + layout.location.x, y: at.y + layout.location.y };
                    out.insert(id, Rect { origin, size: layout.size });
                    for kid in self.tree.children(node).unwrap() { stack.push((kid, origin)); }
                }
            }
            fn merely_copies(&self) {
                while let Some(node) = stack.pop() {
                    out.insert(id, previous.get(id));
                    stack.extend(self.tree.children(node).unwrap());
                }
            }
        }
    "#;
    let found: Vec<_> = functions(source)
        .into_iter()
        .filter(|(_, b)| b.accumulates_geometry())
        .map(|(name, _)| name)
        .collect();
    assert_eq!(found, ["ShadowTree::renamed"]);
}

#[test]
fn delegate_control_rejects_stale_previous_bounds_missing_output_and_comments() {
    let all = functions(
        r#"
        impl ShadowTree {
            fn correct(&self, arena: &WidgetArena) -> Map {
                self.absolute_rects_pruned(&crate::PopupBounds::new(), arena).out
            }
            fn stale(&self, arena: &WidgetArena) -> Map {
                self.absolute_rects_pruned(&self.committed_bounds, arena).out
            }
            fn unused(&self, arena: &WidgetArena) -> Map {
                self.absolute_rects_pruned(&PopupBounds::new(), arena);
                Map::new()
            }
            fn discarded_output(&self, arena: &WidgetArena) -> Map {
                let _ = self.absolute_rects_pruned(&PopupBounds::new(), arena).out;
                Map::new()
            }
            fn comment(&self) -> Map {
                // self.absolute_rects_pruned(&PopupBounds::new(), arena).out
                Map::new()
            }
        }
    "#,
    );
    assert_eq!(all.len(), 5);
    assert_eq!(all[0].1.empty_delegate_results, 1);
    assert_eq!(all[0].1.loops, 0);
    assert!(all[0].1.returns_empty_delegate);
    assert_eq!(
        all[3].1.empty_delegate_results, 1,
        "negative control really computes .out"
    );
    assert!(all[1..].iter().all(|(_, b)| !b.returns_empty_delegate));
}

// This is a dependency-boundary guard, not a geometry oracle. The literal
// behavior/unit contracts separately judge correctness. Names identify existing
// production helpers; the operation census also catches a renamed accumulator.
fn macro_references(tokens: proc_macro2::TokenStream, references: &mut BTreeSet<String>) {
    for token in tokens {
        match token {
            proc_macro2::TokenTree::Ident(name) => {
                references.insert(name.to_string());
            }
            proc_macro2::TokenTree::Group(group) => macro_references(group.stream(), references),
            proc_macro2::TokenTree::Literal(_) | proc_macro2::TokenTree::Punct(_) => {}
        }
    }
}

fn checker_dependency_paths(sources: &[&str]) -> Option<Vec<String>> {
    let all: Vec<_> = sources
        .iter()
        .flat_map(|source| functions(source))
        .collect();
    let mut pending = Vec::new();
    for endpoint in [
        "ShadowTree::prepare_commit_geometry",
        "CommitGeometryContract::validate",
    ] {
        let roots: Vec<_> = all
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| name == endpoint)
            .map(|(index, _)| index)
            .collect();
        if roots.len() != 1 {
            return None;
        }
        pending.push((roots[0], vec![all[roots[0]].0.clone()]));
    }
    let production_helpers = [
        "absolute_rects",
        "absolute_rects_pruned",
        "accumulate_subtree_pruned",
        "copy_subtree_from_prev",
        "hidden_placed_rect",
        "subtree_has_dirty",
        "children_committed_before",
    ];
    let mut visited = BTreeSet::new();
    let mut violations = BTreeSet::new();
    while let Some((index, path)) = pending.pop() {
        if !visited.insert(index) {
            continue;
        }
        for reference in &all[index].1.references {
            if production_helpers.contains(&reference.as_str()) {
                let mut edge = path.clone();
                edge.push(reference.clone());
                violations.insert(edge.join(" -> "));
            }
            // Conservative closure across both source files, including free
            // adapters, qualified calls and function-pointer references. This
            // does not claim Rust compiler name/trait resolution.
            for (next, (name, body)) in all.iter().enumerate() {
                if name.rsplit("::").next() != Some(reference.as_str()) {
                    continue;
                }
                let mut edge = path.clone();
                edge.push(name.clone());
                if body.accumulates_geometry() {
                    violations.insert(edge.join(" -> "));
                } else if !visited.contains(&next) {
                    pending.push((next, edge));
                }
            }
        }
    }
    Some(violations.into_iter().collect())
}

#[test]
fn commit_checker_is_independent_of_production_geometry_helpers() {
    let root = source_root();
    let shadow = std::fs::read_to_string(root.join("crates/openapp-widget/src/shadow.rs"))
        .expect("shadow source exists");
    let checker =
        std::fs::read_to_string(root.join("crates/openapp-widget/src/shadow/commit_geometry.rs"))
            .expect("the private independent checker source exists");
    let violations = checker_dependency_paths(&[&shadow, &checker]).expect(
        "exactly one prepare_commit_geometry and one CommitGeometryContract::validate must remain",
    );
    assert!(violations.is_empty(),
        "commit checker reaches production accumulation/pruning/copy/hidden helpers; independent contract validation must not ask the producer for its answer:\n{}",
        violations.join("\n"));
}

#[test]
fn checker_dependency_control_sees_adapters_aliases_macros_and_renamed_accumulators() {
    let plain_validate = "impl CommitGeometryContract { fn validate(&self) {} }";
    let plain_prepare = "impl ShadowTree { fn prepare_commit_geometry(&self) {} }";
    let adapter = r#"
        impl ShadowTree {
            fn prepare_commit_geometry(&self) { adapter(self); }
            fn accumulate_subtree_pruned(&self) {}
        }
        fn adapter(shadow: &ShadowTree) { shadow.accumulate_subtree_pruned(); }
    "#;
    assert!(!checker_dependency_paths(&[adapter, plain_validate])
        .unwrap()
        .is_empty());
    for expression in [
        "let producer = Self::copy_subtree_from_prev; producer(self);",
        "assert!(self.hidden_placed_rect(node, origin).is_some());",
        "self.absolute_rects_pruned(previous, arena);",
    ] {
        let source =
            format!("impl ShadowTree {{ fn prepare_commit_geometry(&self) {{ {expression} }} }}");
        assert!(
            !checker_dependency_paths(&[&source, plain_validate])
                .unwrap()
                .is_empty(),
            "missed {expression}"
        );
    }
    let renamed = r#"
        impl ShadowTree {
            fn prepare_commit_geometry(&self) { self.new_spelling(); }
            fn new_spelling(&self) {
                while let Some((node, at)) = stack.pop() {
                    let layout = self.tree.layout(node).unwrap();
                    out.insert(id, Rect { x: at.x + layout.location.x, y: at.y + layout.location.y });
                    for child in self.tree.children(node).unwrap() { stack.push((child, at)); }
                }
            }
        }
    "#;
    assert!(!checker_dependency_paths(&[renamed, plain_validate])
        .unwrap()
        .is_empty());
    let independent_prepare = r#"
        impl ShadowTree {
            fn prepare_commit_geometry(&self) {
                // self.accumulate_subtree_pruned();
                let explanation = "copy_subtree_from_prev hidden_placed_rect";
                snapshot_facts(explanation)
            }
        }
    "#;
    let independent_validate = r#"
        impl CommitGeometryContract {
            fn validate(&self) { validate_relations(candidate) }
        }
        fn validate_relations(candidate: Map) {
            candidate.keys().all(|id| declared.contains(id))
        }
    "#;
    assert!(
        checker_dependency_paths(&[independent_prepare, independent_validate])
            .unwrap()
            .is_empty()
    );
    let validator_only_dependency = r#"
        impl CommitGeometryContract {
            fn validate(&self, producer: &ShadowTree) { bridge(producer); }
        }
        fn bridge(producer: &ShadowTree) { producer.hidden_placed_rect(node, origin); }
    "#;
    assert!(
        !checker_dependency_paths(&[plain_prepare, validator_only_dependency])
            .unwrap()
            .is_empty(),
        "the validate endpoint and its helper closure must be traced independently"
    );
    assert!(
        checker_dependency_paths(&[plain_prepare]).is_none(),
        "missing validate endpoint must not pass"
    );
    assert!(
        checker_dependency_paths(&[plain_validate]).is_none(),
        "missing prepare endpoint must not pass"
    );
    assert!(
        checker_dependency_paths(&[plain_prepare, plain_prepare, plain_validate]).is_none(),
        "duplicate endpoint must not pass"
    );
}
