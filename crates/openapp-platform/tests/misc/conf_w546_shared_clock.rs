//! w5-46: undo and async semantic time may only come from the shared clock.
use std::path::Path;
use syn::visit::Visit;

fn raw_instants(source: &str) -> Vec<usize> {
    struct Names(std::collections::BTreeSet<String>);
    impl<'ast> Visit<'ast> for Names {
        fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
            fn walk(tree: &syn::UseTree, names: &mut std::collections::BTreeSet<String>) {
                match tree {
                    syn::UseTree::Path(p) => walk(&p.tree, names),
                    syn::UseTree::Group(g) => {
                        for t in &g.items {
                            walk(t, names);
                        }
                    }
                    syn::UseTree::Rename(r) if r.ident == "Instant" => {
                        names.insert(r.rename.to_string());
                    }
                    _ => {}
                }
            }
            walk(&item.tree, &mut self.0);
        }
    }
    struct Calls {
        names: std::collections::BTreeSet<String>,
        lines: Vec<usize>,
    }
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_path(&mut self, expr: &'ast syn::ExprPath) {
            let segments: Vec<_> = expr.path.segments.iter().collect();
            if segments.len() >= 2
                && segments.last().unwrap().ident == "now"
                && self
                    .names
                    .contains(&segments[segments.len() - 2].ident.to_string())
            {
                self.lines
                    .push(segments.last().unwrap().ident.span().start().line);
            }
            syn::visit::visit_expr_path(self, expr);
        }
    }
    let parsed = syn::parse_file(source).expect("clock consumer parses");
    let mut names = Names(["Instant".to_string()].into());
    names.visit_file(&parsed);
    let mut calls = Calls {
        names: names.0,
        lines: Vec::new(),
    };
    calls.visit_file(&parsed);
    calls.lines
}
#[test]
fn semantic_consumers_have_no_raw_instant_reads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut findings = Vec::new();
    for rel in [
        "openapp-text/src/undo_policy.rs",
        "openapp-async/src/timer.rs",
    ] {
        let source = std::fs::read_to_string(root.join(rel)).unwrap();
        for line in raw_instants(&source) {
            findings.push(format!("{rel}:{line}: raw Instant::now"));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-46 one clock]\n{}",
        findings.join("\n")
    );
}
#[test]
fn raw_clock_detector_sees_qualified_alias_and_function_value_reads() {
    assert_eq!(raw_instants("use std::time::Instant as I; fn f() { let a = std::time::Instant::now(); let b=I::now; b(); }"), vec![1,1]);
    assert!(raw_instants(
        "fn f(){ openapp_clock::now(); let s=\"Instant::now()\"; /* Instant::now() */ }"
    )
    .is_empty());
}

#[test]
fn platform_clock_paths_are_only_same_item_reexports() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for rel in [
        "openapp-platform/src/clock.rs",
        "openapp-platform/src/clock_scope.rs",
    ] {
        let source = std::fs::read_to_string(root.join(rel)).unwrap();
        let file = syn::parse_file(&source).unwrap();
        assert!(!file.items.is_empty());
        for item in file.items {
            let syn::Item::Use(item) = item else {
                panic!("{rel}: a second clock implementation is forbidden")
            };
            assert!(
                matches!(item.tree, syn::UseTree::Path(ref p) if p.ident == "openapp_clock"),
                "{rel}: reexport from the shared leaf"
            );
            assert!(matches!(item.vis, syn::Visibility::Public(_)));
        }
    }
    assert_eq!(
        std::any::TypeId::of::<openapp_platform::clock_scope::ClockOwner>(),
        std::any::TypeId::of::<openapp_clock::clock_scope::ClockOwner>()
    );
}

fn selector_gaps(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).unwrap();
    let mut gaps = Vec::new();
    fn returns_clock(output: &syn::ReturnType) -> bool {
        matches!(output, syn::ReturnType::Type(_, ty) if matches!(&**ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Clock" || s.ident == "Self")))
    }
    for item in file.items {
        match item {
            syn::Item::Struct(item) if item.ident == "Clock" => {
                for attr in item.attrs.iter().filter(|a| a.path().is_ident("derive")) {
                    let traits = attr.parse_args_with(syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated).unwrap();
                    if traits
                        .iter()
                        .any(|p| p.segments.last().is_some_and(|s| s.ident == "Default"))
                    {
                        gaps.push("Clock derives Default: a second clock selector".into());
                    }
                }
            }
            syn::Item::Impl(item) if matches!(&*item.self_ty, syn::Type::Path(p) if p.path.is_ident("Clock")) =>
            {
                if item.trait_.as_ref().is_some_and(|(_, p, _)| {
                    p.segments.last().is_some_and(|s| s.ident == "Default")
                }) {
                    gaps.push("Clock implements Default: a second clock selector".into());
                }
                for method in item.items {
                    if let syn::ImplItem::Fn(method) = method {
                        if matches!(method.vis, syn::Visibility::Public(_))
                            && method.sig.ident != "capture"
                            && returns_clock(&method.sig.output)
                        {
                            gaps.push(format!(
                                "Clock::{} is a second clock selector",
                                method.sig.ident
                            ));
                        }
                    }
                }
            }
            syn::Item::Fn(item)
                if matches!(item.vis, syn::Visibility::Public(_))
                    && returns_clock(&item.sig.output) =>
            {
                gaps.push(format!("{} is a free clock selector", item.sig.ident));
            }
            _ => {}
        }
    }
    gaps
}
#[test]
fn capture_is_the_only_public_clock_selector() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let source = std::fs::read_to_string(root.join("openapp-clock/src/lib.rs")).unwrap();
    let gaps = selector_gaps(&source);
    assert!(gaps.is_empty(), "[w5-46 one selector]\n{}", gaps.join("\n"));
}
#[test]
fn the_selector_arm_sees_default_and_renamed_real_factories() {
    let source = "#[derive(Clone, Default)] pub struct Clock; impl Default for Clock { fn default() -> Self { todo!() } } impl Clock { pub fn capture() -> Self { todo!() } pub fn production() -> Self { todo!() } } pub fn real_clock() -> Clock { todo!() }";
    assert_eq!(selector_gaps(source).len(), 4);
    assert!(selector_gaps("#[derive(Clone)] pub struct Clock; impl Clock { pub fn capture() -> Self { todo!() } pub fn now(&self) -> Instant { todo!() } }").is_empty());
}
