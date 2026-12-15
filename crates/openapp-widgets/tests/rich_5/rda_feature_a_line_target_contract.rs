//! F8.2 actual native owner/signature originals, no undefined-symbol compilation.
#![forbid(unsafe_code)]
fn live(attrs: &[syn::Attribute]) -> bool {
    !attrs.iter().any(|a| a.path().is_ident("cfg"))
}
fn ty_eq(a: &syn::Type, b: &syn::Type) -> bool {
    match (a, b) {
        (syn::Type::Path(a), syn::Type::Path(b)) => {
            let (Some(a), Some(b)) = (a.path.segments.last(), b.path.segments.last()) else {
                return false;
            };
            a.ident==b.ident && match(&a.arguments,&b.arguments) {
                (syn::PathArguments::None,syn::PathArguments::None)=>true,
                (syn::PathArguments::AngleBracketed(a),syn::PathArguments::AngleBracketed(b))=>a.args.len()==b.args.len()&&a.args.iter().zip(&b.args).all(|(a,b)|matches!((a,b),(syn::GenericArgument::Type(a),syn::GenericArgument::Type(b)) if ty_eq(a,b))),
                _=>false,
            }
        }
        (syn::Type::Reference(a), syn::Type::Reference(b)) => {
            a.mutability.is_some() == b.mutability.is_some() && ty_eq(&a.elem, &b.elem)
        }
        (syn::Type::Tuple(a), syn::Type::Tuple(b)) => {
            a.elems.len() == b.elems.len() && a.elems.iter().zip(&b.elems).all(|(a, b)| ty_eq(a, b))
        }
        _ => false,
    }
}
fn method(source: &str, owner: &str, name: &str, arguments: &[&str], result: &str) -> bool {
    let owner: syn::Type = syn::parse_str(owner).unwrap();
    let result: syn::Type = syn::parse_str(result).unwrap();
    let arguments: Vec<syn::Type> = arguments
        .iter()
        .map(|a| syn::parse_str(a).unwrap())
        .collect();
    syn::parse_file(source).unwrap().items.iter().any(|node|{
        let syn::Item::Impl(i)=node else{return false;};
        i.trait_.is_none()&&live(&i.attrs)&&ty_eq(&i.self_ty,&owner)&&i.items.iter().any(|node|{
            let syn::ImplItem::Fn(f)=node else{return false;};
            if !matches!(f.vis,syn::Visibility::Public(_))||!live(&f.attrs)||f.sig.ident!=name||f.sig.inputs.len()!=arguments.len()+1{return false;}
            if !matches!(f.sig.inputs.first(),Some(syn::FnArg::Receiver(r)) if r.reference.is_some()&&r.mutability.is_none()){return false;}
            f.sig.inputs.iter().skip(1).zip(&arguments).all(|(a,b)|matches!(a,syn::FnArg::Typed(a) if ty_eq(&a.ty,b)))
                &&matches!(&f.sig.output,syn::ReturnType::Type(_,a) if ty_eq(a,&result))
        })
    })
}
fn source(file: &str) -> String {
    super::rda_source::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join(file),
    )
    .unwrap()
}
#[test]
fn native_handle_resolves_authoritative_line_targets_at_real_window_points() {
    assert!(
        method(
            &source("rich_doc_area.rs"),
            "RichDocAreaHandle",
            "line_insertion_target_at",
            &["Point<Committed>"],
            "Option<DocLineTarget>"
        ),
        "F8 native view point -> immutable line target API missing"
    );
}
#[test]
fn native_handle_consumes_stable_atomic_source_and_target_in_the_existing_transaction_result() {
    assert!(
        method(
            &source("rich_doc_area.rs"),
            "RichDocAreaHandle",
            "move_block_to_line",
            &["BlockId", "&DocLineTarget"],
            "Result<DocTransactionOutcome<()>,DocTransactionError<DocLineTargetError>>"
        ),
        "F8 native sourceID/target -> existing transaction API missing"
    );
}
#[test]
fn immutable_native_target_exposes_stable_byte_and_real_placed_geometry() {
    let s = source("rich_doc_area.rs");
    let parsed = syn::parse_file(&s).unwrap();
    assert!(parsed.items.iter().any(|x|matches!(x,syn::Item::Struct(x) if x.ident=="DocLineTarget"&&live(&x.attrs)&&matches!(x.vis,syn::Visibility::Public(_))&&x.fields.iter().all(|f|!matches!(f.vis,syn::Visibility::Public(_))))),"F8 target must be public with private validation state");
    for (name, result) in [
        ("block", "BlockId"),
        ("byte", "BytePos"),
        ("line_rect", "Rect<Committed>"),
        ("page_column", "Option<(usize,u32)>"),
    ] {
        assert!(
            method(&s, "DocLineTarget", name, &[], result),
            "F8 exact target getter {name} missing"
        );
    }
}
fn exports(tree: &syn::UseTree, name: &str) -> bool {
    match tree {
        syn::UseTree::Path(p) => exports(&p.tree, name),
        syn::UseTree::Name(n) => n.ident == name,
        syn::UseTree::Rename(n) => n.rename == name,
        syn::UseTree::Group(g) => g.items.iter().any(|x| exports(x, name)),
        _ => false,
    }
}
#[test]
fn facade_exports_real_target_and_typed_layout_refusals() {
    let root = source("rich_doc_area.rs");
    let lib = source("lib.rs");
    let root = syn::parse_file(&root).unwrap();
    let lib = syn::parse_file(&lib).unwrap();
    assert!(root.items.iter().any(|x|matches!(x,syn::Item::Enum(x) if x.ident=="DocLineTargetError"&&live(&x.attrs)&&matches!(x.vis,syn::Visibility::Public(_))&&["StaleLayout","InvalidSource","InputBusy","InvalidSelection"].iter().all(|n|x.variants.iter().any(|v|v.ident==*n&&live(&v.attrs))))),"F8 real native typed refusal vocabulary missing");
    for n in ["DocLineTarget", "DocLineTargetError"] {
        assert!(lib.items.iter().any(|x|matches!(x,syn::Item::Use(x) if live(&x.attrs)&&matches!(x.vis,syn::Visibility::Public(_))&&exports(&x.tree,n))),"F8 actual widget facade export {n} missing");
    }
}
#[test]
fn signature_detector_accepts_real_owner_nested_result_and_input_types() {
    assert!(method("impl RichDocAreaHandle {pub fn move_block_to_line(&self,source:BlockId,target:&DocLineTarget)->Result<DocTransactionOutcome<()>,DocTransactionError<DocLineTargetError>>{todo!()}}","RichDocAreaHandle","move_block_to_line",&["BlockId","&DocLineTarget"],"Result<DocTransactionOutcome<()>,DocTransactionError<DocLineTargetError>>"));
}
#[test]
fn signature_detector_rejects_wrong_owner_private_dead_comment_receiver_inputs_and_nested_result() {
    let valid="impl RichDocAreaHandle {pub fn line_insertion_target_at(&self,p:Point<Committed>)->Option<DocLineTarget>{todo!()}}";
    for bad in [
        valid.replace("RichDocAreaHandle", "Other"),
        valid.replace("pub fn", "fn"),
        valid.replace(
            "impl RichDocAreaHandle",
            "#[cfg(any())] impl RichDocAreaHandle",
        ),
        valid.replace("pub fn", "#[cfg(any())] pub fn"),
        format!("//{valid}"),
        valid.replace("&self", "&mut self"),
        valid.replace("Point<Committed>", "Point<Local>"),
        valid.replace("DocLineTarget>", "Other>"),
    ] {
        assert!(!method(
            &bad,
            "RichDocAreaHandle",
            "line_insertion_target_at",
            &["Point<Committed>"],
            "Option<DocLineTarget>"
        ));
    }
}
