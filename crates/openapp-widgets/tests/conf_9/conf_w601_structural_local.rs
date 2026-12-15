//! Structural placements are parent-local, never native Window geometry.
use std::{fs, path::PathBuf};
fn is_local_rect(ty: &syn::Type) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };
    let Some(segment) = path.path.segments.last() else {
        return false;
    };
    if segment.ident != "Rect" {
        return false;
    }
    let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
        return false;
    };
    args.args.len() == 1
        && matches!(args.args.first(),Some(syn::GenericArgument::Type(syn::Type::Path(p))) if p.path.segments.last().is_some_and(|s|s.ident=="Local"))
}
fn carrier_is_local(source: &str) -> bool {
    syn::parse_file(source).unwrap().items.iter().any(|item| matches!(item,syn::Item::Struct(s) if s.ident=="StructuralChildPlacement" && s.fields.iter().any(|f|f.ident.as_ref().is_some_and(|id|id=="rect")&&is_local_rect(&f.ty))))
}
#[test]
fn structural_child_carrier_is_parent_local() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src/layout.rs");
    assert!(
        carrier_is_local(&fs::read_to_string(path).unwrap()),
        "StructuralChildPlacement.rect must declare Rect<Local> at its actual public boundary"
    );
}
#[test]
fn structural_lowering_consumes_local_geometry() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src/shadow.rs");
    let ast = syn::parse_file(&fs::read_to_string(path).unwrap()).unwrap();
    let f = ast
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Fn(f) if f.sig.ident == "apply_structural_child_placement" => Some(f),
            _ => None,
        })
        .unwrap();
    assert!(f.sig.inputs.iter().any(|arg|matches!(arg,syn::FnArg::Typed(p) if matches!(&*p.pat,syn::Pat::Ident(i) if i.ident=="rect")&&is_local_rect(&p.ty))),"actual Taffy placement lowering must consume Local, not accept Window or arbitrary output markers");
}
#[test]
fn local_carrier_parser_rejects_docs_default_and_window_controls() {
    assert!(!carrier_is_local(
        "/// pub struct StructuralChildPlacement { pub rect: Rect<Local> }\nstruct Other;"
    ));
    assert!(!carrier_is_local(
        "pub struct StructuralChildPlacement { pub rect: Rect }"
    ));
    assert!(!carrier_is_local(
        "pub struct StructuralChildPlacement { pub rect: Rect<Window> }"
    ));
    assert!(carrier_is_local("pub struct StructuralChildPlacement { pub rect: openapp_geo::space::Rect<openapp_geo::space::Local> }"));
}

#[test]
fn visual_geometry_has_only_a_final_structural_consumer() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src/layout.rs");
    let ast = syn::parse_file(&fs::read_to_string(path).unwrap()).unwrap();
    let method = ast
        .items
        .iter()
        .find_map(|item| {
            let syn::Item::Impl(i) = item else {
                return None;
            };
            let syn::Type::Path(p) = &*i.self_ty else {
                return None;
            };
            if p.path
                .segments
                .last()
                .is_none_or(|s| s.ident != "StructuralChildPlacement")
            {
                return None;
            }
            i.items.iter().find_map(|member| match member {
                syn::ImplItem::Fn(f) if f.sig.ident == "visual" => Some(f),
                _ => None,
            })
        })
        .expect("direction-mapped artwork must be consumed by the final structural record");
    assert!(method.sig.inputs.iter().any(|arg| {
        let syn::FnArg::Typed(p)=arg else {return false};
        let syn::Type::Path(t)=&*p.ty else {return false};
        let Some(s)=t.path.segments.last() else {return false};
        let syn::PathArguments::AngleBracketed(a)=&s.arguments else {return false};
        s.ident=="Rect" && matches!(a.args.first(),Some(syn::GenericArgument::Type(syn::Type::Path(p))) if p.path.segments.last().is_some_and(|s|s.ident=="Visual"))
    }));
}
