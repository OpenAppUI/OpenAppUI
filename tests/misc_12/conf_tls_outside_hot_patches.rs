//! Hot reload tier 3 — framework thread-locals stay out of hot patches.
//!
//! `dx serve --hot-patch` recompiles the APP crate into a patch dylib, and a
//! patch gets its OWN copy of every thread-local slot the patched code names
//! (dioxus-cli `build/patch.rs`: "TLS variables reset to their initial value
//! on patch"). `thread_local!` expands to a `const` key whose accessor is
//! `#[inline]`, so the TLS reference is compiled wherever `KEY.with(..)` is
//! compiled — and framework code IS compiled into the app crate when it is
//! generic (instantiated with app types), sits in a generic impl or a trait
//! default body, is `#[inline]`, or is small enough for rustc to inline across
//! crates on its own. The tier-3 spike hit all of these live on
//! `examples/todo`: a SIGSEGV in `Signal::peek` (the signal runtime), a "no
//! build session" panic (the build arena), a SIGSEGV in `NumberField` (the
//! locale).
//!
//! The rule, for every `thread_local!` key in `crates/*/src`:
//! - every function that names the key is non-generic, takes no
//!   `impl Trait` argument, sits in neither a generic impl nor a trait body,
//!   and is never inlined in a debug build:
//!   `#[cfg_attr(debug_assertions, inline(never))]` (or `#[inline(never)]`);
//! - the key is named only inside such functions (not in a `const`/`static`
//!   initializer, not inside `macro_rules!`);
//! - the key is not `pub` (another crate naming it compiles the access there).
//!
//! Hot patching is debug-only (`subsecond::call` is a plain call without
//! `debug_assertions`), so release builds keep their inlining. Test-only code
//! (`#[cfg(test)]`, `__test-support` items, statements and declarations) never
//! runs in a patched app and is exempt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syn::visit::{self, Visit};

/// An attribute's path and its list tokens with whitespace removed
/// (`#[cfg_attr(debug_assertions, inline(never))]` → `("cfg_attr", "debug_assertions,inline(never)")`).
fn attr_text(attr: &syn::Attribute) -> (String, String) {
    let path = attr
        .path()
        .get_ident()
        .map(ToString::to_string)
        .unwrap_or_default();
    let args = match &attr.meta {
        syn::Meta::List(list) => list.tokens.to_string().split_whitespace().collect(),
        _ => String::new(),
    };
    (path, args)
}

/// Whether `attrs` gate the item to test-only builds.
fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().map(attr_text).any(|(path, args)| {
        path == "cfg"
            && !args.contains("not(")
            && (args.contains("test") || args.contains("__test-support"))
    })
}

/// `#[inline(never)]` or `#[cfg_attr(debug_assertions, inline(never))]`.
fn never_inlined(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().map(attr_text).any(|(path, args)| {
        (path == "inline" && args == "never")
            || (path == "cfg_attr" && args == "debug_assertions,inline(never)")
    })
}

/// `#[inline]`, `#[inline(always)]`, or a `cfg_attr` that adds `inline` outside
/// release builds.
fn inline_hint(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let (path, args) = attr_text(attr);
        (path == "inline" && (matches!(attr.meta, syn::Meta::Path(_)) || args == "always"))
            // `#[cfg_attr(not(debug_assertions), inline)]` is release-only: allowed.
            || (path == "cfg_attr"
                && !args.starts_with("not(debug_assertions),")
                && (args.ends_with(",inline") || args.ends_with(",inline(always)")))
    })
}

#[derive(Clone)]
struct FnCtx {
    name: String,
    generic: bool,
    impl_trait_arg: bool,
    never_inlined: bool,
    inline_hint: bool,
}

