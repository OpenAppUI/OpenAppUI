//! Declaration originals parse actual owners; missing APIs remain runtime RED.
fn source(krate: &str, file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    super::rda_source::read_to_string(root.join(krate).join("src").join(file)).unwrap()
}
fn leaf(ty: &syn::Type, name: &str) -> bool {
    matches!(ty,syn::Type::Path(p)if p.qself.is_none()&&p.path.segments.last().is_some_and(|part|
        part.ident==name&&matches!(part.arguments,syn::PathArguments::None)))
}
fn enabled(attrs: &[syn::Attribute]) -> bool {
    !attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}
fn method(text: &str, owner: &str, name: &str, table: &str, argument: &str, mutable: bool) -> bool {
    syn::parse_file(text).unwrap().items.iter().any(|item| {
        let syn::Item::Impl(item)=item else{return false;};
        if item.trait_.is_some()||!enabled(&item.attrs)
            ||!matches!(&*item.self_ty,syn::Type::Path(p)if p.qself.is_none()&&p.path.segments.len()==1&&p.path.segments[0].ident==owner) {return false;}
        item.items.iter().any(|item| {
            let syn::ImplItem::Fn(f)=item else{return false;};
            let syn::ReturnType::Type(_,result)=&f.sig.output else{return false;};
            let receiver=matches!(f.sig.inputs.first(),Some(syn::FnArg::Receiver(r))if r.reference.is_some()&&r.mutability.is_some()==mutable);
            let args:Vec<_>=f.sig.inputs.iter().filter_map(|a|if let syn::FnArg::Typed(a)=a{Some(&*a.ty)}else{None}).collect();
            f.sig.ident==name&&enabled(&f.attrs)&&matches!(f.vis,syn::Visibility::Public(_))
                &&f.sig.generics.params.is_empty()&&f.sig.unsafety.is_none()&&f.sig.asyncness.is_none()&&f.sig.variadic.is_none()
                &&receiver&&leaf(result,"bool")&&args.len()==2&&leaf(args[0],table)&&leaf(args[1],argument)
        })
    })
}
/// The model owners address a table by block index; the editor handle by the
/// table's `BlockId` (one addressing scheme on the public handle).
fn both(text: &str, owner: &str, mutable: bool) -> bool {
    let table = if owner == "RichDocAreaHandle" {
        "BlockId"
    } else {
        "usize"
    };
    method(text, owner, "merge_table_cells", table, "CellRect", mutable)
        && method(
            text,
            owner,
            "unmerge_table_cell",
            table,
            "CellAddr",
            mutable,
        )
}
#[test]
fn model_declares_one_managed_merge_and_unmerge_on_the_original_document_owner() {
    assert!(
        both(&source("openapp-text", "rich_doc.rs"), "RichDocModel", true),
        "original document owner must declare typed merge/unmerge commands"
    );
}
#[test]
fn shared_edit_guard_declares_the_same_original_merge_and_unmerge() {
    assert!(
        both(
            &source("openapp-text", "shared_rich_doc.rs"),
            "SharedRichDocEdit",
            true
        ),
        "managed edit guard must declare the same merge/unmerge commands"
    );
}
#[test]
fn native_editor_handle_declares_merge_and_unmerge_through_the_existing_history_door() {
    assert!(
        both(
            &source("openapp-widgets", "rich_doc_area.rs"),
            "RichDocAreaHandle",
            false
        ),
        "existing native editor handle must declare merge/unmerge commands"
    );
}
#[test]
fn declaration_detector_requires_enabled_public_methods_on_the_actual_owner_and_receiver() {
    let good="impl SharedRichDocEdit<'_>{pub fn merge_table_cells(&mut self,t:usize,r:CellRect)->bool{true}pub fn unmerge_table_cell(&mut self,t:usize,a:CellAddr)->bool{true}}";
    assert!(both(good, "SharedRichDocEdit", true));
    for bad in [
        good.replace("pub fn", "fn"),
        good.replace("&mut self", "&self"),
        good.replace("SharedRichDocEdit", "Other"),
        good.replace("->bool", "->u32"),
        format!("#[cfg(any())]{good}"),
        good.replace("CellRect", "CellAddr"),
    ] {
        assert!(!both(&bad, "SharedRichDocEdit", true));
    }
}
