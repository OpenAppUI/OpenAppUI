//! w5-114: resolve documented claims against their actual owning type.
use super::{collect_rs_files, DocFn, WIDGET_CRATE_SRC_DIRS};
use quote::ToTokens;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use syn::{FnArg, GenericParam, Item, PathArguments, Signature, Type, TypeParamBound};
#[derive(Clone)]
struct Method {
    sig: Signature,
    path: String,
    module: String,
}
#[derive(Default)]
pub(super) struct Index {
    methods: BTreeMap<String, Vec<Method>>,
    traits: BTreeMap<String, Vec<Method>>,
    adopters: BTreeMap<String, BTreeSet<String>>,
    free: BTreeMap<String, Vec<Method>>,
    links: BTreeMap<String, String>,
    exports: BTreeSet<String>,
    definitions: BTreeSet<String>,
    blankets: Vec<(String, Vec<String>)>,
    /// RDA-0: a module's glob imports (`use super::*;`), resolved once every
    /// file is indexed.
    globs: BTreeMap<String, Vec<String>>,
    local_types: BTreeSet<String>,
    module_children: BTreeMap<String, BTreeSet<String>>,
    roots: BTreeSet<String>,
}
fn type_name(ty: &Type) -> Option<String> {
    if let Type::Path(p) = ty {
        p.path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}
fn type_path(ty: &Type) -> Option<String> {
    if let Type::Path(p) = ty {
        Some(
            p.path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::"),
        )
    } else {
        None
    }
}
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") && a.meta.to_token_stream().to_string() == "cfg (test)")
}
fn module_path(path: &str) -> String {
    let (file, inner) = path.split_once("::").unwrap_or((path, ""));
    let parts: Vec<_> = file.split('/').collect();
    let mut result = parts[1].replace('-', "_");
    for part in &parts[3..] {
        let name = part.trim_end_matches(".rs");
        if name != "lib" && name != "mod" {
            result.push_str("::");
            result.push_str(name);
        }
    }
    if !inner.is_empty() {
        result.push_str("::");
        result.push_str(inner);
    }
    result
}
fn relative_path(module: &str, path: &str) -> String {
    let first = path.split("::").next().unwrap();
    if first == "crate" {
        return path.replacen("crate", module.split("::").next().unwrap(), 1);
    }
    if first == "self" {
        return path.replacen("self", module, 1);
    }
    if first == "super" {
        return relative_path(
            module.rsplit_once("::").map_or(module, |(head, _)| head),
            path.strip_prefix("super::").unwrap_or(""),
        );
    }
    if first.starts_with("openapp") || ["std", "core", "alloc"].contains(&first) {
        path.into()
    } else {
        format!("{module}::{path}")
    }
}
fn use_names(tree: &syn::UseTree, prefix: &str, out: &mut Vec<(String, String)>) {
    match tree {
        syn::UseTree::Path(p) => use_names(&p.tree, &format!("{prefix}{}::", p.ident), out),
        syn::UseTree::Name(n) => {
            let target = format!("{prefix}{}", n.ident);
            out.push((n.ident.to_string(), target));
        }
        syn::UseTree::Rename(n) => out.push((n.rename.to_string(), format!("{prefix}{}", n.ident))),
        syn::UseTree::Group(g) => {
            for child in &g.items {
                use_names(child, prefix, out);
            }
        }
        syn::UseTree::Glob(_) => {} // globs: see `use_globs`
    }
}
/// The modules a `use` tree glob-imports (`use super::*;` → `super`).
fn use_globs(tree: &syn::UseTree, prefix: &str, out: &mut Vec<String>) {
    match tree {
        syn::UseTree::Path(p) => use_globs(&p.tree, &format!("{prefix}{}::", p.ident), out),
        syn::UseTree::Group(g) => {
            for child in &g.items {
                use_globs(child, prefix, out);
            }
        }
        syn::UseTree::Glob(_) => out.push(prefix.trim_end_matches("::").to_owned()),
        _ => {}
    }
}
impl Index {
    pub(super) fn collect(root: &Path) -> std::io::Result<Self> {
        let mut out = Self::default();
        for dir in WIDGET_CRATE_SRC_DIRS
            .iter()
            .copied()
            .chain(["crates/openapp-layout/src", "crates/openapp/src"])
        {
            out.roots.insert(module_path(&format!("{dir}/lib.rs")));
            let mut files = Vec::new();
            collect_rs_files(&root.join(dir), &mut files)?;
            for file in files {
                let relative = file
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if relative
                    .split('/')
                    .any(|part| part == "tests" || part == "test_support")
                    || relative.ends_with("_tests.rs")
                {
                    continue;
                }
                let ast = syn::parse_file(&std::fs::read_to_string(file)?).map_err(|e| {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{relative}: {e}"))
                })?;
                out.items(&ast.items, &relative);
            }
        }
        // Only declared descendant modules may borrow an ancestor's imports.
        // Keep private shadowing and ambiguous imports visible to the auditor.
        let mut reachable = out.roots.clone();
        loop {
            let before = reachable.len();
            for (parent, children) in &out.module_children {
                if reachable.contains(parent) {
                    reachable.extend(children.iter().cloned());
                }
            }
            if reachable.len() == before {
                break;
            }
        }
        let globs = std::mem::take(&mut out.globs);
        let mut inherited: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (module, targets) in &globs {
            for glob in targets {
                if !reachable.contains(module) || !module.starts_with(&format!("{glob}::")) {
                    continue;
                }
                let prefix = format!("{glob}::");
                let names: BTreeSet<String> = out
                    .local_types
                    .iter()
                    .chain(out.links.keys())
                    .chain(out.free.keys())
                    .filter_map(|k| k.strip_prefix(&prefix))
                    .filter(|n| !n.contains("::"))
                    .map(str::to_owned)
                    .collect();
                for name in names {
                    let key = format!("{module}::{name}");
                    if !out.links.contains_key(&key) && !out.local_types.contains(&key) {
                        inherited
                            .entry(key)
                            .or_default()
                            .insert(out.follow(&format!("{glob}::{name}")));
                    }
                }
            }
        }
        for (key, targets) in inherited {
            if targets.len() == 1 {
                out.links.insert(key, targets.into_iter().next().unwrap());
            }
        }
        // Re-export links can be declared after the impls. Canonicalise the
        // index only once all declarations and imports have been collected.
        let methods = std::mem::take(&mut out.methods);
        for (key, values) in methods {
            let (owner, name) = key.rsplit_once("::").unwrap();
            out.methods
                .entry(format!("{}::{name}", out.follow(owner)))
                .or_default()
                .extend(values);
        }
        let adopters = std::mem::take(&mut out.adopters);
        for (key, values) in adopters {
            let traits = values
                .into_iter()
                .map(|t| out.follow(&t))
                .collect::<Vec<_>>();
            out.adopters
                .entry(out.follow(&key))
                .or_default()
                .extend(traits);
        }
        loop {
            let mut additions = Vec::new();
            for (trait_name, bounds) in &out.blankets {
                let trait_name = out.follow(trait_name);
                let bounds: Vec<_> = bounds.iter().map(|b| out.follow(b)).collect();
                for (owner, traits) in &out.adopters {
                    if !traits.contains(&trait_name) && bounds.iter().all(|b| traits.contains(b)) {
                        additions.push((owner.clone(), trait_name.clone()));
                    }
                }
            }
            if additions.is_empty() {
                break;
            }
            for (owner, trait_name) in additions {
                out.adopters.entry(owner).or_default().insert(trait_name);
            }
        }
        Ok(out)
    }
    fn follow(&self, path: &str) -> String {
        let mut key = path.to_owned();
        let mut seen = BTreeSet::new();
        while let Some(next) = self.links.get(&key) {
            if !seen.insert(key.clone()) {
                break;
            }
            key = next.clone();
        }
        key
    }
    fn symbol(&self, module: &str, path: &str) -> String {
        let mut parts = path.splitn(2, "::");
        let first = parts.next().unwrap();
        let prefix = format!("{module}::{first}");
        if let Some(alias) = self.links.get(&prefix) {
            return self.follow(&format!(
                "{}{}",
                alias,
                parts
                    .next()
                    .map_or(String::new(), |tail| format!("::{tail}"))
            ));
        }
        self.follow(&relative_path(module, path))
    }
    fn document_symbol(&self, path: &str) -> Result<String, String> {
        if path.contains("::") {
            return Ok(self.follow(path));
        }
        let umbrella = self.follow(&format!("openapp::{path}"));
        if self.definitions.contains(&umbrella) || self.free.contains_key(&umbrella) {
            return Ok(umbrella);
        }
        let candidates: BTreeSet<_> = self
            .exports
            .iter()
            .filter(|p| p.ends_with(&format!("::{path}")))
            .map(|p| self.follow(p))
            .filter(|p| self.definitions.contains(p) || self.free.contains_key(p))
            .collect();
        match candidates.len() {
            1 => Ok(candidates.into_iter().next().unwrap()),
            0 => Err(format!("no public export for {path}")),
            _ => Err(format!(
                "ambiguous public export for {path}: {candidates:?}"
            )),
        }
    }
    fn items(&mut self, items: &[Item], path: &str) {
        let module = module_path(path);
        for item in items {
            let name = match item {
                Item::Struct(t) if !test_only(&t.attrs) => Some(&t.ident),
                Item::Enum(t) if !test_only(&t.attrs) => Some(&t.ident),
                Item::Trait(t) if !test_only(&t.attrs) => Some(&t.ident),
                Item::Type(t) if !test_only(&t.attrs) => Some(&t.ident),
                Item::Union(t) if !test_only(&t.attrs) => Some(&t.ident),
                Item::Mod(t) if !test_only(&t.attrs) && t.ident != "tests" => Some(&t.ident),
                _ => None,
            };
            if let Some(name) = name {
                self.local_types.insert(format!("{module}::{name}"));
            }
        }
        for item in items {
            if let Item::Use(u) = item {
                if !test_only(&u.attrs) {
                    let mut names = Vec::new();
                    use_names(&u.tree, "", &mut names);
                    for (name, target) in names {
                        if name == "_" {
                            continue;
                        }
                        let key = format!("{module}::{name}");
                        self.links
                            .insert(key.clone(), relative_path(&module, &target));
                        if matches!(u.vis, syn::Visibility::Public(_)) {
                            self.exports.insert(key);
                        }
                    }
                    let mut globs = Vec::new();
                    use_globs(&u.tree, "", &mut globs);
                    for glob in globs {
                        let target = if glob == "super" {
                            module
                                .rsplit_once("::")
                                .map_or(module.clone(), |(head, _)| head.to_owned())
                        } else {
                            relative_path(&module, &glob)
                        };
                        self.globs.entry(module.clone()).or_default().push(target);
                    }
                }
            }
        }
        for item in items {
            match item {
                Item::Struct(t)
                    if !test_only(&t.attrs) && matches!(t.vis, syn::Visibility::Public(_)) =>
                {
                    self.definitions.insert(format!("{module}::{}", t.ident));
                }
                Item::Enum(t)
                    if !test_only(&t.attrs) && matches!(t.vis, syn::Visibility::Public(_)) =>
                {
                    self.definitions.insert(format!("{module}::{}", t.ident));
                }
                Item::Mod(m) if !test_only(&m.attrs) && m.ident != "tests" => {
                    self.module_children
                        .entry(module.clone())
                        .or_default()
                        .insert(format!("{module}::{}", m.ident));
                    if let Some((_, items)) = &m.content {
                        self.items(items, &format!("{path}::{}", m.ident));
                    }
                }
                Item::Impl(i) if !test_only(&i.attrs) => {
                    let Some(owner_path) = type_path(&i.self_ty) else {
                        continue;
                    };
                    let owner = self.symbol(&module, &owner_path);
                    let generic_owner = i.generics.type_params().any(|p| p.ident == owner_path);
                    if let Some((_, tr, _)) = &i.trait_ {
                        let trait_path = tr
                            .segments
                            .iter()
                            .map(|s| s.ident.to_string())
                            .collect::<Vec<_>>()
                            .join("::");
                        let identity = self.symbol(&module, &trait_path);
                        if let Some(param) = i
                            .generics
                            .type_params()
                            .find(|p| Some(p.ident.to_string()) == type_name(&i.self_ty))
                        {
                            // The real Styled blanket has only trait bounds.
                            // Additional lifetimes/where constraints need rustc;
                            // do not grant their defaults from a partial proof.
                            if i.generics.where_clause.is_none()
                                && param
                                    .bounds
                                    .iter()
                                    .all(|b| matches!(b, TypeParamBound::Trait(_)))
                            {
                                let bounds = param
                                    .bounds
                                    .iter()
                                    .filter_map(|b| {
                                        if let TypeParamBound::Trait(t) = b {
                                            if matches!(
                                                t.modifier,
                                                syn::TraitBoundModifier::Maybe(_)
                                            ) {
                                                return None;
                                            }
                                            Some(
                                                self.symbol(
                                                    &module,
                                                    &t.path
                                                        .segments
                                                        .iter()
                                                        .map(|s| s.ident.to_string())
                                                        .collect::<Vec<_>>()
                                                        .join("::"),
                                                ),
                                            )
                                        } else {
                                            None
                                        }
                                    })
                                    .collect::<Vec<_>>();
                                if !bounds.is_empty() {
                                    self.blankets.push((identity.clone(), bounds));
                                }
                            }
                        }
                        if !generic_owner {
                            self.adopters
                                .entry(owner.clone())
                                .or_default()
                                .insert(identity);
                        }
                    }
                    if generic_owner {
                        continue;
                    }
                    for member in &i.items {
                        if let syn::ImplItem::Fn(f) = member {
                            if !test_only(&f.attrs)
                                && (i.trait_.is_some()
                                    || matches!(f.vis, syn::Visibility::Public(_)))
                            {
                                let mut sig = f.sig.clone();
                                sig.generics.params.extend(i.generics.params.clone());
                                if let Some(w) = &i.generics.where_clause {
                                    sig.generics
                                        .make_where_clause()
                                        .predicates
                                        .extend(w.predicates.clone());
                                }
                                self.methods
                                    .entry(format!("{owner}::{}", f.sig.ident))
                                    .or_default()
                                    .push(Method {
                                        sig,
                                        path: path.into(),
                                        module: module.clone(),
                                    });
                            }
                        }
                    }
                }
                Item::Trait(t)
                    if !test_only(&t.attrs) && matches!(t.vis, syn::Visibility::Public(_)) =>
                {
                    self.definitions.insert(format!("{module}::{}", t.ident));
                    for member in &t.items {
                        if let syn::TraitItem::Fn(f) = member {
                            self.traits
                                .entry(format!("{module}::{}::{}", t.ident, f.sig.ident))
                                .or_default()
                                .push(Method {
                                    sig: f.sig.clone(),
                                    path: path.into(),
                                    module: module.clone(),
                                });
                        }
                    }
                }
                Item::Fn(f)
                    if !test_only(&f.attrs) && matches!(f.vis, syn::Visibility::Public(_)) =>
                {
                    self.free
                        .entry(format!("{module}::{}", f.sig.ident))
                        .or_default()
                        .push(Method {
                            sig: f.sig.clone(),
                            path: path.into(),
                            module: module.clone(),
                        });
                }
                // Card w3-26: `ThemeSpec`'s builders are GENERATED by the one
                // `theme_tokens!` table (openapp-style/src/theme_tokens.rs) —
                // each line's `builder: <name>` column is the declaration
                // `pub fn <name>(self, value) -> Self` on `ThemeSpec`.
                Item::Macro(m) if m.mac.path.is_ident("theme_tokens") => {
                    let owner = self.symbol(&module, "crate::ThemeSpec");
                    let mut names = Vec::new();
                    table_builders(m.mac.tokens.clone(), &mut names);
                    for name in names {
                        let sig: Signature =
                            syn::parse_str(&format!("fn {name}(self, value: ()) -> Self"))
                                .expect("a builder name is an identifier");
                        self.methods
                            .entry(format!("{owner}::{name}"))
                            .or_default()
                            .push(Method {
                                sig,
                                path: path.into(),
                                module: module.clone(),
                            });
                    }
                }
                Item::Type(t) if matches!(t.vis, syn::Visibility::Public(_)) => {
                    if let Some(target) = type_path(&t.ty) {
                        self.links.insert(
                            format!("{module}::{}", t.ident),
                            self.symbol(&module, &target),
                        );
                        self.exports.insert(format!("{module}::{}", t.ident));
                    }
                }
                _ => {}
            }
        }
    }
    pub(super) fn resolve(&self, doc: &DocFn, markdown: &str) -> Result<(), String> {
        let claim = claim(doc, markdown)?;
        let owner = claim
            .owner
            .as_deref()
            .map(|name| self.document_symbol(name))
            .transpose()?;
        let mut candidates = if let Some(owner) = &owner {
            self.methods
                .get(&format!("{owner}::{}", doc.method))
                .cloned()
                .unwrap_or_default()
        } else {
            self.free
                .get(&self.document_symbol(&doc.method)?)
                .cloned()
                .unwrap_or_default()
        };
        if let Some(owner) = &owner {
            if let Some(traits) = self.adopters.get(owner) {
                for tr in traits {
                    if let Some(methods) = self.traits.get(&format!("{tr}::{}", doc.method)) {
                        candidates.extend(methods.iter().cloned());
                    }
                }
            }
        }
        if candidates.is_empty() {
            return Err(format!(
                "{}::{} has no exported declaration",
                owner.as_deref().unwrap_or("<free function>"),
                doc.method
            ));
        }
        let desired = self.normal_shape(&claim.sig, None);
        if candidates
            .iter()
            .any(|m| self.normal_shape(&m.sig, Some(&m.module)) == desired)
        {
            return Ok(());
        }
        Err(format!(
            "{}::{} signature {:?}; candidates {}",
            owner.as_deref().unwrap_or("<free function>"),
            doc.method,
            desired,
            candidates
                .iter()
                .map(|m| format!(
                    "{} {:?}",
                    m.path,
                    self.normal_shape(&m.sig, Some(&m.module))
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
    fn document_type(&self, path: &str) -> String {
        if path.contains("::") {
            return self.follow(path);
        }
        let root = format!("openapp::{path}");
        if self.links.contains_key(&root) {
            return self.follow(&root);
        }
        let targets: BTreeSet<_> = self
            .exports
            .iter()
            .filter(|p| p.ends_with(&format!("::{path}")))
            .map(|p| self.follow(p))
            .collect();
        if targets.len() == 1 {
            targets.into_iter().next().unwrap()
        } else {
            path.into()
        }
    }
    fn normal_shape(&self, sig: &Signature, module: Option<&str>) -> Shape {
        let mut result = shape(sig);
        for (_, _, args) in &mut result.closures {
            for ty in args {
                *ty = self
                    .normal_tokens(ty.parse().unwrap(), module)
                    .to_string()
                    .replace(' ', "");
            }
        }
        result
    }
    fn normal_tokens(
        &self,
        tokens: proc_macro2::TokenStream,
        module: Option<&str>,
    ) -> proc_macro2::TokenStream {
        use proc_macro2::TokenTree;
        let mut input = tokens.into_iter().peekable();
        let mut out = proc_macro2::TokenStream::new();
        let mut lifetime = false;
        while let Some(token) = input.next() {
            match token {
                TokenTree::Group(g) => {
                    let mut rebuilt = proc_macro2::Group::new(
                        g.delimiter(),
                        self.normal_tokens(g.stream(), module),
                    );
                    rebuilt.set_span(g.span());
                    out.extend([TokenTree::Group(rebuilt)]);
                }
                TokenTree::Ident(i) => {
                    if lifetime || i == "_" {
                        lifetime = false;
                        out.extend([TokenTree::Ident(i)]);
                        continue;
                    }
                    let mut path = i.to_string();
                    loop {
                        let mut look = input.clone();
                        if !matches!(look.next(),Some(TokenTree::Punct(p)) if p.as_char()==':')
                            || !matches!(look.next(),Some(TokenTree::Punct(p)) if p.as_char()==':')
                        {
                            break;
                        }
                        let Some(TokenTree::Ident(next)) = look.next() else {
                            break;
                        };
                        path.push_str("::");
                        path.push_str(&next.to_string());
                        input = look;
                    }
                    let canonical = if let Some(module) = module {
                        let candidate = self.symbol(module, &path);
                        if self.links.contains_key(&format!("{module}::{path}"))
                            || path.starts_with("openapp")
                            || self.definitions.contains(&candidate)
                        {
                            candidate
                        } else {
                            path.clone()
                        }
                    } else {
                        self.document_type(&path)
                    };
                    out.extend(canonical.parse::<proc_macro2::TokenStream>().unwrap());
                }
                TokenTree::Punct(p) if p.as_char() == '\'' => {
                    lifetime = true;
                    out.extend([TokenTree::Punct(p)]);
                }
                other => {
                    lifetime = false;
                    out.extend([other]);
                }
            }
        }
        out
    }
}
/// The `builder: <name>` column of every line of a `theme_tokens!` invocation
/// (card w3-26), at any group depth.
fn table_builders(tokens: proc_macro2::TokenStream, out: &mut Vec<String>) {
    use proc_macro2::TokenTree;
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    for (i, tree) in trees.iter().enumerate() {
        match tree {
            TokenTree::Group(g) => table_builders(g.stream(), out),
            TokenTree::Ident(id) if id == "builder" => {
                if let (Some(TokenTree::Punct(p)), Some(TokenTree::Ident(name))) =
                    (trees.get(i + 1), trees.get(i + 2))
                {
                    if p.as_char() == ':' {
                        out.push(name.to_string());
                    }
                }
            }
            _ => {}
        }
    }
}
pub(super) fn is_catalog_claim(doc: &DocFn, markdown: &str) -> bool {
    // General conventions show recipes shared by several types; they are
    // not declarations owned by a numbered widget. Explicit impl blocks
    // (e.g. SurfaceStyle in the styling convention) remain owned claims.
    heading_owner(&doc.section).is_some() || claim(doc, markdown).is_ok_and(|c| c.owner.is_some())
}
struct Claim {
    owner: Option<String>,
    sig: Signature,
}
fn claim(doc: &DocFn, markdown: &str) -> Result<Claim, String> {
    let lines: Vec<_> = markdown.lines().collect();
    let mut owner = None;
    let mut in_rust = false;
    for line in &lines[..doc.line_number - 1] {
        let raw = line.trim();
        if raw.starts_with("```") {
            in_rust = !in_rust && raw.trim_start_matches('`').starts_with("rust");
            owner = None;
            continue;
        }
        if !in_rust {
            continue;
        }
        if raw.starts_with("impl") && raw.contains('{') {
            let header = raw.split('{').next().unwrap();
            if let Ok(ast) = syn::parse_str::<syn::ItemImpl>(&format!("{header} {{}}")) {
                owner = type_path(&ast.self_ty);
            }
            if raw.matches('{').count() <= raw.matches('}').count() {
                owner = None;
            }
        } else if raw == "}" {
            owner = None;
        }
    }
    let start = doc.line_number - 1;
    let mut header = String::new();
    let mut parsed = None;
    for raw in &lines[start..] {
        // Signature text is code, never the prose after a line comment.
        header.push_str(raw.split("//").next().unwrap());
        header.push(' ');
        let Ok(tokens) = header.parse::<proc_macro2::TokenStream>() else {
            continue;
        };
        let tokens: Vec<_> = tokens.into_iter().collect();
        let ended = tokens.iter().any(|t| matches!(t, proc_macro2::TokenTree::Punct(p) if p.as_char()==';')
            || matches!(t, proc_macro2::TokenTree::Group(g) if g.delimiter()==proc_macro2::Delimiter::Brace));
        let mut signature = proc_macro2::TokenStream::new();
        let mut fn_seen = false;
        let mut angle_depth = 0usize;
        let mut arrow = false;
        for (position, token) in tokens.iter().enumerate() {
            if !fn_seen {
                if let proc_macro2::TokenTree::Ident(i) = token {
                    fn_seen = i == "fn";
                }
            }
            if !fn_seen {
                continue;
            }
            if let proc_macro2::TokenTree::Punct(p) = token {
                if p.as_char() == '<' {
                    angle_depth += 1;
                }
                if p.as_char() == '>' && !arrow {
                    angle_depth = angle_depth.saturating_sub(1);
                }
                arrow = p.as_char() == '-';
            } else {
                arrow = false;
            }
            let complete = angle_depth == 0
                && matches!(token, proc_macro2::TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Parenthesis);
            signature.extend([token.clone()]);
            if complete {
                parsed = syn::parse2::<Signature>(signature.clone()).ok();
                if let Some(sig) = &mut parsed {
                    let tail = &tokens[position + 1..];
                    if let Some(start) = tail
                        .iter()
                        .position(|t| matches!(t,proc_macro2::TokenTree::Ident(i) if i=="where"))
                    {
                        let where_tokens:proc_macro2::TokenStream = tail[start..].iter().take_while(|t| !matches!(t,proc_macro2::TokenTree::Punct(p) if p.as_char()==';')
                            && !matches!(t,proc_macro2::TokenTree::Group(g) if g.delimiter()==proc_macro2::Delimiter::Brace)).cloned().collect();
                        sig.generics.where_clause = Some(
                            syn::parse2(where_tokens)
                                .map_err(|e| format!("invalid documented where clause: {e}"))?,
                        );
                    }
                }
                break;
            }
        }
        if parsed.is_some() && ended || raw.trim().starts_with("```") {
            break;
        }
    }

    let sig = parsed.ok_or_else(|| format!("unparseable signature for {}", doc.method))?;
    if owner.is_none() && sig.inputs.iter().any(|i| matches!(i, FnArg::Receiver(_))) {
        owner = heading_owner(&doc.section);
    }
    // A constructor declaration without an explicit impl still belongs to
    // the numbered widget section. Free shorthand names stay free.
    if owner.is_none() && doc.method == "new" {
        owner = heading_owner(&doc.section);
    }
    if owner.is_none() && sig.inputs.iter().any(|i| matches!(i, FnArg::Receiver(_))) {
        return Err("cannot resolve documented receiver owner".into());
    }
    Ok(Claim { owner, sig })
}
fn heading_owner(section: &str) -> Option<String> {
    let (number, title) = section.split_once('.')?;
    number.trim().parse::<usize>().ok()?;
    let title = title.trim();
    let name = title
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()?;
    (!name.is_empty()).then(|| name.to_owned())
}
#[derive(Debug, PartialEq, Eq)]
struct Shape {
    receiver: bool,
    arity: usize,
    closures: Vec<(usize, String, Vec<String>)>,
}
fn shape(sig: &Signature) -> Shape {
    let args: Vec<_> = sig
        .inputs
        .iter()
        .filter_map(|i| {
            if let FnArg::Typed(t) = i {
                Some(&*t.ty)
            } else {
                None
            }
        })
        .collect();
    let mut closures = Vec::new();
    for (i, ty) in args.iter().enumerate() {
        for bound in callable_bounds(ty, sig) {
            if let TypeParamBound::Trait(t) = bound {
                let segment = t.path.segments.last().unwrap();
                if ["Fn", "FnMut", "FnOnce"].iter().any(|n| segment.ident == n) {
                    if let PathArguments::Parenthesized(p) = &segment.arguments {
                        closures.push((
                            i,
                            segment.ident.to_string(),
                            p.inputs
                                .iter()
                                .map(|v| v.to_token_stream().to_string())
                                .collect(),
                        ));
                    }
                }
            }
        }
    }
    Shape {
        receiver: sig.inputs.iter().any(|i| matches!(i, FnArg::Receiver(_))),
        arity: args.len(),
        closures,
    }
}
fn callable_bounds<'a>(ty: &'a Type, sig: &'a Signature) -> Vec<&'a TypeParamBound> {
    match ty {
        Type::ImplTrait(t) => t.bounds.iter().collect(),
        Type::TraitObject(t) => t.bounds.iter().collect(),
        Type::Reference(t) => callable_bounds(&t.elem, sig),
        Type::Path(t) if t.path.segments.len() == 1 => {
            let name = &t.path.segments[0].ident;
            let mut bounds = Vec::new();
            for p in &sig.generics.params {
                if let GenericParam::Type(t) = p {
                    if &t.ident == name {
                        bounds.extend(t.bounds.iter());
                    }
                }
            }
            if let Some(w) = &sig.generics.where_clause {
                for p in &w.predicates {
                    if let syn::WherePredicate::Type(t) = p {
                        if type_name(&t.bounded_ty).as_deref() == Some(&name.to_string()) {
                            bounds.extend(t.bounds.iter());
                        }
                    }
                }
            }
            bounds
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod controls {
    use super::*;
    fn index(source: &str) -> Index {
        let mut i = Index::default();
        i.items(
            &syn::parse_file(source).unwrap().items,
            "crates/openapp/src/lib.rs",
        );
        i
    }
    fn resolve(index: &Index, body: &str) -> Result<(), String> {
        let doc = super::super::parse_doc_fns(body).pop().unwrap();
        index.resolve(&doc, body)
    }
    #[test]
    fn paint_scope_exports_and_anonymous_lifetimes_keep_their_type_identity() {
        let i = Index::collect(&super::super::resolve_workspace_root()).unwrap();
        let aliases: Vec<_> = i
            .exports
            .iter()
            .filter(|p| p.ends_with("::LocalPaintScope"))
            .map(|p| (p, i.follow(p)))
            .collect();
        eprintln!("scope aliases: {aliases:?}");
        assert_eq!(
            i.document_type("LocalPaintScope"),
            "openapp_paint::LocalPaintScope"
        );
        assert_eq!(
            i.normal_tokens(
                "&mut openapp_paint::LocalPaintScope<'_>".parse().unwrap(),
                Some("openapp_widgets::rich_doc_area")
            )
            .to_string()
            .replace(' ', ""),
            "&mutopenapp_paint::LocalPaintScope<'_>"
        );
        let doc =
            syn::parse_str::<Signature>("fn part(f: impl Fn(&mut LocalPaintScope<'_>))").unwrap();
        let actual = syn::parse_str::<Signature>(
            "fn part(f: impl Fn(&mut openapp_paint::LocalPaintScope<'_>))",
        )
        .unwrap();
        assert_eq!(
            i.normal_shape(&doc, None),
            i.normal_shape(&actual, Some("openapp_widgets::rich_doc_area"))
        );
    }
    #[test]
    fn callable_generic_bounds_parse_inside_angles_and_where_clauses() {
        let i = index("pub fn factory<F:Fn(u32)>(f:F) {} ");
        for signature in [
            "pub fn factory<F:Fn(u32)>(f:F);",
            "pub fn factory<F>(f:F)\n where F: Fn(u32);",
        ] {
            let doc = format!("## 1. Example\n```rust\n{signature}\n```\n");
            assert!(resolve(&i, &doc).is_ok(), "{signature}");
        }
        assert!(resolve(
            &i,
            "## 1. Example\n```rust\npub fn factory<F:Fn(bool)>(f:F);\n```\n"
        )
        .is_err());
    }
    #[test]
    fn trait_defaults_follow_the_implemented_trait_namespace() {
        let i=index("pub mod a {pub trait Protocol {fn left(self) {}}} pub mod b {pub trait Protocol {fn right(self) {}}} pub struct Host; impl a::Protocol for Host {}");
        assert!(resolve(
            &i,
            "## 1. Host\n```rust\nimpl Host {\n pub fn right(self);\n}\n```\n"
        )
        .is_err());
        assert!(resolve(
            &i,
            "## 1. Host\n```rust\nimpl Host {\n pub fn left(self);\n}\n```\n"
        )
        .is_ok());
    }
    #[test]
    fn qualified_owner_disambiguates_equal_type_names_without_borrowing_methods() {
        let i=index("pub mod a { pub struct Same; impl Same {pub fn left(self) {}} } pub mod b {pub struct Same; impl Same {pub fn right(self) {}}}");
        assert!(resolve(
            &i,
            "## 1. Same\n```rust\nimpl openapp::b::Same {\n pub fn right(self);\n}\n```\n"
        )
        .is_ok());
        assert!(resolve(
            &i,
            "## 1. Same\n```rust\nimpl openapp::b::Same {\n pub fn left(self);\n}\n```\n"
        )
        .is_err());
    }
    #[test]
    fn a_root_export_cannot_borrow_a_sibling_free_function_signature() {
        let i=index("pub mod a {pub fn factory(v:u32) {}} pub mod b {pub fn factory(v:u32,b:bool) {}} pub use a::factory;");
        assert!(resolve(
            &i,
            "## 1. Example\n```rust\npub fn factory(v:u32,b:bool);\n```\n"
        )
        .is_err());
        assert!(resolve(&i, "## 1. Example\n```rust\npub fn factory(v:u32);\n```\n").is_ok());
    }
}

#[cfg(test)]
mod rda0_current_sniff_controls {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static ID: AtomicU64 = AtomicU64::new(0);
    fn fixture(source: &str, orphan: bool) -> Index {
        let root = std::env::temp_dir().join(format!(
            "rda0-resolver-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        for dir in WIDGET_CRATE_SRC_DIRS
            .iter()
            .copied()
            .chain(["crates/openapp-layout/src", "crates/openapp/src"])
        {
            let source = root.join(dir);
            std::fs::create_dir_all(&source).unwrap();
            let package = source.parent().unwrap();
            let name = package.file_name().unwrap().to_str().unwrap();
            std::fs::write(
                package.join("Cargo.toml"),
                format!("[package]\nname='{name}'\nversion='0.0.0'\nedition='2024'\n"),
            )
            .unwrap();
            std::fs::write(source.join("lib.rs"), "").unwrap();
        }
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers=['crates/*']\nresolver='2'\n",
        )
        .unwrap();
        std::fs::write(root.join("crates/openapp/src/lib.rs"), source).unwrap();
        if orphan {
            std::fs::write(
                root.join("crates/openapp/src/orphan.rs"),
                "use super::*; impl Host { pub fn phantom(self) {} }",
            )
            .unwrap();
        }
        let i = Index::collect(&root).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        i
    }
    fn check(i: &Index, owner: &str, method: &str) -> Result<(), String> {
        let body =
            format!("## 1. {owner}\n```rust\nimpl {owner} {{\n pub fn {method}(self);\n}}\n```\n");
        let doc = super::super::parse_doc_fns(&body).pop().unwrap();
        i.resolve(&doc, &body)
    }
    #[test]
    fn rda0_declared_parent_glob_keeps_owner_but_private_shadow_cannot_lend_methods() {
        let i=fixture("pub struct Host; mod live { use super::*; impl Host { pub fn live(self) {} } } mod hidden { use super::*; struct Host; impl Host { pub fn phantom(self) {} } }",false);
        assert!(check(&i, "Host", "live").is_ok());
        assert!(
            check(&i, "Host", "phantom").is_err(),
            "a private local Host must shadow the exported parent Host"
        );
    }
    #[test]
    fn rda0_undeclared_source_file_cannot_borrow_a_parent_api_through_a_glob() {
        let i = fixture("pub struct Host;", true);
        assert!(
            check(&i, "Host", "phantom").is_err(),
            "an orphan .rs file cannot borrow a parent API through a glob"
        );
    }
    #[test]
    fn rda0_blanket_parameter_does_not_adopt_for_an_exported_parent_homonym() {
        let i=fixture("pub struct T; pub struct Marked; pub trait Mark {} pub trait Protocol { fn slot(self) {} } impl Mark for Marked {} mod child { use super::*; impl<T: Mark> Protocol for T {} }",false);
        assert!(check(&i, "Marked", "slot").is_ok());
        assert!(
            check(&i, "T", "slot").is_err(),
            "the exported T does not implement the Mark bound"
        );
    }
}