impl FnCtx {
    fn of(sig: &syn::Signature, attrs: &[syn::Attribute]) -> Self {
        let impl_trait_arg = sig.inputs.iter().any(|arg| match arg {
            syn::FnArg::Typed(pat) => type_has_impl_trait(&pat.ty),
            syn::FnArg::Receiver(_) => false,
        });
        Self {
            name: sig.ident.to_string(),
            generic: sig
                .generics
                .params
                .iter()
                .any(|p| !matches!(p, syn::GenericParam::Lifetime(_))),
            impl_trait_arg,
            never_inlined: never_inlined(attrs),
            inline_hint: inline_hint(attrs),
        }
    }
}

fn type_has_impl_trait(ty: &syn::Type) -> bool {
    struct Find(bool);
    impl<'ast> Visit<'ast> for Find {
        fn visit_type_impl_trait(&mut self, _: &'ast syn::TypeImplTrait) {
            self.0 = true;
        }
    }
    let mut find = Find(false);
    find.visit_type(ty);
    find.0
}

/// Pass 1: the keys a crate declares, and the `pub` ones.
#[derive(Default)]
struct Keys {
    names: BTreeSet<String>,
    public: Vec<String>,
}

fn declared_keys(mac: &syn::Macro) -> Vec<(String, bool)> {
    let tokens: Vec<proc_macro2::TokenTree> = mac.tokens.clone().into_iter().collect();
    let mut keys = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        if let proc_macro2::TokenTree::Ident(ident) = token {
            if ident == "static" {
                if let Some(proc_macro2::TokenTree::Ident(name)) = tokens.get(at + 1) {
                    // `pub static` (bare `pub`, not `pub(crate)`/`pub(super)`).
                    let public = at >= 1
                        && matches!(&tokens[at - 1], proc_macro2::TokenTree::Ident(p) if p == "pub");
                    keys.push((name.to_string(), public));
                }
            }
        }
    }
    keys
}

struct KeyCollector<'a> {
    keys: &'a mut Keys,
    file: String,
}
impl<'ast> Visit<'ast> for KeyCollector<'_> {
    fn visit_item_macro(&mut self, item: &'ast syn::ItemMacro) {
        // A test-only declaration (`#[cfg(test)] thread_local! { .. }`) has no
        // key in a dev build.
        if !test_only(&item.attrs) {
            visit::visit_item_macro(self, item);
        }
    }
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !test_only(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("thread_local") {
            for (name, public) in declared_keys(mac) {
                if public {
                    self.keys.public.push(format!("{}: thread-local `{name}` is `pub` — another crate naming it compiles the access there", self.file));
                }
                self.keys.names.insert(name);
            }
        }
        visit::visit_macro(self, mac);
    }
}

/// Pass 2: every place a key is named, judged by its enclosing item.
struct SiteChecker<'a> {
    keys: &'a BTreeSet<String>,
    file: String,
    findings: &'a mut Vec<String>,
    fns: Vec<FnCtx>,
    generic_impl: usize,
    trait_body: usize,
    test_only: usize,
    macro_rules: usize,
}

impl SiteChecker<'_> {
    fn site(&mut self, key: &str) {
        if self.test_only > 0 {
            return;
        }
        let place = self
            .fns
            .last()
            .map_or_else(|| "(no fn)".to_string(), |f| format!("fn `{}`", f.name));
        let mut why = Vec::new();
        if self.macro_rules > 0 {
            why.push("inside `macro_rules!` (expanded wherever it is invoked)");
        }
        match self.fns.last() {
            None => why.push("outside any function (a const/static initializer)"),
            Some(f) => {
                if f.generic {
                    why.push("the function is generic");
                }
                if f.impl_trait_arg {
                    why.push("the function takes an `impl Trait` argument");
                }
                if f.inline_hint {
                    why.push("the function is `#[inline]`");
                }
                if self.generic_impl > 0 {
                    why.push("the function sits in a generic impl");
                }
                if self.trait_body > 0 {
                    why.push("the function is a trait body (instantiated per implementor)");
                }
                if !f.never_inlined {
                    why.push("the function lacks `#[cfg_attr(debug_assertions, inline(never))]`");
                }
            }
        }
        if !why.is_empty() {
            self.findings.push(format!(
                "{}: {place} names thread-local `{key}`: {}",
                self.file,
                why.join("; ")
            ));
        }
    }

    fn with_fn(&mut self, ctx: FnCtx, attrs: &[syn::Attribute], body: impl FnOnce(&mut Self)) {
        let test = test_only(attrs);
        self.test_only += usize::from(test);
        self.fns.push(ctx);
        body(self);
        self.fns.pop();
        self.test_only -= usize::from(test);
    }

    fn scan_tokens(&mut self, tokens: proc_macro2::TokenStream) {
        let tokens: Vec<proc_macro2::TokenTree> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                proc_macro2::TokenTree::Group(group) => self.scan_tokens(group.stream()),
                proc_macro2::TokenTree::Ident(ident) if self.keys.contains(&ident.to_string()) => {
                    // A key reached through a type path (`Foo::KEY`) is not ours.
                    let qualified = at >= 2
                        && matches!(&tokens[at - 1], proc_macro2::TokenTree::Punct(p) if p.as_char() == ':')
                        && !matches!(&tokens[at - 2], proc_macro2::TokenTree::Ident(i) if i == "self" || i == "super" || i == "crate");
                    if !qualified {
                        self.site(&ident.to_string());
                    }
                }
                _ => {}
            }
        }
    }
}

