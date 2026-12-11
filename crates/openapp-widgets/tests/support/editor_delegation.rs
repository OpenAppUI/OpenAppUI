pub(crate) fn shared_model_ime_mount(host: &str, helper: &str) -> bool {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Calls {
        delegate: bool,
        ime: bool,
    }
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = call.func.as_ref() {
                self.delegate |= path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect::<Vec<_>>()
                    == ["crate", "editor", "construction", "mount"];
            }
            syn::visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "editor"
                && matches!(call.receiver.as_ref(), syn::Expr::Path(path) if path.path.is_ident("mount"))
            {
                self.ime |= call.args.iter().any(|arg| matches!(arg, syn::Expr::Call(arg)
                        if matches!(arg.func.as_ref(), syn::Expr::Path(path)
                            if path.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>() == ["openapp_widget", "EditorMount", "ime"])));
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut edge = Calls::default();
    for item in syn::parse_file(host).expect("host source").items {
        let syn::Item::Impl(implementation) = item else {
            continue;
        };
        if implementation
            .trait_
            .as_ref()
            .is_none_or(|(_, path, _)| path.segments.last().is_none_or(|s| s.ident != "Widget"))
        {
            continue;
        }
        for item in implementation.items {
            if let syn::ImplItem::Fn(method) = item {
                if method.sig.ident == "mount" {
                    edge.visit_block(&method.block);
                }
            }
        }
    }
    let mut owner = Calls::default();
    for item in syn::parse_file(helper).expect("helper source").items {
        if let syn::Item::Fn(function) = item {
            if function.sig.ident == "mount" {
                owner.visit_block(&function.block);
            }
        }
    }
    edge.delegate && owner.ime
}
