//! U4-5: one public policy capability, including trait methods and handles.
#![forbid(unsafe_code)]
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use syn::visit::Visit;

const METHODS: [&str; 3] = ["context_menu", "no_context_menu", "context_menu_activated"];
const RETIRED: [&str; 2] = ["ContextMenu", "ContextMenuRow"];
const INTERNAL: [&str; 5] = [
    "ContextMenuSource",
    "ContextMenuCtx",
    "ContextMenuEntry",
    "DefaultTextContextMenu",
    "ContextMenuWidget",
];

fn files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).expect("source directory") {
            let p = entry.expect("source entry").path();
            if p.is_dir() {
                pending.push(p);
            } else if p.extension().is_some_and(|e| e == "rs") {
                files.push(p);
            }
        }
    }
    files.sort();
    files
}
fn named(ty: &syn::Type, name: &str) -> bool {
    matches!(ty, syn::Type::Path(path) if path.path.segments.last().is_some_and(|segment| segment.ident == name))
}
fn policy(sig: &syn::Signature) -> bool {
    let Some(syn::FnArg::Typed(input)) = sig.inputs.iter().nth(1) else {
        return false;
    };
    let syn::Type::ImplTrait(input) = input.ty.as_ref() else {
        return false;
    };
    input.bounds.iter().any(|bound| {
        let syn::TypeParamBound::Trait(bound) = bound else { return false; };
        let Some(segment) = bound.path.segments.last() else { return false; };
        let syn::PathArguments::Parenthesized(args) = &segment.arguments else { return false; };
        segment.ident == "Fn" && args.inputs.len() == 2
            && args.inputs.first().is_some_and(|ty| matches!(ty, syn::Type::Reference(r) if named(&r.elem, "MenuRequest")))
            && args.inputs.last().is_some_and(|ty| named(ty, "MenuDefaults"))
            && matches!(&args.output, syn::ReturnType::Type(_, ty) if matches!(ty.as_ref(), syn::Type::Path(path)
                if path.path.segments.last().is_some_and(|s| s.ident == "Option" && matches!(&s.arguments,
                    syn::PathArguments::AngleBracketed(args) if args.args.first().is_some_and(|arg|
                        matches!(arg, syn::GenericArgument::Type(t) if named(t, "Menu")))))))
    })
}
#[derive(Default)]
struct Census {
    methods: BTreeMap<String, Vec<(usize, bool)>>,
    public_old: Vec<String>,
    exported_old: Vec<String>,
}
impl Census {
    fn method(&mut self, sig: &syn::Signature) {
        let name = sig.ident.to_string();
        if METHODS.contains(&name.as_str()) {
            self.methods
                .entry(name)
                .or_default()
                .push((sig.ident.span().start().line, policy(sig)));
        }
    }
    fn old_type(&mut self, ident: &syn::Ident, visibility: &syn::Visibility) {
        let name = ident.to_string();
        if matches!(visibility, syn::Visibility::Public(_))
            && (RETIRED.contains(&name.as_str()) || INTERNAL.contains(&name.as_str()))
        {
            self.public_old.push(format!(
                "{}:{} remains public",
                name,
                ident.span().start().line
            ));
        }
    }
    fn export(&mut self, tree: &syn::UseTree) {
        match tree {
            syn::UseTree::Path(path) => self.export(&path.tree),
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.export(tree);
                }
            }
            syn::UseTree::Name(name) => self.export_name(&name.ident),
            syn::UseTree::Rename(rename) => self.export_name(&rename.ident),
            syn::UseTree::Glob(_) => {}
        }
    }
    fn export_name(&mut self, ident: &syn::Ident) {
        let name = ident.to_string();
        if RETIRED.contains(&name.as_str()) || INTERNAL.contains(&name.as_str()) {
            self.exported_old.push(format!(
                "{}:{} remains exported",
                name,
                ident.span().start().line
            ));
        }
    }
}
impl<'a> Visit<'a> for Census {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if item.ident != "tests" {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_item_trait(&mut self, item: &'a syn::ItemTrait) {
        self.old_type(&item.ident, &item.vis);
        if matches!(item.vis, syn::Visibility::Public(_)) {
            for member in &item.items {
                if let syn::TraitItem::Fn(method) = member {
                    self.method(&method.sig);
                }
            }
        }
        syn::visit::visit_item_trait(self, item);
    }
    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        if matches!(item.vis, syn::Visibility::Public(_)) {
            self.method(&item.sig);
        }
        syn::visit::visit_impl_item_fn(self, item);
    }
    fn visit_item_struct(&mut self, item: &'a syn::ItemStruct) {
        self.old_type(&item.ident, &item.vis);
        syn::visit::visit_item_struct(self, item);
    }
    fn visit_item_enum(&mut self, item: &'a syn::ItemEnum) {
        self.old_type(&item.ident, &item.vis);
        syn::visit::visit_item_enum(self, item);
    }
    fn visit_item_use(&mut self, item: &'a syn::ItemUse) {
        if matches!(item.vis, syn::Visibility::Public(_)) {
            self.export(&item.tree);
        }
        syn::visit::visit_item_use(self, item);
    }
}
fn census(text: &str) -> Census {
    let mut census = Census::default();
    census.visit_file(&syn::parse_file(text).expect("valid source"));
    census
}

