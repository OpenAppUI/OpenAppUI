//! Source inventory for the shared suite census. No line-tail truncation.
use std::collections::BTreeSet;
use syn::{punctuated::Punctuated, Meta, Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Truth {
    Yes,
    No,
    FeatureDependent,
}

// Inventory the union of non-test feature worlds, not only this binary's cfg.
fn production_cfg(meta: &Meta) -> Truth {
    match meta {
        Meta::Path(path) if path.is_ident("test") => Truth::No,
        Meta::List(list) if list.path.is_ident("not") => {
            let items = list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .expect("parse cfg(not)");
            assert_eq!(items.len(), 1, "cfg(not) must have one argument");
            match production_cfg(&items[0]) {
                Truth::Yes => Truth::No,
                Truth::No => Truth::Yes,
                Truth::FeatureDependent => Truth::FeatureDependent,
            }
        }
        Meta::List(list) if list.path.is_ident("all") || list.path.is_ident("any") => {
            let args = list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .expect("parse cfg conjunction");
            let values: Vec<_> = args.iter().map(production_cfg).collect();
            if list.path.is_ident("all") {
                if values.contains(&Truth::No) {
                    Truth::No
                } else if values.contains(&Truth::FeatureDependent) {
                    Truth::FeatureDependent
                } else {
                    Truth::Yes
                }
            } else if values.contains(&Truth::Yes) {
                Truth::Yes
            } else if values.contains(&Truth::FeatureDependent) {
                Truth::FeatureDependent
            } else {
                Truth::No
            }
        }
        _ => Truth::FeatureDependent,
    }
}

fn production(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().all(|attr| {
        if !attr.path().is_ident("cfg") {
            return true;
        }
        let meta: Meta = attr.parse_args().expect("parse cfg predicate");
        production_cfg(&meta) != Truth::No
    })
}

/// Exact trait/type identity pairs. Callers reconcile both set differences;
/// fixture variants must not inflate the source identity set.
#[derive(Default, Debug)]
pub struct Inventory {
    pub styleable: BTreeSet<String>,
    pub widget: BTreeSet<String>,
    pub qualified_widgets: BTreeSet<String>,
    pub qualified_styleable: BTreeSet<String>,
    /// Macros mentioning either trait need an explicit expansion adapter. An
    /// unresolved producer is a finding, never an empty contribution.
    pub unresolved_producers: BTreeSet<String>,
}

fn contains_ident(tokens: proc_macro2::TokenStream, wanted: &str) -> bool {
    tokens.into_iter().any(|token| match token {
        proc_macro2::TokenTree::Ident(id) => id == wanted,
        proc_macro2::TokenTree::Group(group) => contains_ident(group.stream(), wanted),
        _ => false,
    })
}

impl Inventory {
    pub fn add_source(&mut self, owner: &str, source: &str) {
        let file = syn::parse_file(source).unwrap_or_else(|e| panic!("{owner}: {e}"));
        self.items(owner, &file.items);
    }

    fn items(&mut self, owner: &str, items: &[syn::Item]) {
        for item in items {
            match item {
                syn::Item::Impl(imp) if production(&imp.attrs) => {
                    let Some((_, path, _)) = &imp.trait_ else {
                        continue;
                    };
                    let Some(trait_name) = path.segments.last() else {
                        continue;
                    };
                    let target = match trait_name.ident.to_string().as_str() {
                        "Styleable" => &mut self.styleable,
                        "Widget" => &mut self.widget,
                        _ => continue,
                    };
                    let syn::Type::Path(ty) = imp.self_ty.as_ref() else {
                        panic!("{owner}: census requires a named implementing type");
                    };
                    let name = ty
                        .path
                        .segments
                        .last()
                        .expect("implementing type")
                        .ident
                        .to_string();
                    // A FRONT hands every arena insert another widget (its
                    // `Widget::handed_over` boxes that widget, not `self` — the
                    // chart heat's `TypedChart` hands over its `Chart`): it is
                    // never mounted, so its identity is the widget it hands
                    // over, which has its own `impl Widget`.
                    if trait_name.ident == "Widget" && imp.items.iter().any(|item|
                        matches!(item, syn::ImplItem::Fn(f) if f.sig.ident == "handed_over")) {
                        continue;
                    }
                    if trait_name.ident == "Styleable" {
                        let qualified = if owner.is_empty() {
                            name.clone()
                        } else {
                            format!("{owner}::{name}")
                        };
                        if let Some(other) = self.qualified_styleable.iter().find(|other| {
                            *other != &qualified && other.rsplit("::").next() == Some(name.as_str())
                        }) {
                            panic!("ambiguous Styleable fixture identity {name}: {other} and {qualified}; qualified fixture adapters are required before enrollment");
                        }
                        self.qualified_styleable.insert(qualified);
                    }
                    target.insert(name.clone());
                    if trait_name.ident == "Widget" {
                        self.qualified_widgets.insert(if owner.is_empty() {
                            name
                        } else {
                            format!("{owner}::{name}")
                        });
                    }
                }
                syn::Item::Mod(module) if production(&module.attrs) => {
                    if let Some((_, body)) = &module.content {
                        let nested = if owner.is_empty() {
                            module.ident.to_string()
                        } else {
                            format!("{owner}::{}", module.ident)
                        };
                        self.items(&nested, body);
                    }
                }
                syn::Item::Macro(mac) if production(&mac.attrs) => {
                    // The standard macro declares storage, not implementing
                    // types. Validate its actual static-item grammar; a token
                    // mentioning Widget in Box<dyn Widget> is not an impl.
                    let storage = mac
                        .mac
                        .path
                        .segments
                        .last()
                        .is_some_and(|s| s.ident == "thread_local")
                        && syn::parse2::<syn::File>(mac.mac.tokens.clone()).is_ok_and(|file| {
                            !file.items.is_empty()
                                && file
                                    .items
                                    .iter()
                                    .all(|item| matches!(item, syn::Item::Static(_)))
                        });
                    if storage {
                        continue;
                    }
                    if contains_ident(mac.mac.tokens.clone(), "Styleable")
                        || contains_ident(mac.mac.tokens.clone(), "Widget")
                    {
                        let name =
                            mac.ident
                                .as_ref()
                                .map(ToString::to_string)
                                .unwrap_or_else(|| {
                                    mac.mac.path.segments.last().unwrap().ident.to_string()
                                });
                        self.unresolved_producers.insert(format!("{owner}::{name}"));
                    }
                }
                _ => {}
            }
        }
    }
}

/// Reconciliation preserves exact names in both directions and rejects a
/// vacuous universe. Adapters reconcile their observed identities too.
pub fn reconcile(source: &BTreeSet<String>, represented: &BTreeSet<String>) -> Vec<String> {
    let mut errors = Vec::new();
    if source.is_empty() {
        errors.push("source census is empty".into());
    }
    if represented.is_empty() {
        errors.push("fixture census is empty".into());
    }
    errors.extend(
        source
            .difference(represented)
            .map(|name| format!("missing fixture: {name}")),
    );
    errors.extend(
        represented
            .difference(source)
            .map(|name| format!("stale fixture: {name}")),
    );
    errors
}

/// A crate-root module graph. Reads only declared, non-test modules; a stray
/// `.rs` file is not production. Feature-gated declarations remain in the union.
#[derive(Default, Debug)]
pub struct CrateGraph {
    pub inventory: Inventory,
    pub exports: BTreeSet<String>,
    pub export_targets: std::collections::BTreeMap<String, String>,
    pub files: BTreeSet<std::path::PathBuf>,
    modules: std::collections::BTreeMap<String, ModuleSurface>,
}

#[derive(Default, Debug)]
struct ModuleSurface {
    public_names: BTreeSet<String>,
    public_modules: BTreeSet<String>,
    uses: Vec<(Vec<String>, String)>,
    globs: Vec<Vec<String>>,
    private_uses: Vec<(Vec<String>, String)>,
    private_globs: Vec<Vec<String>>,
    declared_types: BTreeSet<String>,
}

fn use_leaves(tree: &syn::UseTree, prefix: Vec<String>, out: &mut ModuleSurface) {
    match tree {
        syn::UseTree::Path(path) => {
            let mut prefix = prefix;
            prefix.push(path.ident.to_string());
            use_leaves(&path.tree, prefix, out);
        }
        syn::UseTree::Name(name) => {
            let mut path = prefix;
            path.push(name.ident.to_string());
            out.uses.push((path, name.ident.to_string()));
        }
        syn::UseTree::Rename(rename) => {
            let mut path = prefix;
            path.push(rename.ident.to_string());
            out.uses.push((path, rename.rename.to_string()));
        }
        syn::UseTree::Group(group) => {
            for item in &group.items {
                use_leaves(item, prefix.clone(), out);
            }
        }
        syn::UseTree::Glob(_) => out.globs.push(prefix),
    }
}

fn absolute_path(module: &str, path: &[String]) -> String {
    let mut parts: Vec<String> = module
        .split("::")
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let mut path = path.iter().peekable();
    if path.peek().is_some_and(|s| s.as_str() == "crate") {
        parts.clear();
        path.next();
    } else if path.peek().is_some_and(|s| s.as_str() == "self") {
        path.next();
    }
    while path.peek().is_some_and(|s| s.as_str() == "super") {
        parts.pop();
        path.next();
    }
    parts.extend(path.cloned());
    parts.join("::")
}

impl CrateGraph {
    pub fn read(root: &std::path::Path) -> Self {
        let mut graph = Self::default();
        graph.file(root, "", root.parent().expect("crate src directory"));
        graph.resolve_exports();
        graph.resolve_implementation_owners();
        graph
    }

    fn file(&mut self, path: &std::path::Path, module: &str, child_dir: &std::path::Path) {
        let canonical = path
            .canonicalize()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            self.files.insert(canonical),
            "module source read twice: {}",
            path.display()
        );
        let source =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        // Every roster test reads the whole crate here, and only its items.
        let lexed = xtask::walk::lex(&source).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let parsed = syn::parse_file(&xtask::outline::without_function_bodies(&lexed))
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        self.items(&parsed.items, module, path.parent().unwrap(), child_dir);
    }

    fn items(
        &mut self,
        items: &[syn::Item],
        module: &str,
        file_dir: &std::path::Path,
        child_dir: &std::path::Path,
    ) {
        let mut surface = ModuleSurface::default();
        for item in items {
            let attrs = match item {
                syn::Item::Mod(i) => &i.attrs,
                syn::Item::Impl(i) => &i.attrs,
                syn::Item::Struct(i) => &i.attrs,
                syn::Item::Enum(i) => &i.attrs,
                syn::Item::Type(i) => &i.attrs,
                syn::Item::Fn(i) => &i.attrs,
                syn::Item::Use(i) => &i.attrs,
                syn::Item::Macro(i) => &i.attrs,
                syn::Item::Trait(i) => &i.attrs,
                syn::Item::Const(i) => &i.attrs,
                syn::Item::Static(i) => &i.attrs,
                syn::Item::Union(i) => &i.attrs,
                _ => continue,
            };
            if !production(attrs) {
                continue;
            }
            for attr in attrs.iter().filter(|a| a.path().is_ident("cfg_attr")) {
                // Conditional lint/derive attributes do not affect population.
                let args = attr
                    .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                    .expect("parse cfg_attr");
                assert!(
                    !args
                        .iter()
                        .skip(1)
                        .any(|m| m.path().is_ident("cfg") || m.path().is_ident("path")),
                    "{module}: conditional module/population cfg_attr requires an explicit adapter"
                );
            }
            match item {
                syn::Item::Struct(i) => {
                    surface.declared_types.insert(i.ident.to_string());
                }
                syn::Item::Enum(i) => {
                    surface.declared_types.insert(i.ident.to_string());
                }
                syn::Item::Type(i) => {
                    surface.declared_types.insert(i.ident.to_string());
                }
                syn::Item::Union(i) => {
                    surface.declared_types.insert(i.ident.to_string());
                }
                _ => {}
            }
            match item {
                syn::Item::Mod(decl) => {
                    let name = decl.ident.to_string();
                    let full = if module.is_empty() {
                        name.clone()
                    } else {
                        format!("{module}::{name}")
                    };
                    if matches!(decl.vis, syn::Visibility::Public(_)) {
                        surface.public_modules.insert(name.clone());
                    }
                    if let Some((_, body)) = &decl.content {
                        self.items(body, &full, file_dir, &child_dir.join(&name));
                    } else {
                        let explicit =
                            decl.attrs
                                .iter()
                                .find(|a| a.path().is_ident("path"))
                                .map(|a| {
                                    let syn::Meta::NameValue(value) = &a.meta else {
                                        panic!("path attribute shape")
                                    };
                                    let syn::Expr::Lit(value) = &value.value else {
                                        panic!("path literal")
                                    };
                                    let syn::Lit::Str(value) = &value.lit else {
                                        panic!("path string")
                                    };
                                    value.value()
                                });
                        let path = if let Some(explicit) = explicit {
                            file_dir.join(explicit)
                        } else {
                            let flat = child_dir.join(format!("{name}.rs"));
                            let nested = child_dir.join(&name).join("mod.rs");
                            assert_ne!(
                                flat.exists(),
                                nested.exists(),
                                "{full}: missing or ambiguous module"
                            );
                            if flat.exists() {
                                flat
                            } else {
                                nested
                            }
                        };
                        let next = if path.file_name().is_some_and(|n| n == "mod.rs") {
                            path.parent().unwrap().to_owned()
                        } else {
                            path.with_extension("")
                        };
                        self.file(&path, &full, &next);
                    }
                }
                syn::Item::Use(i) => {
                    if matches!(i.vis, syn::Visibility::Public(_)) {
                        use_leaves(&i.tree, Vec::new(), &mut surface);
                    } else {
                        let mut bindings = ModuleSurface::default();
                        use_leaves(&i.tree, Vec::new(), &mut bindings);
                        surface.private_uses.extend(bindings.uses);
                        surface.private_globs.extend(bindings.globs);
                    }
                }
                syn::Item::Struct(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.ident.to_string());
                }
                syn::Item::Enum(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.ident.to_string());
                }
                syn::Item::Type(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.ident.to_string());
                }
                syn::Item::Fn(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.sig.ident.to_string());
                }
                syn::Item::Trait(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.ident.to_string());
                }
                syn::Item::Const(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.ident.to_string());
                }
                syn::Item::Static(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.ident.to_string());
                }
                syn::Item::Union(i) if matches!(i.vis, syn::Visibility::Public(_)) => {
                    surface.public_names.insert(i.ident.to_string());
                }
                syn::Item::Impl(_) | syn::Item::Macro(_) => {
                    self.inventory.items(module, std::slice::from_ref(item))
                }
                _ => {}
            }
        }
        assert!(
            self.modules.insert(module.into(), surface).is_none(),
            "duplicate module {module}"
        );
    }

    fn resolve_exports(&mut self) {
        // Export spellings are not identities. Resolve private-module reexports,
        // aliases and local globs to their original declaration paths.
        type Names = std::collections::BTreeMap<String, String>;
        let mut names: std::collections::BTreeMap<String, Names> = self
            .modules
            .iter()
            .map(|(module, surface)| {
                (
                    module.clone(),
                    surface
                        .public_names
                        .iter()
                        .map(|name| {
                            let target = if module.is_empty() {
                                name.clone()
                            } else {
                                format!("{module}::{name}")
                            };
                            (name.clone(), target)
                        })
                        .collect(),
                )
            })
            .collect();
        loop {
            let before = names.clone();
            for (module, surface) in &self.modules {
                let out = names.get_mut(module).unwrap();
                for (path, alias) in &surface.uses {
                    let target = absolute_path(module, path);
                    let (parent, name) = target.rsplit_once("::").unwrap_or(("", &target));
                    if let Some(resolved) = before.get(parent).and_then(|items| items.get(name)) {
                        out.insert(alias.clone(), resolved.clone());
                    } else if self.modules.contains_key(&target) {
                        out.insert(alias.clone(), target);
                    } else if !self.modules.contains_key(parent) {
                        // External reexports stay attributed to their owner;
                        // a local homonym cannot claim their implementation.
                        out.insert(alias.clone(), format!("external::{target}"));
                    }
                }
                for path in &surface.globs {
                    let target = absolute_path(module, path);
                    let imported = before
                        .get(&target)
                        .unwrap_or_else(|| panic!("{module}: unresolved public glob {target}"));
                    out.extend(
                        imported
                            .iter()
                            .map(|(name, target)| (name.clone(), target.clone())),
                    );
                }
            }
            if before == names {
                break;
            }
        }
        for (module, surface) in &self.modules {
            for (_, alias) in &surface.uses {
                assert!(
                    names[module].contains_key(alias),
                    "{module}: unresolved local reexport {alias}"
                );
            }
        }
        fn expose(
            module: &str,
            prefix: &str,
            modules: &std::collections::BTreeMap<String, ModuleSurface>,
            names: &std::collections::BTreeMap<String, Names>,
            out: &mut Names,
            ancestors: &mut BTreeSet<String>,
        ) {
            assert!(
                ancestors.insert(module.into()),
                "cyclic public module export at {module}"
            );
            for (name, target) in &names[module] {
                out.insert(format!("{prefix}{name}"), target.clone());
                if modules.contains_key(target) {
                    expose(
                        target,
                        &format!("{prefix}{name}::"),
                        modules,
                        names,
                        out,
                        ancestors,
                    );
                }
            }
            for child in &modules[module].public_modules {
                let next = if module.is_empty() {
                    child.clone()
                } else {
                    format!("{module}::{child}")
                };
                expose(
                    &next,
                    &format!("{prefix}{child}::"),
                    modules,
                    names,
                    out,
                    ancestors,
                );
            }
            ancestors.remove(module);
        }
        expose(
            "",
            "",
            &self.modules,
            &names,
            &mut self.export_targets,
            &mut BTreeSet::new(),
        );
        self.exports = self.export_targets.keys().cloned().collect();
    }

    // An impl may live in a private child of its type's declaring module.
    // Resolve its lexical imports, preserving local shadowing and refusing
    // ambiguous globs instead of attributing a private homonym to a public type.
    fn implementation_type(
        &self,
        module: &str,
        name: &str,
        visiting: &mut BTreeSet<String>,
    ) -> Option<String> {
        let key = format!("{module}::{name}");
        if !visiting.insert(key.clone()) {
            return None;
        }
        let result = self.modules.get(module).and_then(|surface| {
            if surface.declared_types.contains(name) {
                return Some(if module.is_empty() {
                    name.into()
                } else {
                    format!("{module}::{name}")
                });
            }
            let explicit: Vec<_> = surface
                .uses
                .iter()
                .chain(&surface.private_uses)
                .filter(|(_, alias)| alias == name)
                .collect();
            if !explicit.is_empty() {
                let targets: BTreeSet<_> = explicit
                    .into_iter()
                    .filter_map(|(path, _)| {
                        let target = absolute_path(module, path);
                        let (owner, local) = target.rsplit_once("::").unwrap_or(("", &target));
                        self.implementation_type(owner, local, visiting)
                    })
                    .collect();
                assert!(
                    targets.len() <= 1,
                    "ambiguous implementing type {key}: {targets:?}"
                );
                return targets.into_iter().next();
            }
            let targets: BTreeSet<_> = surface
                .globs
                .iter()
                .chain(&surface.private_globs)
                .filter_map(|path| {
                    self.implementation_type(&absolute_path(module, path), name, visiting)
                })
                .collect();
            assert!(
                targets.len() <= 1,
                "ambiguous implementing type {key}: {targets:?}"
            );
            targets.into_iter().next()
        });
        visiting.remove(&key);
        result
    }

    fn resolve_implementation_owners(&mut self) {
        let resolve = |qualified: &String| {
            let (module, name) = qualified.rsplit_once("::").unwrap_or(("", qualified));
            self.implementation_type(module, name, &mut BTreeSet::new())
                .unwrap_or_else(|| qualified.clone())
        };
        let widgets = self
            .inventory
            .qualified_widgets
            .iter()
            .map(resolve)
            .collect();
        let styleable = self
            .inventory
            .qualified_styleable
            .iter()
            .map(resolve)
            .collect();
        self.inventory.qualified_widgets = widgets;
        self.inventory.qualified_styleable = styleable;
    }

    pub fn public_widget_identities(&self) -> BTreeSet<String> {
        // `__private` is the workspace support boundary, not an app-facing
        // widget export. Filter export paths, keeping public aliases of types
        // implemented inside that boundary in the fixture population.
        let exported: BTreeSet<_> = self
            .export_targets
            .iter()
            .filter(|(path, _)| !path.split("::").any(|segment| segment == "__private"))
            .map(|(_, target)| target.clone())
            .collect();
        self.inventory
            .qualified_widgets
            .intersection(&exported)
            .cloned()
            .collect()
    }
}

