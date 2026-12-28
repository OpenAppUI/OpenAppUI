//! w5-99: cancellation owners advertise immediate-drop consequences.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use syn::{
    visit::{self, Visit},
    Item, Type, Visibility,
};

#[derive(Default)]
struct Calls(BTreeSet<String>);
impl<'ast> Visit<'ast> for Calls {
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.0.insert(node.method.to_string());
        if matches!(node.method.to_string().as_str(), "set" | "store")
            && node.args.first().is_some_and(
                |a| matches!(a,syn::Expr::Lit(l) if matches!(&l.lit,syn::Lit::Bool(v) if !v.value)),
            )
            && matches!(&*node.receiver,syn::Expr::Field(f) if matches!(&f.member,syn::Member::Named(n) if n=="alive"))
        {
            self.0.insert("disable_live_subscription".into());
        }
        visit::visit_expr_method_call(self, node);
    }
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = node.func.as_ref() {
            if let Some(s) = p.path.segments.last() {
                self.0.insert(s.ident.to_string());
            }
        }
        visit::visit_expr_call(self, node);
    }
}
fn type_name(ty: &Type) -> Option<String> {
    if let Type::Path(p) = ty {
        p.path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}
fn must_use(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("must_use") && matches!(&a.meta,syn::Meta::NameValue(v) if matches!(&v.value,syn::Expr::Lit(l) if matches!(&l.lit,syn::Lit::Str(s) if !s.value().is_empty()))))
}
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && matches!(&a.meta,syn::Meta::List(l) if l.tokens.to_string()=="test")
    })
}
const HANDLES: &[&str] = &[
    "CancelHandle",
    "EffectHandle",
    "IntervalHandle",
    "TimerHandle",
];
fn has_handle(ty: &Type, weak: bool) -> bool {
    if let Type::Path(p) = ty {
        if p.path.segments.last().is_some_and(|s| s.ident == "Weak") && !weak {
            return false;
        }
        p.path.segments.iter().any(|s| HANDLES.iter().any(|handle| s.ident == handle)
            || matches!(&s.arguments,syn::PathArguments::AngleBracketed(a) if a.args.iter().any(|a|matches!(a,syn::GenericArgument::Type(t) if has_handle(t,weak)))))
    } else {
        false
    }
}
fn inspect(
    items: &[Item],
    declarations: &mut BTreeMap<String, bool>,
    cancels: &mut BTreeSet<String>,
) {
    let fields: BTreeMap<_, _> = items
        .iter()
        .filter_map(|i| {
            if let Item::Struct(s) = i {
                Some((s.ident.to_string(), &s.fields))
            } else {
                None
            }
        })
        .collect();
    for item in items {
        match item {
            Item::Struct(s) if !test_only(&s.attrs) => {
                declarations.insert(s.ident.to_string(), must_use(&s.attrs));
                // A direct owning field delegates Drop, including IntervalHandle and
                // Subscription. A Weak pointer is not ownership. These are the
                // cancellation capabilities whose type can arm Drop without an impl.
                if matches!(s.vis, Visibility::Public(_))
                    && s.fields.iter().any(|f| has_handle(&f.ty, false))
                {
                    cancels.insert(s.ident.to_string());
                }
            }
            Item::Impl(i)
                if !test_only(&i.attrs)
                    && i.trait_
                        .as_ref()
                        .is_some_and(|(_, p, _)| p.segments.last().unwrap().ident == "Drop") =>
            {
                let mut calls = Calls::default();
                calls.visit_item_impl(i);
                let owner = type_name(&i.self_ty).expect("named cancellation owner");
                // A Drop that clears/takes a declared timer/effect owner also
                // cancels through wrappers, including an upgraded Weak slot.
                let delegated = fields
                    .get(&owner)
                    .is_some_and(|f| f.iter().any(|f| has_handle(&f.ty, true)))
                    && calls.0.iter().any(|c| {
                        matches!(c.as_str(), "take" | "clear" | "drop" | "try_borrow_mut")
                    });
                if delegated
                    || calls.0.iter().any(|c| {
                        matches!(
                            c.as_str(),
                            "request_cancel"
                                | "cancel"
                                | "teardown_binding"
                                | "abort_resource_fetch"
                                | "dispose_computation"
                                | "dispose_scope"
                                | "remove_scope"
                                | "remove_sub"
                                | "suspend"
                                | "deregister"
                                | "retire_caret_geometry"
                                | "unbind_mounted"
                                | "deregister_pump"
                                | "removeObserver_name_object"
                                | "removeObserver_forKeyPath_context"
                                | "clear_appearance_observer_hook"
                                | "unregister_action"
                                | "uninstall"
                                | "setDelegate"
                                | "self_clean"
                                | "teardown"
                                | "disable_live_subscription"
                        )
                    })
                {
                    cancels.insert(type_name(&i.self_ty).expect("named cancellation owner"));
                }
            }
            Item::Mod(m) if !test_only(&m.attrs) => {
                if let Some((_, items)) = &m.content {
                    inspect(items, declarations, cancels);
                }
            }
            _ => {}
        }
    }
}
fn missing(source: &str) -> (BTreeSet<String>, Vec<String>) {
    // A cancelling owner implements `Drop` or holds one of the handles, so a file
    // that names none of them has no owner and need not be parsed.
    if !["Drop"]
        .iter()
        .chain(HANDLES)
        .any(|word| xtask::walk::has_word(source, word))
    {
        return Default::default();
    }
    let parsed = syn::parse_file(source).expect("valid source fixture");
    let mut declarations = BTreeMap::new();
    let mut cancels = BTreeSet::new();
    inspect(&parsed.items, &mut declarations, &mut cancels);
    let missing = cancels
        .iter()
        .filter(|name| !declarations.get(*name).copied().unwrap_or(false))
        .cloned()
        .collect();
    (cancels, missing)
}
fn sweep(dir: &Path, offenders: &mut Vec<String>, roster: &mut Vec<String>) {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    for file in files {
        if file.is_dir() {
            sweep(&file, offenders, roster);
        } else if file.extension().is_some_and(|e| e == "rs") {
            let (owners, missing) = missing(&fs::read_to_string(&file).unwrap());
            for owner in owners {
                roster.push(format!("{}::{owner}", file.display()));
            }
            for owner in missing {
                offenders.push(format!("{}::{owner}", file.display()));
            }
        }
    }
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=cancel/unsubscribe Drop owners and directly delegated cancellation handles carry a diagnostic must_use attribute
#[test]
fn cancel_on_drop_owners_have_a_retention_diagnostic() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut offenders = Vec::new();
    let mut roster = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let dir = entry.unwrap().path().join("src");
        if dir.is_dir() {
            sweep(&dir, &mut offenders, &mut roster);
        }
    }
    assert!(!roster.is_empty(), "empty cancellation sweep");
    assert!(
        offenders.is_empty(),
        "cancel-on-drop types without must_use: {}",
        offenders.join("\n")
    );
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=structural; mechanism=synthetic direct, conditional and delegated cancellations are rejected while a restoration-only Drop is not misclassified
#[test]
fn detector_sees_cancellation_and_delegation_without_comment_false_positives() {
    let source = r#"
        struct Direct; impl Drop for Direct {fn drop(&mut self){self.cancel();}}
        struct Conditional; impl Drop for Conditional {fn drop(&mut self){if self.armed {self.state.request_cancel();}}}
        pub struct Delegated {task: CancelHandle}
        #[must_use="retain this handle; dropping cancels"]
        struct Kept; impl Drop for Kept {fn drop(&mut self){self.cancel();}}
        struct Restore; impl Drop for Restore {fn drop(&mut self){self.advancing=false; /* self.cancel(); */}}
    "#;
    let (owners, offenders) = missing(source);
    assert_eq!(
        owners,
        BTreeSet::from(["Direct", "Conditional", "Delegated", "Kept"].map(str::to_owned))
    );
    assert_eq!(offenders, vec!["Conditional", "Delegated", "Direct"]);
    let repaired = source
        .replace("struct Direct;", "#[must_use=\"retain\"] struct Direct;")
        .replace(
            "struct Conditional;",
            "#[must_use=\"retain\"] struct Conditional;",
        )
        .replace(
            "pub struct Delegated",
            "#[must_use=\"retain\"] pub struct Delegated",
        );
    assert!(missing(&repaired).1.is_empty());
}