// SEAM-TEST-TAXONOMY: cell=U4-5 × L5; kind=conformance; mechanism=AST census finds public trait methods as well as inherent methods; exactly one shared declaration for policy, opt-out and activation, including editor handle copies
#[test]
fn u45_the_public_context_menu_capability_is_declared_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut methods: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut wrong_policy = Vec::new();
    for p in files(&root) {
        for (name, sites) in census(&std::fs::read_to_string(&p).unwrap()).methods {
            for (line, valid) in sites {
                let site = format!("{}:{line}", p.strip_prefix(&root).unwrap().display());
                if name == "context_menu" && !valid {
                    wrong_policy.push(site.clone());
                }
                methods.entry(name.clone()).or_default().push(site);
            }
        }
    }
    let mut errors = Vec::new();
    for name in METHODS {
        let sites = methods.get(name).cloned().unwrap_or_default();
        if sites.len() != 1 {
            errors.push(format!(
                "{name}: {} declarations, want one shared capability: {}",
                sites.len(),
                sites.join(", ")
            ));
        }
    }
    if !wrong_policy.is_empty() {
        errors.push(format!(
            "non-policy context_menu: {}",
            wrong_policy.join(", ")
        ));
    }
    assert!(
        errors.is_empty(),
        "[U4-5] public context-menu split:\n{}",
        errors.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=U4-5 × L5; kind=conformance; mechanism=legacy row builders and source helpers must be removed/demoted, not left public or re-exported in widgets or the umbrella
#[test]
fn u45_legacy_construction_and_source_types_are_not_public() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut errors = Vec::new();
    for p in files(&root)
        .into_iter()
        .chain([root.join("../../openapp/src/lib.rs")])
    {
        let c = census(&std::fs::read_to_string(&p).unwrap());
        errors.extend(
            c.public_old
                .into_iter()
                .chain(c.exported_old)
                .map(|e| format!("{}: {e}", p.display())),
        );
    }
    assert!(
        errors.is_empty(),
        "[U4-5] legacy public context-menu doors:\n{}",
        errors.join("\n")
    );
}

#[test]
fn u45_census_sees_trait_doors_and_ignores_comments_and_tests() {
    let c = census("// pub fn context_menu(self) {}\npub trait Cap { fn context_menu(self, policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu>) -> Self; }\n#[cfg(test)] mod tests { pub struct ContextMenu; }");
    assert_eq!(c.methods["context_menu"], vec![(2, true)]);
    assert!(c.public_old.is_empty());
    let c = census("pub struct ContextMenu; pub use old::ContextMenuSource; impl Host { pub fn no_context_menu(self) -> Self { self } }");
    assert_eq!(c.public_old.len(), 1);
    assert_eq!(c.exported_old.len(), 1);
    assert_eq!(c.methods["no_context_menu"].len(), 1);
}