/// Inventory each mandated source owner even when a feature is disabled in the
/// current build. Keeping owner-qualified identities prevents homonym collapse.
pub fn owner_inventory(
    crates_dir: &std::path::Path,
) -> std::collections::BTreeMap<String, CrateGraph> {
    [
        "openapp-widget",
        "openapp-widgets",
        "openapp-devtools",
        "openapp-widgets-testkit",
    ]
    .into_iter()
    .map(|owner| {
        let graph = CrateGraph::read(&crates_dir.join(owner).join("src/lib.rs"));
        assert!(
            graph.inventory.unresolved_producers.is_empty(),
            "{owner}: unresolved census producers: {:?}",
            graph.inventory.unresolved_producers
        );
        (owner.to_owned(), graph)
    })
    .collect()
}

/// Resolve fixture identities without ever discarding source qualification.
/// A short mounted spelling is accepted only when the source makes it unique;
/// homonyms require explicit qualified fixture identities.
pub fn reconcile_widget_identities(
    source: &BTreeSet<String>,
    represented: &BTreeSet<String>,
) -> Vec<String> {
    let mut resolved = BTreeSet::new();
    let mut errors = Vec::new();
    for name in represented {
        if source.contains(name) {
            resolved.insert(name.clone());
            continue;
        }
        let candidates: Vec<_> = source
            .iter()
            .filter(|identity| identity.rsplit("::").next() == Some(name.as_str()))
            .collect();
        match candidates.as_slice(){
            [only]=>{resolved.insert((*only).clone());},
            []=>{resolved.insert(name.clone());},
            _=>errors.push(format!("ambiguous fixture identity {name}: use a qualified source identity from {candidates:?}")),
        }
    }
    errors.extend(reconcile(source, &resolved));
    errors
}
