//! W7-12b AP#15: a sealed storage bridge and an associated built-in codec.
#![forbid(unsafe_code)]
#[test]
fn app_codecs_have_a_closed_record_and_a_sealed_blanket_bridge() {
    let file =
        syn::parse_file(include_str!("../../crates/openapp-widget/src/reactive.rs")).unwrap();
    let codec = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Trait(t) if t.ident == "PersistEncode" => Some(t),
            _ => None,
        })
        .expect("PersistEncode must let app enums encode without Preferences access");
    for name in ["encode", "decode"] {
        assert!(codec
            .items
            .iter()
            .any(|i| matches!(i, syn::TraitItem::Fn(f) if f.sig.ident == name)));
    }
    assert!(
        codec
            .items
            .iter()
            .any(|i| matches!(i, syn::TraitItem::Type(t)
        if t.ident == "Record" && t.bounds.iter().any(|b| matches!(b,
            syn::TypeParamBound::Trait(t) if t.path.is_ident("PersistValue"))))),
        "the associated record must use the sealed PersistValue codec"
    );
    assert!(
        !file.items.iter().any(|i| matches!(i, syn::Item::Enum(e)
        if e.ident == "PersistRecord" || e.ident == "PersistRecordKind")),
        "the associated-type ruling adds neither a runtime record enum nor a kind enum"
    );
    let value = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Trait(t) if t.ident == "PersistValue" => Some(t),
            _ => None,
        })
        .unwrap();
    assert!(
        value
            .supertraits
            .iter()
            .any(|b| matches!(b, syn::TypeParamBound::Trait(t)
        if t.path.segments.last().is_some_and(|s| s.ident == "Sealed"))),
        "PersistValue must remain sealed"
    );
    assert!(
        file.items
            .iter()
            .any(|item| matches!(item, syn::Item::Impl(i)
        if i.trait_.as_ref().is_some_and(|(_, path, _)| path.is_ident("PersistValue"))
        && i.generics.type_params().any(|t| t.bounds.iter().any(|b| matches!(b,
            syn::TypeParamBound::Trait(t) if t.path.is_ident("PersistEncode")))))),
        "every app codec must reach PersistValue through the one blanket impl"
    );
}

fn has_builtin_record_bound(generics: &syn::Generics) -> bool {
    generics.where_clause.as_ref().is_some_and(|clause| {
        clause.predicates.iter().any(|predicate| {
            matches!(predicate, syn::WherePredicate::Type(p)
            if matches!(&p.bounded_ty, syn::Type::Path(t) if t.path.segments.len() == 2
                && t.path.segments[0].ident == "T" && t.path.segments[1].ident == "Record")
            && p.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Trait(t)
                if t.path.segments.last().is_some_and(|s| s.ident == "BuiltinRecord"))))
        })
    })
}
#[test]
fn associated_record_is_closed_to_the_five_builtin_codecs() {
    let file =
        syn::parse_file(include_str!("../../crates/openapp-widget/src/reactive.rs")).unwrap();
    let sealed = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Mod(m) if m.ident == "persist_value_sealed" => Some(m),
            _ => None,
        })
        .unwrap();
    assert!(
        matches!(sealed.vis, syn::Visibility::Inherited),
        "record marker stays private"
    );
    let (_, items) = sealed.content.as_ref().unwrap();
    let mut records = Vec::new();
    for item in items {
        if let syn::Item::Impl(i) = item {
            if i.trait_
                .as_ref()
                .is_some_and(|(_, p, _)| p.is_ident("BuiltinRecord"))
            {
                assert!(
                    i.generics.params.is_empty(),
                    "no generic built-in record implementations"
                );
                match i.self_ty.as_ref() {
                    syn::Type::Path(t) if t.path.segments.len() == 1 => {
                        records.push(t.path.segments[0].ident.to_string())
                    }
                    _ => panic!("a built-in record must name its concrete primitive"),
                }
            }
        }
    }
    records.sort();
    assert_eq!(records, ["String", "bool", "f64", "i64", "u64"],
        "the associated Record currently accepts another app codec or itself; only five built-ins are permitted");
    let bridge = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Impl(i)
                if i.trait_
                    .as_ref()
                    .is_some_and(|(_, p, _)| p.is_ident("PersistValue"))
                    && !i.generics.params.is_empty() =>
            {
                Some(i)
            }
            _ => None,
        })
        .unwrap();
    assert!(
        has_builtin_record_bound(&bridge.generics),
        "the blanket storage bridge must require a built-in Record"
    );
    let seal = items
        .iter()
        .find_map(|item| match item {
            syn::Item::Impl(i)
                if i.trait_
                    .as_ref()
                    .is_some_and(|(_, p, _)| p.is_ident("Sealed"))
                    && !i.generics.params.is_empty() =>
            {
                Some(i)
            }
            _ => None,
        })
        .unwrap();
    assert!(
        has_builtin_record_bound(&seal.generics),
        "the seal must enforce the same closed Record boundary"
    );
}
#[test]
fn builtin_record_boundary_detector_requires_the_associated_type_and_marker() {
    let correct: syn::ItemImpl = syn::parse_str(
        "impl<T: PersistEncode> PersistValue for T where T::Record: private::BuiltinRecord {}",
    )
    .unwrap();
    let wrong: syn::ItemImpl = syn::parse_str(
        "impl<T: PersistEncode> PersistValue for T where T: private::BuiltinRecord {}",
    )
    .unwrap();
    let open: syn::ItemImpl =
        syn::parse_str("impl<T: PersistEncode> PersistValue for T {}").unwrap();
    assert!(has_builtin_record_bound(&correct.generics));
    assert!(!has_builtin_record_bound(&wrong.generics));
    assert!(!has_builtin_record_bound(&open.generics));
}
