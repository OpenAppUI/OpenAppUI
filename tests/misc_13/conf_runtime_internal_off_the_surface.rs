//! The framework-internal world is not app API.
//!
//! A `__runtime-internal` feature carries the doors one framework crate opens
//! for another (the IME document adapter, the raw pseudo-state bits, the
//! editor command bridge). A published crate that names a sibling with that
//! feature in its normal `[dependencies]` turns it on in EVERY build of the
//! umbrella: cargo unifies features, so `openapp-widgets` depending on
//! `openapp-widget` with `__runtime-internal` makes every such door exist in
//! an app's build. A cfg gate therefore hides nothing; the door stays out of
//! the app surface only when it is `#[doc(hidden)]` as well.
//!
//! - Arm a (source): in every crate whose `__runtime-internal` a published
//!   crate turns on (read from the manifests), every `pub` item, `pub use`
//!   name and inherent `pub fn` that exists or is public only because of
//!   `__runtime-internal` is `#[doc(hidden)]`, itself or through an enclosing
//!   module or impl.
//! - Arm b (baseline): no line of any API baseline (`api/openapp.txt` and
//!   each `api/openapp.<world>.txt`) names one of those items, so no public
//!   signature takes or returns a framework-internal type either.
//!
//! Each arm has a discriminator control. The failure text of each arm is the
//! sweep.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const FEATURE: &str = "__runtime-internal";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The world a cfg predicate is evaluated in: `test` and `__test-support` are
/// off (test worlds are not an app build), every feature other than
/// `__runtime-internal` is off, and `__runtime-internal` is `internal`.
fn admits(meta: &syn::Meta, internal: bool) -> bool {
    match meta {
        syn::Meta::Path(p) => {
            // `test`, `debug_assertions`, `unix`, `windows`, …: only `test` is
            // decided here; a host predicate is true on some host.
            !p.is_ident("test")
        }
        syn::Meta::NameValue(nv) => {
            if nv.path.is_ident("feature") {
                match &nv.value {
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(s),
                        ..
                    }) => s.value() == FEATURE && internal,
                    _ => false,
                }
            } else {
                // target_os = "…" and friends: true on some host.
                true
            }
        }
        syn::Meta::List(l) => {
            let inner: Vec<syn::Meta> = l
                .parse_args_with(
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                )
                .map(|p| p.into_iter().collect())
                .unwrap_or_default();
            if l.path.is_ident("any") {
                inner.iter().any(|m| admits(m, internal))
            } else if l.path.is_ident("all") {
                inner.iter().all(|m| admits(m, internal))
            } else if l.path.is_ident("not") {
                !inner.first().is_some_and(|m| admits(m, internal))
            } else {
                true
            }
        }
    }
}

/// `(exists with the feature on, exists with it off)` for one attribute list.
fn cfg_worlds(attrs: &[syn::Attribute]) -> (bool, bool) {
    let mut on = true;
    let mut off = true;
    for attr in attrs.iter().filter(|a| a.path().is_ident("cfg")) {
        if let syn::Meta::List(l) = &attr.meta {
            if let Ok(meta) = syn::parse2::<syn::Meta>(l.tokens.clone()) {
                on &= admits(&meta, true);
                off &= admits(&meta, false);
            }
        }
    }
    (on, off)
}

fn doc_hidden(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("doc")
            && matches!(&a.meta, syn::Meta::List(l) if l.tokens.to_string().replace(' ', "") == "hidden")
    })
}

fn is_pub(vis: &syn::Visibility) -> bool {
    matches!(vis, syn::Visibility::Public(_))
}

/// One public declaration that exists only in the internal world.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Internal {
    /// `crates/<dir>/src/<file>.rs`, for the failure text.
    file: String,
    /// The surface key: `Type::method` for an inherent fn, else the item name.
    key: String,
    /// Whether it (or an enclosing module or impl) is `#[doc(hidden)]`.
    hidden: bool,
}

/// The enclosing context of an item: does the internal world decide it, and
/// is it hidden.
#[derive(Clone, Copy)]
struct Ctx {
    /// The item exists in the internal world (every enclosing cfg admits it).
    on: bool,
    /// The item exists without the feature.
    off: bool,
    /// An enclosing module or impl is public only in the internal world.
    public_only_internal: bool,
    hidden: bool,
    /// Inside a private module: its free items are public only through a
    /// `pub use`, which this arm reads at the re-export; its inherent methods
    /// are public wherever their type is.
    private_mod: bool,
}

impl Ctx {
    fn enter(self, attrs: &[syn::Attribute]) -> Self {
        let (on, off) = cfg_worlds(attrs);
        Ctx {
            on: self.on && on,
            off: self.off && off,
            hidden: self.hidden || doc_hidden(attrs),
            ..self
        }
    }
    /// A `pub` declaration under this context exists only for the framework.
    fn internal(self) -> bool {
        self.on && (!self.off || self.public_only_internal)
    }
}