#[test]
fn drop_inventory_for_cancellation_review() {
    struct Inventory(Vec<String>);
    impl<'a> Visit<'a> for Inventory {
        fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
            if !test_only(&item.attrs)
                && item
                    .trait_
                    .as_ref()
                    .is_some_and(|(_, p, _)| p.segments.last().unwrap().ident == "Drop")
            {
                let mut calls = Calls::default();
                calls.visit_item_impl(item);
                self.0.push(format!(
                    "{}: {:?}",
                    type_name(&item.self_ty).unwrap_or_default(),
                    calls.0
                ));
            }
            visit::visit_item_impl(self, item);
        }
        fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
            if !test_only(&item.attrs) {
                visit::visit_item_mod(self, item);
            }
        }
    }
    fn scan(dir: &Path, rows: &mut Vec<String>) {
        let mut files: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for p in files {
            if p.is_dir() {
                scan(&p, rows)
            } else if p.extension().is_some_and(|s| s == "rs") {
                let source = fs::read_to_string(&p).unwrap();
                if !xtask::walk::has_word(&source, "Drop") {
                    continue;
                }
                let mut inv = Inventory(Vec::new());
                inv.visit_file(&syn::parse_file(&source).unwrap());
                rows.extend(inv.0.into_iter().map(|s| format!("{}::{s}", p.display())));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut rows = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let dir = entry.unwrap().path().join("src");
        if dir.is_dir() {
            scan(&dir, &mut rows)
        }
    }
    rows.sort();
    assert!(!rows.is_empty());
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/codex-ten-evidence/w599-drop-inventory.txt");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    fs::write(out, rows.join("\n")).unwrap();
}
