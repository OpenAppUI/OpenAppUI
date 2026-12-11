//! Retired geometric reflection calls remain forbidden; scalar direction policy is not geometry.
use syn::visit::{self, Visit};
#[derive(Default)]
struct Calls {
    failures: Vec<String>,
}
impl<'ast> Visit<'ast> for Calls {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        if path.segments.iter().any(|s| s.ident == "mirror") {
            let names: Vec<_> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            let scalar = names.len() == 3
                && names[0] == "crate"
                && names[1] == "mirror"
                && matches!(
                    names[2].as_str(),
                    "start_is_left" | "align" | "text_align" | "start_offset"
                )
                && path
                    .segments
                    .iter()
                    .all(|s| matches!(s.arguments, syn::PathArguments::None));
            if !scalar {
                self.failures.push("retired geometric mirror path".into());
            }
        }
        visit::visit_path(self, path);
    }
    fn visit_use_tree(&mut self, tree: &'ast syn::UseTree) {
        // UseTree is not syn::Path: aliases/groups must not hide a geometry door.
        // Scalar policy is consumed through its explicit, checked crate::mirror path.
        let mirror = match tree {
            syn::UseTree::Path(p) => p.ident == "mirror",
            syn::UseTree::Name(n) => n.ident == "mirror",
            syn::UseTree::Rename(r) => r.ident == "mirror",
            _ => false,
        };
        if mirror {
            self.failures
                .push("mirror import hides the checked direct policy path".into());
        }
        visit::visit_use_tree(self, tree);
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "visual_rect" || call.method == "visual_x" {
            self.failures.push("retired same-space method".into());
        }
        visit::visit_expr_method_call(self, call);
    }
}
pub(crate) fn failures(source: &str) -> Vec<String> {
    let mut calls = Calls::default();
    calls.visit_file(&syn::parse_file(source).expect("source parses"));
    calls.failures
}
#[test]
fn scalar_policy_cannot_exempt_geometric_calls_or_method_aliases() {
    for source in [
        "fn f(){crate::mirror::x(d,r,x,w);}",
        "fn f(){crate::mirror::rect(d,r,r);}",
        "use crate::mirror::rect as reflect;",
        "use crate::mirror::{rect as reflect, align};",
        "use crate::{mirror as scalar};",
        "use crate::mirror::*;",
        "fn f(){g.visual_rect(r);}",
        "fn f(){crate::mirror::align::<Rect>(d,a);}",
    ] {
        assert!(
            !failures(source).is_empty(),
            "accepted geometric path: {source}"
        );
    }
    assert!(failures(
        "fn f(){crate::mirror::align(d,a);crate::mirror::start_is_left(d);let s=\"mirror::rect\";}"
    )
    .is_empty());
}
