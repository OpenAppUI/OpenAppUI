//! U4-7 a: only the two document leaves leave the recursive paint walk here.
#![forbid(unsafe_code)]

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=source-shape-arm; mechanism=header ownership is a realized slot and the document leaves use explicit allocation without recursive depth
use crate::rda_source;
#[test]
fn document_leaf_callers_use_explicit_allocation() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let doc = rda_source::read_to_string(root.join("crates/openapp-widgets/src/rich_doc_area.rs"))
        .unwrap();
    let fragment = &doc[doc.find("fn paint_doc_fragment(").unwrap()..];
    let fragment = &fragment[..fragment.find("\n}").unwrap()];
    assert!(
        squash(fragment).contains(&squash("ctx.paint_explicit_allocation(&fragment, bounds)")),
        "U4-7 a: DocFragmentPaint still enters recursive detached scope"
    );
    let page = &doc[doc.find("pub fn paint_page(").unwrap()..];
    let page = &page[..page.find("\n    }").unwrap()];
    assert!(
        squash(page).contains(&squash("destination.paint_leaf(ctx, &replay)")),
        "U4-7 a: PageReplay still enters recursive detached scope"
    );
    let fixture =
        rda_source::read_to_string(root.join("crates/openapp-widget/src/local_paint.rs")).unwrap();
    let leaf = &fixture[fixture
        .find("pub fn paint_leaf(")
        .expect("explicit fixture leaf allocation door")..];
    let leaf = &leaf[..leaf.find("\n    }").unwrap()];
    assert!(squash(leaf).contains(&squash("ctx.paint_explicit_allocation(widget, bounds)")));
    assert!(!squash(leaf).contains(&squash("paint_detached(")));
    assert!(
        !squash(&fixture).contains(&squash("ctx.paint_detached(widget, bounds)")),
        "Heat 2 has retired the recursive fixture door"
    );
}

use syn::visit::Visit;
#[derive(Default)]
struct HeaderRegistration {
    slot: bool,
    realized: bool,
}
impl<'a> Visit<'a> for HeaderRegistration {
    fn visit_item_struct(&mut self, s: &'a syn::ItemStruct) {
        if s.ident == "DisclosureGroup" {
            for f in &s.fields {
                if f.ident.as_ref().is_some_and(|n| n == "header_widget") {
                    let syn::Type::Path(p) = &f.ty else {
                        continue;
                    };
                    let syn::PathArguments::AngleBracketed(args) =
                        &p.path.segments.last().unwrap().arguments
                    else {
                        continue;
                    };
                    self.slot = args.args.iter().any(|a| matches!(a, syn::GenericArgument::Type(syn::Type::Path(p)) if p.path.segments.last().unwrap().ident == "ChildSlot"));
                }
            }
        }
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        if f.sig.ident == "register_children" {
            syn::visit::visit_block(self, &f.block);
        }
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        self.realized |= e.method == "realize" && header_receiver(&e.receiver);
        syn::visit::visit_expr_method_call(self, e);
    }
}
fn header_receiver(receiver: &syn::Expr) -> bool {
    let syn::Expr::MethodCall(get) = receiver else {
        return false;
    };
    let syn::Expr::Field(field) = &*get.receiver else {
        return false;
    };
    get.method == "get_mut"
        && matches!(&field.member, syn::Member::Named(n) if n == "header_widget")
}
fn header_registration(src: &str) -> HeaderRegistration {
    let mut d = HeaderRegistration::default();
    d.visit_file(&syn::parse_file(src).unwrap());
    d
}
#[test]
fn header_detector_ignores_comment_claims_and_requires_the_real_slot() {
    let good = header_registration("struct DisclosureGroup { header_widget: RefCell<ChildSlot> } impl Widget for DisclosureGroup { fn register_children(&mut self, arena: &mut Arena) { self.header_widget.get_mut().realize(arena); } }");
    assert!(good.slot && good.realized);
    let bad = header_registration("// self.header_widget.get_mut().realize(arena)\nstruct DisclosureGroup { header_widget: RefCell<Option<Box<dyn Widget>>> } impl Widget for DisclosureGroup { fn register_children(&mut self, arena: &mut Arena) { self.body.get_mut().realize(arena); } }");
    assert!(!bad.slot && !bad.realized);
}
#[test]
fn disclosure_header_is_an_arena_child() {
    let src = rda_source::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/disclosure_group.rs"),
    )
    .unwrap();
    let d = header_registration(&src);
    assert!(
        d.slot && d.realized,
        "U4-7 a: the header remains a detached production root; it needs a realized ChildSlot"
    );
}

/// Whitespace-free, without a trailing comma before `)` / `}`: a needle reads
/// the same whatever rustfmt's layout.
fn squash(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace(",)", ")")
        .replace(",}", "}")
}
