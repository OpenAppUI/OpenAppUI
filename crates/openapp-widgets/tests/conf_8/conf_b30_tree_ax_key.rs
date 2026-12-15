//! B#30: Tree shares the canonical accessibility-key hash directly.
#![forbid(unsafe_code)]
#[test]
fn tree_has_no_private_ax_key_alias() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let tree = syn::parse_file(&std::fs::read_to_string(root.join("src/tree/widget.rs")).unwrap())
        .unwrap();
    let shared =
        syn::parse_file(&std::fs::read_to_string(root.join("src/collection_a11y.rs")).unwrap())
            .unwrap();
    #[derive(Default)]
    struct Calls {
        alias: usize,
        canonical: usize,
    }
    impl<'a> syn::visit::Visit<'a> for Calls {
        fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
            if let syn::Expr::Path(path) = &*call.func {
                if path
                    .path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "stable_item_key")
                {
                    self.alias += 1;
                }
                if path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    == ["openapp_widget", "ax_key"]
                {
                    self.canonical += 1;
                }
            }
            syn::visit::visit_expr_call(self, call);
        }
    }
    let mut calls = Calls::default();
    syn::visit::Visit::visit_file(&mut calls, &tree);
    // The key → id index is built beside the visible-row projection.
    let rows =
        syn::parse_file(&std::fs::read_to_string(root.join("src/tree/rows.rs")).unwrap()).unwrap();
    syn::visit::Visit::visit_file(&mut calls, &rows);
    assert_eq!(
        calls.alias, 0,
        "B#30: Tree publication and decoding must share ax_key directly"
    );
    assert_eq!(calls.canonical, 2, "both Tree call sites remain present");
    assert!(
        !shared
            .items
            .iter()
            .any(|i| matches!(i,syn::Item::Fn(f) if f.sig.ident=="stable_item_key")),
        "B#30: the unused private alias is retired"
    );
}
