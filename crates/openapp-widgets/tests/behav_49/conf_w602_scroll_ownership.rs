//! Syntax-owned scroll roots; behavior witnesses independently check actual work.
use syn::visit::{self, Visit};
#[derive(Default)]
struct Facts {
    calls: Vec<String>,
    structs: Vec<String>,
    rejects_child: bool,
}
impl<'ast> Visit<'ast> for Facts {
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.calls.push(node.method.to_string());
        visit::visit_expr_method_call(self, node);
    }
    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        self.structs.push(
            node.path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::"),
        );
        visit::visit_expr_struct(self, node);
    }
    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        if matches!(node.op, syn::BinOp::Ne(_)) {
            self.rejects_child = true;
        }
        visit::visit_expr_binary(self, node);
    }
}
fn body(source: &str, owner: &str, name: &str) -> Facts {
    let parsed = syn::parse_file(source).unwrap();
    for item in parsed.items {
        if let syn::Item::Impl(item) = item {
            let syn::Type::Path(ty) = &*item.self_ty else {
                continue;
            };
            if !ty.path.is_ident(owner) {
                continue;
            }
            for member in item.items {
                if let syn::ImplItem::Fn(member) = member {
                    if member.sig.ident == name {
                        let mut facts = Facts::default();
                        facts.visit_block(&member.block);
                        return facts;
                    }
                }
            }
        }
    }
    Facts::default()
}
const RUNTIME: &str = include_str!("../../../openapp-widget/src/runtime.rs");
const SHADOW: &str = include_str!("../../../openapp-widget/src/shadow.rs");
#[test]
fn production_stamp_declares_scroll_content() {
    let parsed = syn::parse_file(RUNTIME).unwrap();
    assert!(
        parsed
            .items
            .iter()
            .any(|item| matches!(item, syn::Item::Enum(e)
        if e.ident == "RootStamp" && e.variants.iter().any(|v| v.ident == "ScrollContent"))),
        "the production root policy must represent ScrollContent explicitly"
    );
}
#[test]
fn production_scheduler_recurses_from_actual_child_root_metadata() {
    let facts = body(RUNTIME, "Runtime", "solve_root_owned");
    for call in ["child_scroll_roots", "solve_root_owned", "root_layout"] {
        assert!(
            facts.calls.iter().any(|found| found == call),
            "missing scheduler operation {call}"
        );
    }
    assert!(facts
        .structs
        .iter()
        .any(|s| s == "RootStamp::ScrollContent"));
}
#[test]
fn production_topology_excludes_the_scroll_child_from_parent_ownership() {
    let facts = body(SHADOW, "ShadowTree", "reconcile_topology_snapshot");
    assert!(facts.calls.iter().any(|s| s == "taffy_style_contribution"));
    assert!(
        facts.calls.iter().any(|s| s == "retain") && facts.rejects_child,
        "parent topology must cut the declared content child before insertion"
    );
}
#[test]
fn comments_strings_and_unrelated_impls_cannot_satisfy_scheduler_pin() {
    let facts = body(
        r#"impl Other { fn solve_root_owned() { self.child_scroll_roots(); } }
        impl Runtime { fn solve_root_owned() { /* self.solve_root_owned(); */
        let text = "RootStamp::ScrollContent { }"; } }"#,
        "Runtime",
        "solve_root_owned",
    );
    assert!(facts.calls.is_empty() && facts.structs.is_empty());
    let facts = body("impl Runtime { fn solve_root_owned() { self.child_scroll_roots(); let s = RootStamp::ScrollContent { owner }; self.solve_root_owned(s); } }", "Runtime", "solve_root_owned");
    assert!(facts.calls.iter().any(|s| s == "solve_root_owned"));
    assert_eq!(facts.structs, ["RootStamp::ScrollContent"]);
}
