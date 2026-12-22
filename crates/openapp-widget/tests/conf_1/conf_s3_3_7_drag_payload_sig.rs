//! Pins the actual typed snapshot and local point.
/// `Option<T>`: the declared payload, or `None` when the source declines.
fn is_optional_payload(output: &syn::Type) -> bool {
    let named = |ty: &syn::Type, name: &str| matches!(ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == name));
    let syn::Type::Path(path) = output else {
        return false;
    };
    named(output, "Option")
        && path.path.segments.last().is_some_and(|s| matches!(&s.arguments, syn::PathArguments::AngleBracketed(args) if matches!(args.args.first(), Some(syn::GenericArgument::Type(payload)) if named(payload, "T"))))
}
fn source_is_local_and_typed(source: &str) -> bool {
    use syn::visit::Visit;
    struct Signature {
        local: bool,
        snapshot: bool,
    }
    impl<'ast> Visit<'ast> for Signature {
        fn visit_item_type(&mut self, node: &'ast syn::ItemType) {
            if node.ident == "Point" {
                if let syn::Type::Path(p) = &*node.ty {
                    self.local=p.path.segments.iter().any(|s|matches!(&s.arguments,syn::PathArguments::AngleBracketed(args) if args.args.iter().any(|a|matches!(a,syn::GenericArgument::Type(syn::Type::Path(p)) if p.path.segments.last().is_some_and(|s|s.ident=="Local")))));
                }
            }
            syn::visit::visit_item_type(self, node);
        }
        fn visit_field(&mut self, node: &'ast syn::Field) {
            if node.ident.as_ref().is_some_and(|i| i == "snapshot") {
                struct FnShape(bool);
                impl<'ast> Visit<'ast> for FnShape {
                    fn visit_trait_bound(&mut self, node: &'ast syn::TraitBound) {
                        if let Some(s) = node.path.segments.last() {
                            if s.ident == "Fn" {
                                if let syn::PathArguments::Parenthesized(p) = &s.arguments {
                                    self.0 = p.inputs.len() == 1
                                        && matches!(&p.inputs[0],syn::Type::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="Point"))
                                        && matches!(&p.output,syn::ReturnType::Type(_,t) if is_optional_payload(t));
                                }
                            }
                        }
                        syn::visit::visit_trait_bound(self, node);
                    }
                }
                let mut shape = FnShape(false);
                shape.visit_type(&node.ty);
                self.snapshot |= shape.0;
            }
            syn::visit::visit_field(self, node);
        }
    }
    let mut sig = Signature {
        local: false,
        snapshot: false,
    };
    sig.visit_file(&syn::parse_file(source).unwrap());
    sig.local && sig.snapshot
}
#[test]
fn drag_payload_signature_matches_doc_nullary_form() {
    assert!(
        source_is_local_and_typed(include_str!("../../src/mount.rs")),
        "the sole snapshot takes a Local press point and returns its declared T, or none to decline"
    );
}
#[test]
fn typed_drag_payload_pin_rejects_erasure_wrong_space_and_comment_only() {
    let good="type Point=openapp_geo::space::Point<openapp_geo::space::Local>;struct DragSourceDecl<T>{snapshot:Rc<dyn Fn(Point)->Option<T>>}";
    assert!(source_is_local_and_typed(good));
    for bad in [
        good.replace("space::Local", "space::Window"),
        good.replace("Fn(Point)", "Fn()"),
        good.replace("Option<T>", "T"),
        good.replace("Option<T>", "Option<Box<dyn Any>>"),
        format!("// {good}"),
    ] {
        assert!(!source_is_local_and_typed(&bad));
    }
}