/// The outer attributes of a statement (`#[cfg(..)] KEY.with(..);`).
fn stmt_attrs(stmt: &syn::Stmt) -> &[syn::Attribute] {
    match stmt {
        syn::Stmt::Local(local) => &local.attrs,
        syn::Stmt::Macro(mac) => &mac.attrs,
        syn::Stmt::Expr(expr, _) => match expr {
            syn::Expr::MethodCall(e) => &e.attrs,
            syn::Expr::Call(e) => &e.attrs,
            syn::Expr::Macro(e) => &e.attrs,
            syn::Expr::Assign(e) => &e.attrs,
            syn::Expr::Block(e) => &e.attrs,
            syn::Expr::If(e) => &e.attrs,
            _ => &[],
        },
        syn::Stmt::Item(_) => &[],
    }
}

impl<'ast> Visit<'ast> for SiteChecker<'_> {
    fn visit_stmt(&mut self, stmt: &'ast syn::Stmt) {
        if !test_only(stmt_attrs(stmt)) {
            visit::visit_stmt(self, stmt);
        }
    }
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        let test = test_only(&item.attrs);
        self.test_only += usize::from(test);
        visit::visit_item_mod(self, item);
        self.test_only -= usize::from(test);
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let generic = item
            .generics
            .params
            .iter()
            .any(|p| !matches!(p, syn::GenericParam::Lifetime(_)));
        let test = test_only(&item.attrs);
        self.generic_impl += usize::from(generic);
        self.test_only += usize::from(test);
        visit::visit_item_impl(self, item);
        self.generic_impl -= usize::from(generic);
        self.test_only -= usize::from(test);
    }
    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        self.trait_body += 1;
        visit::visit_item_trait(self, item);
        self.trait_body -= 1;
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        // A nested fn item is its own function: outer impl/trait context does not reach it.
        let (generic_impl, trait_body) = (self.generic_impl, self.trait_body);
        if !self.fns.is_empty() {
            self.generic_impl = 0;
            self.trait_body = 0;
        }
        self.with_fn(FnCtx::of(&item.sig, &item.attrs), &item.attrs, |me| {
            visit::visit_item_fn(me, item)
        });
        (self.generic_impl, self.trait_body) = (generic_impl, trait_body);
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.with_fn(FnCtx::of(&item.sig, &item.attrs), &item.attrs, |me| {
            visit::visit_impl_item_fn(me, item)
        });
    }
    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        self.with_fn(FnCtx::of(&item.sig, &item.attrs), &item.attrs, |me| {
            visit::visit_trait_item_fn(me, item)
        });
    }
    fn visit_item_macro(&mut self, item: &'ast syn::ItemMacro) {
        if item.mac.path.is_ident("thread_local") {
            return; // the declaration itself
        }
        let rules = item.mac.path.is_ident("macro_rules");
        self.macro_rules += usize::from(rules);
        self.scan_tokens(item.mac.tokens.clone());
        self.macro_rules -= usize::from(rules);
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("thread_local") {
            return;
        }
        self.scan_tokens(mac.tokens.clone());
    }
    fn visit_expr_path(&mut self, expr: &'ast syn::ExprPath) {
        let segments: Vec<String> = expr
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if let Some(last) = segments.last() {
            let ours = segments[..segments.len() - 1].iter().all(|s| {
                s == "self"
                    || s == "super"
                    || s == "crate"
                    || s.chars()
                        .all(|c| c.is_lowercase() || c == '_' || c.is_ascii_digit())
            });
            if ours && self.keys.contains(last) {
                self.site(last);
            }
        }
        visit::visit_expr_path(self, expr);
    }
}

