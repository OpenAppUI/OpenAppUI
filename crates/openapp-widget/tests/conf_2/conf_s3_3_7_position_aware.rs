//! The typed declaration's callbacks carry both local inputs: the payload and
//! the target-local position. Since PR #228 the position travels inside
//! `DropContext` (with the negotiated operation and the resolved placement).
/// Whether `DropContext` in `source` carries the target-local `position: Point<..>`.
fn context_has_position(source: &str) -> bool {
    let file = syn::parse_file(source).unwrap();
    file.items.iter().any(|item| {
        let syn::Item::Struct(s) = item else {
            return false;
        };
        s.ident == "DropContext"
            && s.fields.iter().any(|f| {
                f.ident.as_ref().is_some_and(|i| i == "position")
                    && matches!(&f.ty, syn::Type::Path(p)
                        if p.path.segments.last().is_some_and(|s| s.ident == "Point"))
            })
    })
}
fn callback_has_position(source: &str, alias: &str) -> bool {
    use syn::visit::Visit;
    struct Signature(bool);
    impl<'ast> Visit<'ast> for Signature {
        fn visit_trait_bound(&mut self, node: &'ast syn::TraitBound) {
            if let Some(s) = node.path.segments.last() {
                if s.ident == "Fn" {
                    if let syn::PathArguments::Parenthesized(p) = &s.arguments {
                        self.0 = p.inputs.len() == 2
                            && matches!(&p.inputs[1], syn::Type::Path(p)
                                if p.path.segments.last().is_some_and(|s| s.ident == "DropContext"));
                    }
                }
            }
            syn::visit::visit_trait_bound(self, node);
        }
    }
    let file = syn::parse_file(source).unwrap();
    let ty = file
        .items
        .iter()
        .find_map(|i| {
            if let syn::Item::Type(t) = i {
                (t.ident == alias).then_some(t)
            } else {
                None
            }
        })
        .expect("actual declaration callback");
    let mut sig = Signature(false);
    sig.visit_type(&ty.ty);
    sig.0 && context_has_position(source)
}
#[test]
fn can_accept_is_position_aware() {
    assert!(
        callback_has_position(include_str!("../../src/mount.rs"), "DropResolver"),
        "the one resolver receives payload and target-local position"
    );
}
#[test]
fn on_drop_receives_the_drop_position() {
    assert!(
        callback_has_position(include_str!("../../src/mount.rs"), "DropHandler"),
        "the mounted drop receives payload and target-local position"
    );
}
