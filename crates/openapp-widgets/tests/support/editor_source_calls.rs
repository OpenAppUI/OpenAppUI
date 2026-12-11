//! Shared AST owner for actual editor preparation and paint delegation.
//! Restores the source-call guards lost by the compositor merge. Strings and
//! comments do not count, nor calls outside the requested function/method.
use syn::visit::Visit;
fn calls_in(block: &syn::Block, expected: &[&str]) -> bool {
    struct Calls<'a> {
        expected: &'a [&'a str],
        found: bool,
    }
    impl<'ast> Visit<'ast> for Calls<'_> {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = call.func.as_ref() {
                self.found |= path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .eq(self.expected.iter().copied());
            }
            syn::visit::visit_expr_call(self, call);
        }
    }
    let mut calls = Calls {
        expected,
        found: false,
    };
    calls.visit_block(block);
    calls.found
}
pub(crate) fn method_calls(
    source: &str,
    trait_name: &str,
    method_name: &str,
    path: &[&str],
) -> bool {
    for item in syn::parse_file(source).expect("host source").items {
        let syn::Item::Impl(implementation) = item else {
            continue;
        };
        let owns_method = if trait_name.is_empty() {
            implementation.trait_.is_none()
        } else {
            implementation.trait_.as_ref().is_some_and(|(_, path, _)| {
                path.segments.last().is_some_and(|s| s.ident == trait_name)
            })
        };
        if !owns_method {
            continue;
        }
        for item in implementation.items {
            if let syn::ImplItem::Fn(method) = item
                && method.sig.ident == method_name
                && calls_in(&method.block, path)
            {
                return true;
            }
        }
    }
    false
}
pub(crate) fn function_calls(source: &str, name: &str, path: &[&str]) -> bool {
    syn::parse_file(source).expect("helper source").items.into_iter().any(|item|
        matches!(item,syn::Item::Fn(function)if function.sig.ident==name&&calls_in(&function.block,path)))
}
