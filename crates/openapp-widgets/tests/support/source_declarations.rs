//! Declaration oracles read named types/methods, never a prose signature.
use syn::{GenericArgument, Item, PathArguments, Type};
fn spelling(ty: &Type) -> String {
    let Type::Path(p) = ty else {
        panic!("expected a path type")
    };
    assert!(p.qself.is_none(), "qualified self is not this declaration");
    p.path
        .segments
        .iter()
        .map(|s| {
            let mut name = s.ident.to_string();
            match &s.arguments {
                PathArguments::None => {}
                PathArguments::AngleBracketed(a) => {
                    let args = a
                        .args
                        .iter()
                        .map(|a| match a {
                            GenericArgument::Type(t) => spelling(t),
                            _ => panic!("expected type argument"),
                        })
                        .collect::<Vec<_>>();
                    name.push('<');
                    name.push_str(&args.join(","));
                    name.push('>');
                }
                _ => panic!("unexpected path arguments"),
            }
            name
        })
        .collect::<Vec<_>>()
        .join("::")
}
pub fn field_type(source: &str, owner: &str, field: &str) -> String {
    let parsed = syn::parse_file(source).expect("valid source");
    let s = parsed
        .items
        .iter()
        .find_map(|i| match i {
            Item::Struct(s) if s.ident == owner => Some(s),
            _ => None,
        })
        .expect("named owner declaration");
    let f = s
        .fields
        .iter()
        .find(|f| f.ident.as_ref().is_some_and(|i| i == field))
        .expect("named field declaration");
    spelling(&f.ty)
}
pub fn method_signature(
    source: &str,
    owner: &str,
    method: &str,
) -> (bool, Vec<(String, String)>, String) {
    let parsed = syn::parse_file(source).expect("valid source");
    let f = parsed
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Impl(i)
                if i.trait_.is_none() && spelling(&i.self_ty).split('<').next() == Some(owner) =>
            {
                Some(i)
            }
            _ => None,
        })
        .flat_map(|i| &i.items)
        .find_map(|i| match i {
            syn::ImplItem::Fn(f) if f.sig.ident == method => Some(f),
            _ => None,
        })
        .expect("named inherent method");
    assert!(matches!(f.vis, syn::Visibility::Public(_)), "public method");
    let mut owned_mut_receiver = false;
    let mut args = Vec::new();
    for arg in &f.sig.inputs {
        match arg {
            syn::FnArg::Receiver(r) => {
                owned_mut_receiver = r.reference.is_none() && r.mutability.is_some();
            }
            syn::FnArg::Typed(t) => {
                let syn::Pat::Ident(p) = t.pat.as_ref() else {
                    panic!("named parameter")
                };
                args.push((p.ident.to_string(), spelling(&t.ty)));
            }
        }
    }
    let syn::ReturnType::Type(_, ty) = &f.sig.output else {
        panic!("explicit return type")
    };
    (owned_mut_receiver, args, spelling(ty))
}