fn use_names(tree: &syn::UseTree, out: &mut Vec<String>) {
    match tree {
        syn::UseTree::Path(p) => use_names(&p.tree, out),
        syn::UseTree::Name(n) => out.push(n.ident.to_string()),
        syn::UseTree::Rename(r) => out.push(r.rename.to_string()),
        syn::UseTree::Group(g) => g.items.iter().for_each(|t| use_names(t, out)),
        syn::UseTree::Glob(_) => out.push("*".into()),
    }
}

fn type_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

/// The modules declared `mod name;` in `items`, with their attributes.
struct Walker<'a> {
    file: String,
    out: &'a mut Vec<Internal>,
    /// `(file, attrs-context)` of each out-of-line `mod name;` child.
    children: Vec<(String, Vec<syn::Attribute>, Option<String>, bool)>,
}

impl Walker<'_> {
    fn record(&mut self, ctx: Ctx, key: String) {
        if ctx.internal() {
            self.out.push(Internal {
                file: self.file.clone(),
                key,
                hidden: ctx.hidden,
            });
        }
    }

    fn items(&mut self, items: &[syn::Item], ctx: Ctx) {
        for item in items {
            self.item(item, ctx);
        }
    }

    fn item(&mut self, item: &syn::Item, ctx: Ctx) {
        let named = |vis: &syn::Visibility, attrs: &[syn::Attribute], ident: &syn::Ident| {
            is_pub(vis).then(|| (ctx.enter(attrs), ident.to_string()))
        };
        let simple = match item {
            syn::Item::Fn(i) => named(&i.vis, &i.attrs, &i.sig.ident),
            syn::Item::Struct(i) => named(&i.vis, &i.attrs, &i.ident),
            syn::Item::Enum(i) => named(&i.vis, &i.attrs, &i.ident),
            syn::Item::Trait(i) => named(&i.vis, &i.attrs, &i.ident),
            syn::Item::Type(i) => named(&i.vis, &i.attrs, &i.ident),
            syn::Item::Const(i) => named(&i.vis, &i.attrs, &i.ident),
            syn::Item::Static(i) => named(&i.vis, &i.attrs, &i.ident),
            syn::Item::Union(i) => named(&i.vis, &i.attrs, &i.ident),
            syn::Item::Macro(i) => i
                .ident
                .as_ref()
                .filter(|_| i.attrs.iter().any(|a| a.path().is_ident("macro_export")))
                .map(|id| (ctx.enter(&i.attrs), id.to_string())),
            _ => None,
        };
        if let Some((inner, key)) = simple {
            if !ctx.private_mod {
                self.record(inner, key);
            }
            return;
        }
        match item {
            syn::Item::Use(u) if is_pub(&u.vis) && !ctx.private_mod => {
                let inner = ctx.enter(&u.attrs);
                let mut names = Vec::new();
                use_names(&u.tree, &mut names);
                for name in names {
                    self.record(inner, name);
                }
            }
            syn::Item::Mod(m) => {
                let mut inner = ctx.enter(&m.attrs);
                if is_pub(&m.vis) && !ctx.private_mod {
                    self.record(inner, m.ident.to_string());
                    inner.public_only_internal |= inner.internal();
                } else {
                    inner.private_mod = true;
                }
                match &m.content {
                    Some((_, items)) => self.items(items, inner),
                    None => {
                        let path = m.attrs.iter().find(|a| a.path().is_ident("path")).and_then(
                            |a| match &a.meta {
                                syn::Meta::NameValue(nv) => match &nv.value {
                                    syn::Expr::Lit(syn::ExprLit {
                                        lit: syn::Lit::Str(s),
                                        ..
                                    }) => Some(s.value()),
                                    _ => None,
                                },
                                _ => None,
                            },
                        );
                        self.children.push((
                            m.ident.to_string(),
                            m.attrs.clone(),
                            path,
                            is_pub(&m.vis),
                        ));
                    }
                }
            }
            syn::Item::Impl(imp) if imp.trait_.is_none() => {
                let inner = ctx.enter(&imp.attrs);
                let Some(ty) = type_name(&imp.self_ty) else {
                    return;
                };
                for it in &imp.items {
                    if let syn::ImplItem::Fn(f) = it {
                        if is_pub(&f.vis) {
                            self.record(inner.enter(&f.attrs), format!("{ty}::{}", f.sig.ident));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Walk one crate from `src/lib.rs` through its `mod name;` tree.
fn scan_crate(src: &Path, label: &str) -> Vec<Internal> {
    let mut out = Vec::new();
    let top = Ctx {
        on: true,
        off: true,
        public_only_internal: false,
        hidden: false,
        private_mod: false,
    };
    // (file path, directory its children live in, context)
    let mut queue: Vec<(PathBuf, PathBuf, Ctx)> =
        vec![(src.join("lib.rs"), src.to_path_buf(), top)];
    while let Some((file, dir, ctx)) = queue.pop() {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let parsed =
            syn::parse_file(&text).unwrap_or_else(|e| panic!("parse {}: {e}", file.display()));
        let ctx = ctx.enter(&parsed.attrs);
        let rel = file
            .strip_prefix(root())
            .unwrap_or(&file)
            .display()
            .to_string();
        let mut walker = Walker {
            file: format!("{label} {rel}"),
            out: &mut out,
            children: Vec::new(),
        };
        walker.items(&parsed.items, ctx);
        let children = std::mem::take(&mut walker.children);
        for (name, attrs, path, public) in children {
            let mut inner = ctx.enter(&attrs);
            if public && !ctx.private_mod {
                inner.public_only_internal |= inner.internal();
            } else {
                inner.private_mod = true;
            }
            if !inner.on && !inner.off {
                continue;
            }
            let (child, child_dir) = match path {
                Some(p) => {
                    let f = dir.join(p);
                    let d = f.with_extension("");
                    (f, d)
                }
                None => {
                    let flat = dir.join(format!("{name}.rs"));
                    if flat.exists() {
                        (flat, dir.join(&name))
                    } else {
                        (dir.join(&name).join("mod.rs"), dir.join(&name))
                    }
                }
            };
            queue.push((child, child_dir, inner));
        }
    }
    out.retain(|i| i.key != "*");
    out.sort();
    out.dedup();
    out
}

/// Every workspace crate whose `__runtime-internal` a published crate turns on
/// through a normal dependency edge: `(package name, crate directory)`.
fn forced_on() -> Vec<(String, PathBuf)> {
    let crates = root().join("crates");
    let mut packages = Vec::new();
    for entry in std::fs::read_dir(&crates).expect("read crates/") {
        let dir = entry.expect("dir entry").path();
        let Ok(text) = std::fs::read_to_string(dir.join("Cargo.toml")) else {
            continue;
        };
        let manifest: toml::Table = text
            .parse()
            .unwrap_or_else(|e| panic!("parse {}: {e}", dir.display()));
        packages.push((dir, manifest));
    }
    let name_of = |m: &toml::Table| {
        m.get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .map(str::to_owned)
    };
    let mut forced = BTreeSet::new();
    for (_, manifest) in &packages {
        let published = manifest
            .get("package")
            .and_then(|p| p.get("publish"))
            .and_then(|v| v.as_bool())
            != Some(false);
        if !published {
            continue;
        }
        let mut tables: Vec<&toml::Table> = manifest
            .get("dependencies")
            .and_then(|d| d.as_table())
            .into_iter()
            .collect();
        if let Some(targets) = manifest.get("target").and_then(|t| t.as_table()) {
            for target in targets.values() {
                tables.extend(target.get("dependencies").and_then(|d| d.as_table()));
            }
        }
        for table in tables {
            for (dep, spec) in table {
                let enables = spec
                    .get("features")
                    .and_then(|f| f.as_array())
                    .is_some_and(|f| f.iter().any(|v| v.as_str() == Some(FEATURE)));
                if enables {
                    forced.insert(
                        spec.get("package")
                            .and_then(|p| p.as_str())
                            .unwrap_or(dep)
                            .to_owned(),
                    );
                }
            }
        }
    }
    let mut out: Vec<(String, PathBuf)> = packages
        .iter()
        .filter_map(|(dir, m)| {
            name_of(m)
                .filter(|n| forced.contains(n))
                .map(|n| (n, dir.join("src")))
        })
        .collect();
    out.sort();
    out
}

fn internal_items() -> Vec<Internal> {
    let crates = forced_on();
    assert!(
        crates.iter().any(|(name, _)| name == "openapp-widget"),
        "control: openapp-widgets turns on openapp-widget's {FEATURE}, so openapp-widget is in the forced set; got {:?}",
        crates.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    crates
        .iter()
        .flat_map(|(name, src)| scan_crate(src, name))
        .collect()
}

/// A baseline line that names `item`: `Type::method` as a path tail, a bare
/// name as a whole path segment.
fn names(line: &str, key: &str) -> bool {
    let needle = format!("::{key}");
    line.match_indices(&needle).any(|(at, _)| {
        let after = line[at + needle.len()..].chars().next();
        !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

// ── the arms ────────────────────────────────────────────────────────────────

/// Arm a: every door the internal world adds is `#[doc(hidden)]`.
#[test]
fn every_runtime_internal_door_is_doc_hidden() {
    let items = internal_items();
    assert!(
        items.iter().any(|i| i.key == "ImeBinding::document"),
        "control: the scan finds the IME document door (`ImeBinding::document`, public only with {FEATURE}); found {} items",
        items.len()
    );
    let visible: Vec<String> = items
        .iter()
        .filter(|i| !i.hidden)
        .map(|i| format!("  {}: {}", i.file, i.key))
        .collect();
    assert!(
        visible.is_empty(),
        "{} public declarations exist only because of `{FEATURE}`, which a published crate always turns on, \
         and are not #[doc(hidden)] — they are app API in every build. Hide each one:\n{}",
        visible.len(),
        visible.join("\n")
    );
}

/// Arm b: the checked-in API baseline names no framework-internal item.
#[test]
fn the_api_baseline_names_no_runtime_internal_item() {
    let keys: BTreeSet<String> = internal_items().into_iter().map(|i| i.key).collect();
    let mut findings = Vec::new();
    // Every rendered world: the default one and one per `EXTRA_WORLDS` row.
    let files = std::iter::once("api/openapp.txt".to_owned()).chain(
        xtask::api_baseline::EXTRA_WORLDS
            .iter()
            .map(|(label, _)| format!("api/openapp.{label}.txt")),
    );
    for file in files {
        let text = std::fs::read_to_string(root().join(&file))
            .unwrap_or_else(|e| panic!("read {file}: {e}"));
        for (n, line) in text.lines().enumerate() {
            for key in keys.iter().filter(|k| names(line, k)) {
                findings.push(format!(
                    "  {file}:{}: names `{key}`: {}",
                    n + 1,
                    line.chars().take(160).collect::<String>()
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "{} API baseline lines name an item that exists only for the framework (`{FEATURE}`):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// ── discriminator controls ──────────────────────────────────────────────────

fn scan_text(text: &str) -> Vec<Internal> {
    let parsed = syn::parse_file(text).expect("control source parses");
    let mut out = Vec::new();
    let mut walker = Walker {
        file: "control".into(),
        out: &mut out,
        children: Vec::new(),
    };
    walker.items(
        &parsed.items,
        Ctx {
            on: true,
            off: true,
            public_only_internal: false,
            hidden: false,
            private_mod: false,
        },
    );
    out
}

#[test]
fn control_the_source_rule_separates_hidden_from_visible_internal_doors() {
    let found = scan_text(
        r#"
        pub struct Binding;
        impl Binding {
            #[cfg(any(test, feature = "__runtime-internal"))]
            pub fn document() {}
            #[cfg(feature = "__runtime-internal")]
            #[doc(hidden)]
            pub fn hidden_door() {}
            pub fn always() {}
            #[cfg(any(test, feature = "__test-support"))]
            pub fn test_only() {}
        }
        #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
        pub use arena::{pseudo, Bits};
        #[cfg(not(any(test, feature = "__test-support", feature = "__runtime-internal")))]
        pub(crate) use arena::{pseudo, Bits};
        #[cfg(feature = "__runtime-internal")]
        #[doc(hidden)]
        pub mod bridge { pub fn inside() {} }
        #[cfg(feature = "__runtime-internal")]
        pub mod open_bridge { pub fn inside() {} }
        mod private {
            #[cfg(feature = "__runtime-internal")]
            pub fn reexported_elsewhere() {}
            impl super::Binding {
                #[cfg(feature = "__runtime-internal")]
                pub fn from_private_module() {}
            }
        }
        "#,
    );
    let visible: BTreeSet<&str> = found
        .iter()
        .filter(|i| !i.hidden)
        .map(|i| i.key.as_str())
        .collect();
    let hidden: BTreeSet<&str> = found
        .iter()
        .filter(|i| i.hidden)
        .map(|i| i.key.as_str())
        .collect();
    assert_eq!(
        visible,
        [
            "Binding::document",
            "Binding::from_private_module",
            "Bits",
            "inside",
            "open_bridge",
            "pseudo"
        ]
        .into_iter()
        .collect(),
        "the visible internal doors"
    );
    assert_eq!(
        hidden,
        ["Binding::hidden_door", "bridge", "inside"]
            .into_iter()
            .collect(),
        "the hidden internal doors"
    );
}

#[test]
fn control_the_baseline_match_is_a_whole_path_segment() {
    assert!(names(
        "openapp::ImeBinding::document: fn(position: ..)",
        "ImeBinding::document"
    ));
    assert!(names(
        "openapp::X::f: fn(bits: openapp_widget::arena::PseudoBits) -> Self",
        "PseudoBits"
    ));
    assert!(!names(
        "openapp::X::f: fn(bits: openapp::PseudoBitsRead) -> Self",
        "PseudoBits"
    ));
    assert!(!names(
        "openapp::ImeBinding::documents: fn()",
        "ImeBinding::document"
    ));
}
