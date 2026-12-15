//! Prepared F9e declaration originals; no producer/runtime semantics claimed.
fn enabled(attrs: &[syn::Attribute]) -> bool {
    !attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}
fn leaf(ty: &syn::Type, name: &str) -> bool {
    matches!(ty,syn::Type::Path(p) if p.qself.is_none()&&p.path.segments.last().is_some_and(|s|s.ident==name&&matches!(s.arguments,syn::PathArguments::None)))
}
fn declares_props_module(text: &str) -> bool {
    syn::parse_file(text).unwrap().items.iter().any(|item| {
        matches!(item,syn::Item::Mod(module) if module.ident=="cell_props"&&module.content.is_none()
            &&enabled(&module.attrs)&&!module.attrs.iter().any(|attr|attr.path().is_ident("path")))
    })
}
fn publicly_exports_props(text: &str) -> bool {
    syn::parse_file(text).unwrap().items.iter().any(|item| {
        let syn::Item::Use(item) = item else {
            return false;
        };
        if !enabled(&item.attrs) || !matches!(item.vis, syn::Visibility::Public(_)) {
            return false;
        }
        let syn::UseTree::Path(path) = &item.tree else {
            return false;
        };
        let syn::UseTree::Group(group) = &*path.tree else {
            return false;
        };
        path.ident == "cell_props"
            && [
                "DocCellBorder",
                "DocCellBorders",
                "DocCellProps",
                "DocCellVerticalAlign",
            ]
            .iter()
            .all(|wanted| {
                group
                    .items
                    .iter()
                    .any(|item| matches!(item,syn::UseTree::Name(name) if name.ident==*wanted))
            })
    })
}
fn source(krate: &str, file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let path = root.join(krate).join("src").join(file);
    let mut text = super::rda_source::read_to_string(&path).unwrap();
    // Follow only the actual enabled module declaration; the shared reader
    // intentionally expands the widget owner, not rich_doc.rs model modules.
    if krate == "openapp-text"
        && file == "rich_doc.rs"
        && declares_props_module(&text)
        && publicly_exports_props(&text)
    {
        let child = std::fs::read_to_string(path.with_extension("").join("cell_props.rs")).unwrap();
        text.push('\n');
        // Inlined, the child's inner docs would not parse: the one lexer demotes them.
        text.push_str(
            &xtask::walk::lex(&child)
                .expect("source-presence input must lex")
                .inner_docs_as_plain(),
        );
    }
    text
}
fn field(text: &str, owner: &str, name: &str, ty: &str) -> bool {
    syn::parse_file(text).unwrap().items.iter().any(|i| {
        let syn::Item::Struct(s) = i else {
            return false;
        };
        s.ident == owner
            && enabled(&s.attrs)
            && matches!(s.vis, syn::Visibility::Public(_))
            && s.fields.iter().any(|f| {
                f.ident.as_ref().is_some_and(|n| n == name)
                    && enabled(&f.attrs)
                    && matches!(f.vis, syn::Visibility::Public(_))
                    && leaf(&f.ty, ty)
            })
    })
}
fn optional_color(text: &str) -> bool {
    syn::parse_file(text).unwrap().items.iter().any(|item| {
        let syn::Item::Struct(s)=item else{return false;};
        s.ident=="DocCellProps"&&enabled(&s.attrs)&&matches!(s.vis,syn::Visibility::Public(_))&&s.fields.iter().any(|f| {
            if f.ident.as_ref().is_none_or(|n|n!="fill")||!enabled(&f.attrs)||!matches!(f.vis,syn::Visibility::Public(_)){return false;}
            let syn::Type::Path(p)=&f.ty else{return false;};let Some(last)=p.path.segments.last() else{return false;};
            let syn::PathArguments::AngleBracketed(args)=&last.arguments else{return false;};
            last.ident=="Option"&&args.args.len()==1&&matches!(args.args.first(),Some(syn::GenericArgument::Type(ty)) if leaf(ty,"Color"))
        })
    })
}
fn method(text: &str, owner: &str, args: &[&str], mutable: bool) -> bool {
    syn::parse_file(text).unwrap().items.iter().any(|i| {
        let syn::Item::Impl(i)=i else{return false;};
        let owner_matches=matches!(&*i.self_ty,syn::Type::Path(p) if p.qself.is_none()&&p.path.leading_colon.is_none()&&p.path.segments.len()==1&&p.path.segments[0].ident==owner);
        if i.trait_.is_some()||!enabled(&i.attrs)||!owner_matches{return false;}
        i.items.iter().any(|item| {
            let syn::ImplItem::Fn(f)=item else{return false;};
            let syn::ReturnType::Type(_,result)=&f.sig.output else{return false;};
            let receiver=matches!(f.sig.inputs.first(),Some(syn::FnArg::Receiver(r)) if r.reference.is_some()&&r.mutability.is_some()==mutable);
            let input:Vec<_>=f.sig.inputs.iter().filter_map(|a|match a {syn::FnArg::Typed(a)=>Some(&*a.ty),_=>None}).collect();
            f.sig.ident=="set_table_cell_props"&&matches!(f.vis,syn::Visibility::Public(_))&&enabled(&f.attrs)
                &&f.sig.generics.params.is_empty()&&f.sig.unsafety.is_none()&&f.sig.asyncness.is_none()&&f.sig.variadic.is_none()
                &&receiver&&leaf(result,"bool")&&input.len()==args.len()&&input.iter().zip(args).all(|(ty,name)|leaf(ty,name))
        })
    })
}
#[test]
fn original_cell_owns_authored_properties_outside_its_paragraph_text() {
    assert!(field(
        &source("openapp-text", "rich_doc.rs"),
        "StyledParagraphCell",
        "props",
        "DocCellProps"
    ));
}
#[test]
fn authored_cell_properties_declare_vertical_alignment_and_four_physical_sides() {
    let s = source("openapp-text", "rich_doc.rs");
    assert!(optional_color(&s));
    assert!(
        field(&s, "DocCellProps", "vertical_align", "DocCellVerticalAlign")
            && field(&s, "DocCellProps", "borders", "DocCellBorders")
    );
    assert!(["top", "right", "bottom", "left"].iter().all(|name| field(
        &s,
        "DocCellBorders",
        name,
        "DocCellBorder"
    )));
}
#[test]
fn model_declares_existing_cell_property_write_command() {
    assert!(method(
        &source("openapp-text", "rich_doc.rs"),
        "RichDocModel",
        &["usize", "CellAddr", "DocCellProps"],
        true
    ));
}
#[test]
fn managed_original_owner_declares_the_same_cell_property_command() {
    assert!(method(
        &source("openapp-text", "shared_rich_doc.rs"),
        "SharedRichDocEdit",
        &["usize", "CellAddr", "DocCellProps"],
        true
    ));
}
#[test]
fn native_handle_declares_cell_property_command_through_existing_editor() {
    // The handle has ONE spelling of the cell-property command, addressed by
    // the table's BlockId: `set_table_cell_properties`; the index-addressed
    // `set_table_cell_props` is not a second door beside it.
    let handle = source("openapp-widgets", "rich_doc_area.rs");
    assert!(!method(
        &handle,
        "RichDocAreaHandle",
        &["usize", "CellAddr", "DocCellProps"],
        false
    ));
    let code: String = handle.split_whitespace().collect();
    assert!(code.contains("pubfnset_table_cell_properties(&self,start_revision:u64,table:BlockId,"));
    assert!(!code.contains("pubfnset_table_cell_props("));
}
#[test]
fn cell_property_detectors_reject_private_disabled_wrong_owner_or_receiver() {
    assert!(field(
        "pub struct StyledParagraphCell{pub props:DocCellProps}",
        "StyledParagraphCell",
        "props",
        "DocCellProps"
    ));
    for s in [
        "pub struct Other{pub props:DocCellProps}",
        "pub struct StyledParagraphCell{props:DocCellProps}",
        "#[cfg(any())] pub struct StyledParagraphCell{pub props:DocCellProps}",
    ] {
        assert!(!field(s, "StyledParagraphCell", "props", "DocCellProps"));
    }
    let exported =
        "pub use cell_props::{DocCellBorder,DocCellBorders,DocCellProps,DocCellVerticalAlign};";
    assert!(publicly_exports_props(exported));
    assert!(!publicly_exports_props(&exported.replace("pub use", "use")));
    assert!(!publicly_exports_props(
        &exported.replace("cell_props", "other")
    ));
    assert!(!publicly_exports_props(&format!(
        "#[cfg(any())] {exported}"
    )));
    assert!(!publicly_exports_props(&format!("// {exported}")));
    assert!(declares_props_module("mod cell_props;"));
    for decoy in [
        "// mod cell_props;",
        "mod other;",
        "#[cfg(any())] mod cell_props;",
        "#[cfg_attr(all(),cfg(any()))] mod cell_props;",
        "#[path=\"decoy.rs\"] mod cell_props;",
    ] {
        assert!(!declares_props_module(decoy));
    }
    assert!(optional_color(
        "pub struct DocCellProps{pub fill:Option<Color>}"
    ));
    assert!(!optional_color(
        "pub struct DocCellProps{pub fill:Vec<Color>}"
    ));
    assert!(!optional_color(
        "pub struct DocCellProps{fill:Option<Color>}"
    ));
    let good="impl RichDocModel{pub fn set_table_cell_props(&mut self,t:usize,c:CellAddr,p:DocCellProps)->bool{true}}";
    assert!(method(
        good,
        "RichDocModel",
        &["usize", "CellAddr", "DocCellProps"],
        true
    ));
    let managed="impl SharedRichDocEdit<'_>{pub fn set_table_cell_props(&mut self,t:usize,c:CellAddr,p:DocCellProps)->bool{true}}";
    assert!(method(
        managed,
        "SharedRichDocEdit",
        &["usize", "CellAddr", "DocCellProps"],
        true
    ));
    for s in [
        good.replace("pub fn", "fn"),
        good.replace("&mut self", "&self"),
        good.replace("RichDocModel", "Other"),
        format!("#[cfg(any())] {good}"),
        good.replace("->bool", "->u32"),
    ] {
        assert!(!method(
            &s,
            "RichDocModel",
            &["usize", "CellAddr", "DocCellProps"],
            true
        ));
    }
}
