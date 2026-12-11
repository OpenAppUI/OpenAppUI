//! Actual document callback declarations must expose only closed local drawing.
use syn::{FnArg, GenericArgument, PathArguments, TraitItem, Type};
fn paint_contract(source: &str, name: &str) -> bool {
    let file = syn::parse_file(source).unwrap();
    let Some(item) = file.items.iter().find_map(|item| match item {
        syn::Item::Trait(item) if item.ident == name => Some(item),
        _ => None,
    }) else {
        return false;
    };
    let Some(method) = item.items.iter().find_map(|item| match item {
        TraitItem::Fn(method) if method.sig.ident == "paint" => Some(method),
        _ => None,
    }) else {
        return false;
    };
    let args: Vec<_> = method
        .sig
        .inputs
        .iter()
        .filter_map(|arg| match arg {
            FnArg::Typed(arg) => Some(arg.ty.as_ref()),
            _ => None,
        })
        .collect();
    if args.len() != 3 {
        return false;
    }
    let Type::Reference(context) = args[1] else {
        return false;
    };
    let Type::Path(context) = context.elem.as_ref() else {
        return false;
    };
    if context
        .path
        .segments
        .last()
        .is_none_or(|part| part.ident != "LocalPaintCtx")
    {
        return false;
    }
    let Type::Path(bounds) = args[2] else {
        return false;
    };
    let Some(bounds) = bounds.path.segments.last() else {
        return false;
    };
    if bounds.ident != "Rect" {
        return false;
    }
    let PathArguments::AngleBracketed(args) = &bounds.arguments else {
        return false;
    };
    args.args.iter().any(|arg| matches!(arg, GenericArgument::Type(Type::Path(marker)) if marker.path.segments.last().is_some_and(|part|part.ident=="Local")))
}
#[test]
fn document_renderer_paint_signatures_are_closed_local_programs() {
    let source = include_str!("../../../openapp-text/src/doc_layout.rs");
    for name in [
        "DocEmbedRenderer",
        "TypedDocEmbedRenderer",
        "DocObjectRenderer",
    ] {
        assert!(
            paint_contract(source, name),
            "{name}::paint exposes raw PaintCtx/Painter or non-local bounds"
        );
    }
}
#[test]
fn document_callback_parser_rejects_raw_missing_and_wrong_space_signatures() {
    let closed = "trait DocEmbedRenderer { fn paint(&self,p:&dyn Any,c:&mut LocalPaintCtx<'_, '_>,b:Rect<Local>); }";
    assert!(paint_contract(closed, "DocEmbedRenderer"));
    for source in [
        closed.replace("LocalPaintCtx<'_, '_>", "PaintCtx<'_>"),
        closed.replace("LocalPaintCtx<'_, '_>", "dyn Painter"),
        closed.replace("Rect<Local>", "Rect<Committed>"),
        closed.replace("fn paint", "fn unrelated"),
        format!("// {closed}\ntrait DocEmbedRenderer {{}}"),
    ] {
        assert!(
            !paint_contract(&source, "DocEmbedRenderer"),
            "parser accepted {source}"
        );
    }
}