/// Files a `#[cfg(test)] mod name;` declares (test-only, exempt).
fn test_module_files(file: &Path, ast: &syn::File) -> Vec<PathBuf> {
    let stem = file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let dir = if matches!(stem, "lib" | "main" | "mod") {
        file.parent().unwrap().to_path_buf()
    } else {
        file.with_extension("")
    };
    let mut out = Vec::new();
    for item in &ast.items {
        if let syn::Item::Mod(m) = item {
            if m.content.is_none() && test_only(&m.attrs) {
                out.push(dir.join(format!("{}.rs", m.ident)));
                out.push(dir.join(m.ident.to_string()).join("mod.rs"));
            }
        }
    }
    out
}

fn crate_sources(root: &Path) -> BTreeMap<String, Vec<PathBuf>> {
    let mut crates = BTreeMap::new();
    for entry in std::fs::read_dir(root.join("crates")).expect("read crates/") {
        let dir = entry.expect("crate dir").path();
        let src = dir.join("src");
        if !src.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        xtask::walk::collect_rs_files(&src, &mut files).expect("walk src");
        files.sort();
        crates.insert(
            dir.file_name().unwrap().to_string_lossy().into_owned(),
            files,
        );
    }
    crates
}

#[test]
fn framework_thread_locals_stay_out_of_hot_patches() {
    let root = xtask::walk::resolve_workspace_root();
    let mut findings = Vec::new();
    let mut key_count = 0;
    for (krate, files) in crate_sources(&root) {
        let parsed: Vec<(PathBuf, String, syn::File)> = files
            .iter()
            .map(|file| {
                let text = std::fs::read_to_string(file)
                    .unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
                let ast = syn::parse_file(&text)
                    .unwrap_or_else(|e| panic!("parse {}: {e}", file.display()));
                let rel = file.strip_prefix(&root).unwrap().display().to_string();
                (file.clone(), rel, ast)
            })
            .collect();
        let exempt: BTreeSet<PathBuf> = parsed
            .iter()
            .flat_map(|(file, _, ast)| test_module_files(file, ast))
            .collect();
        let mut keys = Keys::default();
        for (file, rel, ast) in &parsed {
            if !exempt.contains(file) {
                KeyCollector {
                    keys: &mut keys,
                    file: rel.clone(),
                }
                .visit_file(ast);
            }
        }
        if keys.names.is_empty() {
            continue;
        }
        key_count += keys.names.len();
        findings.append(&mut keys.public);
        for (file, rel, ast) in &parsed {
            if exempt.contains(file) {
                continue;
            }
            let mut checker = SiteChecker {
                keys: &keys.names,
                file: rel.clone(),
                findings: &mut findings,
                fns: Vec::new(),
                generic_impl: 0,
                trait_body: 0,
                test_only: 0,
                macro_rules: 0,
            };
            checker.visit_file(ast);
        }
        let _ = krate;
    }
    findings.sort();
    findings.dedup();
    assert!(
        key_count > 100,
        "fixture: the walk found {key_count} thread-local keys (expected the framework's ~270)"
    );
    assert!(
        findings.is_empty(),
        "{} thread-local access site(s) a hot patch would compile into the app crate:\n{}",
        findings.len(),
        findings.join("\n")
    );
}
