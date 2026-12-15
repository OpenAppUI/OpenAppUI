//! API residue lane — the public-API audit items no shape heat covered,
//! censused by `cargo xtask audit-api-shape` beside the P1 / P2 / P5 rules
//! and the lane-P contracts, on the same `Index` and `Surface` (the
//! w6-10 graph or the xtask resolver), under the same cfg rule: `cfg(test)`
//! and the `__test-support` / `__runtime-internal` worlds are outside the app
//! API, `#[doc(hidden)]` alone exempts nothing.
//!
//! * **A25 stage b / opaque `MaybeSignal`** — `openapp_signals::MaybeSignal`
//!   is a struct whose fields are all private (an enum makes every arm and
//!   its payload type, `Rc<dyn Fn() -> T>` and the projection pair, public
//!   representation); the projection payload `MappedProjection` is not
//!   umbrella-reachable; and no `.rs` file outside
//!   `crates/openapp-signals/src` (comments included) spells an arm path,
//!   `MaybeSignal::` followed by one of the four arm names. Callers build one
//!   with `.into()`, `MaybeSignal::value`, `MaybeSignal::signal`,
//!   `MaybeSignal::computed` or `map`.
//! * **A26 residue / newtype representation** — no umbrella-reachable
//!   `#[non_exhaustive]` tuple struct has a public field: the attribute already
//!   forbids the literal, so a `pub` field only publishes the representation
//!   (`.0`). The value is read (and, where a caller mints one, written)
//!   through `const fn`s: `Color`'s packed sRGB through `from_rgba_u32` /
//!   `to_rgba_u32`, the id newtypes through `raw` / `from_raw`.
//! * **A8 residue / trace origin** — `openapp_trace::TraceRecord`'s
//!   `origin_window` field is typed by a struct openapp-trace defines whose
//!   fields are all private (`TraceOrigin`), not a bare integer.
//! * **A38 / cfg surface** — a production-world module named `test_support`
//!   anywhere in the workspace is a finding (it is compiled into every app
//!   build; gate it behind `__test-support`), and so is a `platform_bridge`
//!   module on any crate's public surface (the union of every workspace
//!   crate's own `pub` paths, not only the umbrella's: a published crate's
//!   `pub mod` is API whether or not the umbrella re-exports it).
//! * **A13 / enumeration arrays** — a `pub const` whose type is an array of an
//!   umbrella-reachable enum (`[ColorRole; N]`) is a finding: `N` is the
//!   variant count, so the array's LENGTH is public API and a new variant is
//!   a break even where the enum itself is growable. Read in impls, at module
//!   level and in the bodies of `macro_rules!` (the token pattern
//!   `pub const NAME: [Enum; …]`, the enum resolved by name in the macro's
//!   crate). The door is `pub const fn all() -> &'static [Self]`.
//! * **A40 / accessor naming** (the table in `docs/CRATES.md`, API policy) —
//!   over every `pub fn` of an inherent impl on a reachable type with a
//!   `&self` receiver: (1) a method returning `ReadSignal<T>` or
//!   `Option<ReadSignal<T>>` is named `<noun>_signal`; (2) a method named
//!   `*_signal` returns one of those two; (3) an `is_*` / `has_*` predicate
//!   returns `bool`. The handle tier's own conversions (`read_only`,
//!   `upgrade*`) are conversions, not accessors. One arm over every crate the
//!   umbrella reaches (owner ruling 2026-10-24, A40 strict).

use std::collections::BTreeSet;
use std::path::Path;

use quote::ToTokens;

use crate::audit_api_shape::{name, production, Finding, Index, Kind, Surface};

/// A definition path: `[crate, module…, item]`.
pub type Id = Vec<String>;

/// The four arm names of the pre-opaque `MaybeSignal` enum.
pub const MAYBE_SIGNAL_ARMS: [&str; 4] = ["Static", "Signal", "Computed", "Mapped"];

/// `MaybeSignal`'s definition path.
pub fn maybe_signal_id() -> Id {
    ["openapp_signals", "maybe_signal", "MaybeSignal"]
        .map(String::from)
        .to_vec()
}
/// `TraceRecord`'s definition path.
pub fn trace_record_id() -> Id {
    ["openapp_trace", "owned", "TraceRecord"]
        .map(String::from)
        .to_vec()
}

/// What a method returns, as far as the naming rules care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Returns {
    /// `ReadSignal<T>` or `Option<ReadSignal<T>>`.
    ReadSignal,
    /// `bool`.
    Bool,
    /// Anything else (the unit type included).
    Other,
}

/// One `pub fn` of an inherent impl with a `&self` receiver (A40).
#[derive(Clone, Debug)]
pub struct MethodSite {
    /// The module the impl sits in.
    pub context: Id,
    /// The self type as written.
    pub self_ty: Id,
    /// The method name.
    pub name: String,
    /// The return type, rendered.
    pub ret: String,
    /// Its class.
    pub returns: Returns,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line of the name.
    pub line: usize,
}

/// One `pub const NAME: [Elem; …]` (A13).
#[derive(Clone, Debug)]
pub struct ConstSite {
    /// The module it is declared in (a macro body: the macro's module).
    pub context: Id,
    /// The impl's self type as written; `None` at module level or in a macro body.
    pub owner: Option<Id>,
    /// The const name.
    pub name: String,
    /// The array's element type path as written.
    pub elem: Id,
    /// Read from a `macro_rules!` body.
    pub in_macro: bool,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line.
    pub line: usize,
}

/// One field of a production struct (A25b, A26, A8).
#[derive(Clone, Debug)]
pub struct FieldSite {
    /// The struct's definition path.
    pub owner: Id,
    /// The field name, or its index in a tuple struct.
    pub name: String,
    /// The field's type path as written (`None` for a non-path type).
    pub ty: Option<Id>,
    /// Plain `pub`.
    pub public: bool,
    /// A tuple struct's field.
    pub tuple: bool,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line of the struct name.
    pub line: usize,
}

/// One production-world module declaration (A38).
#[derive(Clone, Debug)]
pub struct ModSite {
    /// The module's path.
    pub id: Id,
    /// Plain `pub`.
    pub public: bool,
    /// Workspace-relative file of the declaration.
    pub file: String,
    /// 1-based line.
    pub line: usize,
}

/// Everything the residue arms read, collected by [`Index::add_source`].
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// A40.
    pub methods: Vec<MethodSite>,
    /// A29: `&self` fns declared on a `pub trait` (self_ty is the trait); the
    /// naming arm reads inherent methods only, the sync-seam arm reads both.
    pub trait_methods: Vec<MethodSite>,
    /// A13.
    pub consts: Vec<ConstSite>,
    /// A25b / A26 / A8.
    pub fields: Vec<FieldSite>,
    /// A38.
    pub modules: Vec<ModSite>,
    /// A13 non-vacuity: every production `pub const` read (any type).
    pub pub_consts: usize,
}

fn path_id(path: &syn::Path) -> Id {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}
fn type_id(ty: &syn::Type) -> Option<Id> {
    match ty {
        syn::Type::Path(p) if p.qself.is_none() => Some(path_id(&p.path)),
        _ => None,
    }
}
fn public(vis: &syn::Visibility) -> bool {
    matches!(vis, syn::Visibility::Public(_))
}
fn child(parent: &Id, leaf: &str) -> Id {
    let mut id = parent.clone();
    id.push(leaf.to_owned());
    id
}

/// The class of a return type.
pub fn returns(output: &syn::ReturnType) -> Returns {
    let syn::ReturnType::Type(_, ty) = output else {
        return Returns::Other;
    };
    let last = |ty: &syn::Type| match ty {
        syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().cloned(),
        _ => None,
    };
    let Some(seg) = last(ty) else {
        return Returns::Other;
    };
    if seg.ident == "ReadSignal" {
        return Returns::ReadSignal;
    }
    if seg.ident == "bool" && seg.arguments.is_empty() {
        return Returns::Bool;
    }
    if seg.ident == "Option" {
        if let syn::PathArguments::AngleBracketed(a) = &seg.arguments {
            if let Some(syn::GenericArgument::Type(inner)) = a.args.first() {
                if last(inner).is_some_and(|s| s.ident == "ReadSignal") {
                    return Returns::ReadSignal;
                }
            }
        }
    }
    Returns::Other
}

fn render_ret(output: &syn::ReturnType) -> String {
    match output {
        syn::ReturnType::Default => "()".into(),
        syn::ReturnType::Type(_, ty) => ty
            .to_token_stream()
            .to_string()
            .replace(" < ", "<")
            .replace(" <", "<")
            .replace("< ", "<")
            .replace(" >", ">")
            .replace(" :: ", "::")
            .replace(" ,", ","),
    }
}

fn array_elem(ty: &syn::Type) -> Option<Id> {
    match ty {
        syn::Type::Array(a) => type_id(&a.elem),
        _ => None,
    }
}

/// `pub const NAME: [Elem; …]` in a token stream (a `macro_rules!` body).
fn macro_consts(
    stream: proc_macro2::TokenStream,
    at: (&Id, &str),
    out: &mut Vec<ConstSite>,
    seen: &mut usize,
) {
    use proc_macro2::TokenTree;
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    for (i, t) in tokens.iter().enumerate() {
        if let TokenTree::Group(g) = t {
            macro_consts(g.stream(), at, out, seen);
        }
        let ident = |k: usize, want: Option<&str>| match tokens.get(i + k) {
            Some(TokenTree::Ident(id)) if want.is_none_or(|w| id == w) => Some(id.clone()),
            _ => None,
        };
        let (Some(_), Some(_), Some(n)) = (
            ident(0, Some("pub")),
            ident(1, Some("const")),
            ident(2, None),
        ) else {
            continue;
        };
        *seen += 1;
        if !matches!(tokens.get(i + 3), Some(TokenTree::Punct(p)) if p.as_char() == ':') {
            continue;
        }
        let Some(TokenTree::Group(g)) = tokens.get(i + 4) else {
            continue;
        };
        if g.delimiter() != proc_macro2::Delimiter::Bracket {
            continue;
        }
        let inner: Vec<TokenTree> = g.stream().into_iter().collect();
        if let (Some(TokenTree::Ident(elem)), Some(TokenTree::Punct(p))) =
            (inner.first(), inner.get(1))
        {
            if p.as_char() == ';' {
                out.push(ConstSite {
                    context: at.0.clone(),
                    owner: None,
                    name: n.to_string(),
                    elem: vec![elem.to_string()],
                    in_macro: true,
                    file: at.1.to_owned(),
                    line: n.span().start().line,
                });
            }
        }
    }
}

/// Record the residue facts of one module item (called by
/// [`Index::add_source`] for every item of every production module, nested
/// inline modules included).
pub fn collect(out: &mut Facts, context: &Id, file: &str, item: &syn::Item) {
    match item {
        syn::Item::Impl(i) if production(&i.attrs) && i.trait_.is_none() => {
            let Some(self_ty) = type_id(&i.self_ty) else {
                return;
            };
            for member in &i.items {
                match member {
                    syn::ImplItem::Fn(f) if production(&f.attrs) && public(&f.vis) => {
                        let by_ref = f
                            .sig
                            .receiver()
                            .is_some_and(|r| r.reference.is_some() && r.mutability.is_none());
                        if !by_ref {
                            continue;
                        }
                        out.methods.push(MethodSite {
                            context: context.clone(),
                            self_ty: self_ty.clone(),
                            name: f.sig.ident.to_string(),
                            ret: render_ret(&f.sig.output),
                            returns: returns(&f.sig.output),
                            file: file.to_owned(),
                            line: f.sig.ident.span().start().line,
                        });
                    }
                    syn::ImplItem::Const(c) if production(&c.attrs) && public(&c.vis) => {
                        out.pub_consts += 1;
                        if let Some(elem) = array_elem(&c.ty) {
                            out.consts.push(ConstSite {
                                context: context.clone(),
                                owner: Some(self_ty.clone()),
                                name: c.ident.to_string(),
                                elem,
                                in_macro: false,
                                file: file.to_owned(),
                                line: c.ident.span().start().line,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
        syn::Item::Trait(t) if production(&t.attrs) && public(&t.vis) => {
            let self_ty: Id = vec![t.ident.to_string()];
            for member in &t.items {
                let syn::TraitItem::Fn(f) = member else {
                    continue;
                };
                if !production(&f.attrs) {
                    continue;
                }
                let by_ref = f
                    .sig
                    .receiver()
                    .is_some_and(|r| r.reference.is_some() && r.mutability.is_none());
                if !by_ref {
                    continue;
                }
                out.trait_methods.push(MethodSite {
                    context: context.clone(),
                    self_ty: self_ty.clone(),
                    name: f.sig.ident.to_string(),
                    ret: render_ret(&f.sig.output),
                    returns: returns(&f.sig.output),
                    file: file.to_owned(),
                    line: f.sig.ident.span().start().line,
                });
            }
        }
        syn::Item::Const(c) if production(&c.attrs) && public(&c.vis) => {
            out.pub_consts += 1;
            if let Some(elem) = array_elem(&c.ty) {
                out.consts.push(ConstSite {
                    context: context.clone(),
                    owner: None,
                    name: c.ident.to_string(),
                    elem,
                    in_macro: false,
                    file: file.to_owned(),
                    line: c.ident.span().start().line,
                });
            }
        }
        syn::Item::Macro(m) if production(&m.attrs) && m.mac.path.is_ident("macro_rules") => {
            macro_consts(
                m.mac.tokens.clone(),
                (context, file),
                &mut out.consts,
                &mut out.pub_consts,
            );
        }
        syn::Item::Struct(s) if production(&s.attrs) => {
            let owner = child(context, &s.ident.to_string());
            let tuple = matches!(s.fields, syn::Fields::Unnamed(_));
            for (k, f) in s.fields.iter().enumerate() {
                out.fields.push(FieldSite {
                    owner: owner.clone(),
                    name: f
                        .ident
                        .as_ref()
                        .map_or_else(|| k.to_string(), ToString::to_string),
                    ty: type_id(&f.ty),
                    public: public(&f.vis),
                    tuple,
                    file: file.to_owned(),
                    line: s.ident.span().start().line,
                });
            }
        }
        syn::Item::Mod(m) if production(&m.attrs) => {
            out.modules.push(ModSite {
                id: child(context, &m.ident.to_string()),
                public: public(&m.vis),
                file: file.to_owned(),
                line: m.ident.span().start().line,
            });
        }
        _ => {}
    }
}

// ── the source scan (A25b) ─────────────────────────────────────────────────

/// Lines of `text` that spell a `MaybeSignal` arm path (1-based, one per
/// occurrence).
pub fn arm_paths(text: &str) -> Vec<usize> {
    let needle = "MaybeSignal::";
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(needle) {
        let start = from + at + needle.len();
        let rest = &text[start..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let before_ok = text[..from + at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if before_ok && MAYBE_SIGNAL_ARMS.contains(&&rest[..end]) {
            out.push(text[..start].matches('\n').count() + 1);
        }
        from = start;
    }
    out
}

/// The workspace roots the arm-path scan reads (every `.rs` file under
/// them), and the one tree it skips (the defining crate's source).
pub const SCAN_ROOTS: &[&str] = &[
    "crates", "tests", "examples", "src", "xtask", "tools", "fuzz",
];
/// The defining crate's source, where the arms live.
pub const SIGNALS_SRC: &str = "crates/openapp-signals/src";

/// Every arm-path occurrence outside [`SIGNALS_SRC`], as findings.
pub fn arm_path_scan(root: &Path) -> Vec<Finding> {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let leaf = p.file_name().and_then(|f| f.to_str()).unwrap_or("");
            if p.is_dir() {
                if leaf != "target" && !leaf.starts_with('.') {
                    walk(&p, out);
                }
            } else if leaf.ends_with(".rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    for r in SCAN_ROOTS {
        walk(&root.join(r), &mut files);
    }
    let mut out = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(root)
            .unwrap_or(&f)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with(SIGNALS_SRC) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        for line in arm_paths(&text) {
            out.push(Finding { file: rel.clone(), line, item: "MaybeSignal".into(),
                why: "spells a `MaybeSignal` arm path: the repr is private; build with `.into()`, `MaybeSignal::value` / `signal` / `derived` or `map`".into() });
        }
    }
    out
}

// ── the census ─────────────────────────────────────────────────────────────

/// The residue census.
#[derive(Debug, Default)]
pub struct ResidueCensus {
    /// A25b: MaybeSignal's shape and the arm-path sites.
    pub maybe_signal: Vec<Finding>,
    /// A26: reachable `#[non_exhaustive]` tuple structs with a public field.
    pub representation: Vec<Finding>,
    /// A8: `TraceRecord::origin_window`'s type.
    pub trace_origin: Vec<Finding>,
    /// A38: ungated `test_support` modules and public `platform_bridge` modules.
    pub cfg_surface: Vec<Finding>,
    /// A13: reachable `pub const` arrays of a reachable enum.
    pub enum_arrays: Vec<Finding>,
    /// A40: accessor naming, every crate.
    pub naming: Vec<Finding>,
    /// A29: a reachable signature that names a std sync primitive (`Mutex`, `Condvar`, `RwLock`).
    pub sync_seams: Vec<Finding>,
    /// Non-vacuity: reachable `&self` methods inspected.
    pub methods: usize,
    /// Non-vacuity: production `pub const`s read (arrays or not).
    pub arrays: usize,
    /// Non-vacuity: reachable tuple structs inspected (A26).
    pub newtypes: usize,
}

impl ResidueCensus {
    /// Every arm with its label.
    pub fn arms(&self) -> [(&'static str, &[Finding]); 7] {
        [
            ("A25b opaque MaybeSignal", &self.maybe_signal),
            ("A26 newtype representation", &self.representation),
            ("A8 trace origin", &self.trace_origin),
            ("A38 cfg surface", &self.cfg_surface),
            ("A13 enum arrays", &self.enum_arrays),
            ("A40 accessor naming", &self.naming),
            ("A29 sync seams", &self.sync_seams),
        ]
    }
    /// Every finding.
    pub fn all(&self) -> impl Iterator<Item = &Finding> {
        self.arms().into_iter().flat_map(|(_, l)| l.iter())
    }
}

fn finding(file: &str, line: usize, item: String, why: impl Into<String>) -> Finding {
    Finding {
        file: file.to_owned(),
        line,
        item,
        why: why.into(),
    }
}

/// The conversions of the signal handle tier, not accessors (A40).
fn conversion(name: &str) -> bool {
    name == "read_only" || name.starts_with("upgrade")
}

/// Run every residue arm. `public` is the union of every workspace crate's
/// own public surface (`Index::crate_public`); `arm_paths` is
/// [`arm_path_scan`]'s result.
pub fn residue_census(
    index: &Index,
    surface: &dyn Surface,
    public: &BTreeSet<Id>,
    arm_sites: &[Finding],
) -> ResidueCensus {
    let facts = &index.residue;
    let reachable = surface.reachable();
    let fields_of = |owner: &Id| {
        facts
            .fields
            .iter()
            .filter(|f| &f.owner == owner)
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut c = ResidueCensus::default();

    // A25b.
    let ms = maybe_signal_id();
    match index.shapes_of(&ms).next() {
        None => c.maybe_signal.push(finding("crates/openapp-signals/src/maybe_signal.rs", 1, name(&ms), "no MaybeSignal definition")),
        Some(s) if s.kind == Kind::Enum => c.maybe_signal.push(finding(&s.file, s.line, name(&ms),
            "an enum: every arm and its payload type (`Rc<dyn Fn() -> T>`, the projection pair) is public representation; make it a struct over a private repr")),
        Some(s) => {
            if fields_of(&ms).iter().any(|f| f.public) || s.fields == 0 {
                c.maybe_signal.push(finding(&s.file, s.line, name(&ms), "a struct whose repr is not a private field"));
            }
        }
    }
    for id in reachable
        .iter()
        .filter(|id| id.last().is_some_and(|l| l == "MappedProjection"))
    {
        c.maybe_signal.push(finding(
            "crates/openapp-signals/src/maybe_signal.rs",
            1,
            name(id),
            "the projection payload is umbrella-reachable: it is MaybeSignal's representation",
        ));
    }
    c.maybe_signal.extend(arm_sites.iter().cloned());

    // A26: every reachable `#[non_exhaustive]` tuple struct with a pub field.
    let tuples: BTreeSet<&Id> = facts
        .fields
        .iter()
        .filter(|f| f.tuple && reachable.contains(&f.owner))
        .map(|f| &f.owner)
        .collect();
    for owner in tuples {
        c.newtypes += 1;
        let Some(s) = index
            .shapes_of(owner)
            .find(|s| s.kind == Kind::Struct && s.non_exhaustive)
        else {
            continue;
        };
        if fields_of(owner).iter().any(|f| f.public) {
            c.representation.push(finding(&s.file, s.line, name(owner),
                "#[non_exhaustive] already forbids the literal, so the pub field only publishes the representation (`.0`): make it private and read it through a `const fn`"));
        }
    }

    // A8.
    let tr = trace_record_id();
    match fields_of(&tr)
        .into_iter()
        .find(|f| f.name == "origin_window")
    {
        None => c.trace_origin.push(finding(
            "crates/openapp-trace/src/owned.rs",
            1,
            format!("{}::origin_window", name(&tr)),
            "no `origin_window` field on TraceRecord",
        )),
        Some(f) => {
            let module = tr[..tr.len() - 1].to_vec();
            let target = f.ty.as_ref().and_then(|t| surface.resolve(&module, t));
            let opaque = target.as_ref().is_some_and(|t| {
                t.first().is_some_and(|k| k == "openapp_trace")
                    && index
                        .shapes_of(t)
                        .any(|s| s.kind == Kind::Struct && s.fields > 0)
                    && fields_of(t).iter().all(|g| !g.public)
            });
            if !opaque {
                let written =
                    f.ty.as_ref()
                        .map_or_else(|| "a non-path type".to_owned(), name);
                c.trace_origin.push(finding(&f.file, f.line, format!("{}::origin_window", name(&tr)),
                    format!("typed `{written}`: the origin is a raw window id; type it by a trace-owned newtype with a private field (TraceOrigin)")));
            }
        }
    }

    // A38.
    for m in facts
        .modules
        .iter()
        .filter(|m| m.id.last().is_some_and(|l| l == "test_support"))
    {
        c.cfg_surface.push(finding(&m.file, m.line, name(&m.id), "a test_support module compiled into every build: gate it behind cfg(any(test, feature = \"__test-support\"))"));
    }
    for m in facts
        .modules
        .iter()
        .filter(|m| m.id.last().is_some_and(|l| l == "platform_bridge") && public.contains(&m.id))
    {
        c.cfg_surface.push(finding(&m.file, m.line, name(&m.id), "platform_bridge is on its crate's public surface: framework plumbing behind `__runtime-internal`, not app API"));
    }

    // A13.
    c.arrays = facts.pub_consts;
    for k in &facts.consts {
        let krate = k.context.first().cloned().unwrap_or_default();
        let enum_id = if k.in_macro {
            index
                .shapes
                .iter()
                .find(|s| {
                    s.kind == Kind::Enum
                        && s.id.first() == Some(&krate)
                        && s.name() == k.elem.last().map(String::as_str).unwrap_or("")
                })
                .map(|s| s.id.clone())
        } else {
            surface
                .resolve(&k.context, &k.elem)
                .filter(|id| index.shapes_of(id).any(|s| s.kind == Kind::Enum))
        };
        let Some(enum_id) = enum_id.filter(|id| reachable.contains(id)) else {
            continue;
        };
        let owner_ok = match (&k.owner, k.in_macro) {
            (_, true) => true,
            (Some(o), false) => surface
                .resolve(&k.context, o)
                .is_some_and(|t| reachable.contains(&t)),
            (None, false) => reachable.contains(&child(&k.context, &k.name)),
        };
        if owner_ok {
            c.enum_arrays.push(finding(&k.file, k.line, format!("{}::{}", name(&enum_id), k.name),
                format!("a pub const array of {}: its length is the variant count, so it is public API; use `pub const fn all() -> &'static [Self]`", name(&enum_id))));
        }
    }

    // A40.
    for m in &facts.methods {
        if !surface
            .resolve(&m.context, &m.self_ty)
            .is_some_and(|t| reachable.contains(&t))
        {
            continue;
        }
        c.methods += 1;
        let mut why = Vec::new();
        if m.returns == Returns::ReadSignal && !m.name.ends_with("_signal") && !conversion(&m.name)
        {
            why.push(format!(
                "returns `{}`: a signal accessor is named `<noun>_signal`",
                m.ret
            ));
        }
        if m.name.ends_with("_signal") && m.returns != Returns::ReadSignal {
            why.push(format!(
                "named `*_signal` but returns `{}`: `*_signal` is the ReadSignal accessor",
                m.ret
            ));
        }
        if (m.name.starts_with("is_") || m.name.starts_with("has_"))
            && m.returns != Returns::Bool
            && !m.name.ends_with("_signal")
        {
            why.push(format!(
                "a predicate `{}` returns `{}`, not `bool`",
                m.name, m.ret
            ));
        }
        if why.is_empty() {
            continue;
        }
        c.naming.push(finding(
            &m.file,
            m.line,
            format!("{}::{}::{}", name(&m.context), name(&m.self_ty), m.name),
            why.join("; "),
        ));
    }

    // A29: a reachable method whose return type spells a std sync primitive publishes plumbing
    // (the `(Mutex<bool>, Condvar)` settle latch) as API; the seam is a newtype with the operations
    // the caller needs.
    for m in facts.methods.iter().chain(&facts.trait_methods) {
        if !surface
            .resolve(&m.context, &m.self_ty)
            .is_some_and(|t| reachable.contains(&t))
        {
            continue;
        }
        if ["Condvar", "Mutex<", "RwLock<"]
            .iter()
            .any(|p| m.ret.contains(p))
        {
            c.sync_seams.push(finding(&m.file, m.line, format!("{}::{}::{}", name(&m.context), name(&m.self_ty), m.name),
                format!("returns `{}`: a std sync primitive in a reachable signature is plumbing published as API; return a newtype with the operations the caller needs (audit A29)", m.ret)));
        }
    }

    for list in [
        &mut c.maybe_signal,
        &mut c.representation,
        &mut c.trace_origin,
        &mut c.cfg_surface,
        &mut c.enum_arrays,
        &mut c.naming,
        &mut c.sync_seams,
    ] {
        list.sort();
        list.dedup();
    }
    c
}

/// `per crate: label N, …` for a finding list.
pub fn per_crate(list: &[Finding]) -> String {
    crate::audit_api_contracts::per_crate(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(sources: &[(&str, &str)]) -> Index {
        let mut index = Index::default();
        for (krate, source) in sources {
            index.synthetic(
                krate,
                &format!("crates/{}/src/lib.rs", krate.replace('_', "-")),
                source,
            );
        }
        index.finish(&vec!["openapp".into()]);
        index
    }

    fn items(list: &[Finding]) -> Vec<String> {
        list.iter().map(|f| f.item.clone()).collect()
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the arm-path scan names every spelled MaybeSignal arm path once per occurrence, comments included, and skips longer idents and the named constructors
    #[test]
    fn arm_path_scan_discriminates() {
        let p = |arm: &str| format!("MaybeSignal::{arm}");
        let text = format!("let a = {}(1);\n// {} reads\nlet b = {}::new(); let c = {}(x); let d = My{}(2);\nlet e = MaybeSignal::value(1); let f = {}Thing;",
            p("Static"), p("Signal"), p("Computed"), p("Mapped"), p("Static"), p("Static"));
        assert_eq!(arm_paths(&text), [1, 2, 3, 3]);
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the residue arms name an enum MaybeSignal, a reachable projection payload, Color's pub field, a raw origin field, an ungated test_support and a public platform_bridge, an enum array (impl and macro body), and the three accessor-naming rules in every crate
    #[test]
    fn residue_rules_discriminate() {
        let ix = index(&[
            ("openapp_signals", "pub mod maybe_signal { pub enum MaybeSignal<T> { A(T) } pub struct MappedProjection; } pub use maybe_signal::{MaybeSignal, MappedProjection}; pub struct ReadSignal<T>(T);"),
            ("openapp_trace", "pub mod owned { pub struct TraceRecord { pub origin_window: u64 } } pub use owned::TraceRecord;"),
            ("openapp_paint", "pub mod color { #[non_exhaustive] pub struct Color(pub u32); } pub use color::Color; #[non_exhaustive] pub struct Fine(pub u32); pub struct Open(pub u32); #[non_exhaustive] pub struct Named { pub x: u32 } #[non_exhaustive] pub struct Unseen(pub u32); pub mod test_support {} #[cfg(feature = \"__test-support\")] pub mod gated { pub mod test_support {} }"),
            ("openapp_style", "pub mod platform_bridge {} pub enum Role { A, B } impl Role { pub const ALL: [Role; 2] = [Role::A, Role::B]; pub const fn all() -> &'static [Role] { &[Role::A] } } \
                pub enum Wash { H } macro_rules! m { () => { impl Wash { pub const ALL: [Wash; 1] = [Wash::H]; } } } pub const SIZES: [u8; 2] = [1, 2]; enum Hidden { X } pub const HIDDEN: [Hidden; 1] = [Hidden::X];"),
            ("openapp_widgets", "use openapp_signals::ReadSignal; pub struct W; impl W { pub fn caret(&self) -> ReadSignal<u8> { todo!() } pub fn caret_signal(&self) -> ReadSignal<u8> { todo!() } \
                pub fn focus_signal(&self) -> Option<ReadSignal<bool>> { None } pub fn anchor_signal(&self) -> u8 { 0 } pub fn is_open(&self) -> ReadSignal<bool> { todo!() } pub fn is_ok(&self) -> bool { true } \
                pub fn read_only(&self) -> ReadSignal<u8> { todo!() } fn private(&self) -> ReadSignal<u8> { todo!() } pub fn set(&mut self) -> ReadSignal<u8> { todo!() } }"),
            ("openapp_text", "use openapp_signals::ReadSignal; pub struct P; impl P { pub fn text(&self) -> ReadSignal<u8> { todo!() } pub fn has_x(&self) -> u8 { 0 } }"),
            ("openapp", "pub use openapp_signals::{MaybeSignal, MappedProjection}; pub use openapp_trace::TraceRecord; pub use openapp_paint::{Color, Fine, Open, Named}; pub use openapp_style::{Role, Wash, SIZES}; pub use openapp_widgets::W; pub use openapp_text::P;"),
        ]);
        let arm = Finding {
            file: "crates/openapp-widgets/src/a.rs".into(),
            line: 3,
            item: "MaybeSignal".into(),
            why: "x".into(),
        };
        let c = residue_census(&ix, &ix, &ix.crate_public(), std::slice::from_ref(&arm));
        assert_eq!(
            items(&c.maybe_signal),
            [
                "openapp_signals::maybe_signal::MaybeSignal",
                "openapp_signals::maybe_signal::MappedProjection",
                "MaybeSignal"
            ],
            "{:?}",
            c.maybe_signal
        );
        assert_eq!(items(&c.representation), ["openapp_paint::Fine", "openapp_paint::color::Color"],
            "an exhaustive tuple (the literal is its constructor), a named-field struct and an unreachable newtype are not findings: {:?}", c.representation);
        assert_eq!(
            c.newtypes, 3,
            "Fine, Open and Color are read; Unseen is not reachable"
        );
        assert_eq!(
            items(&c.trace_origin),
            ["openapp_trace::owned::TraceRecord::origin_window"]
        );
        assert_eq!(
            items(&c.cfg_surface),
            [
                "openapp_paint::test_support",
                "openapp_style::platform_bridge"
            ],
            "a gated test_support is outside the app API"
        );
        assert_eq!(
            items(&c.enum_arrays),
            ["openapp_style::Role::ALL", "openapp_style::Wash::ALL"],
            "an integer array and an unreachable enum's are not findings: {:?}",
            c.enum_arrays
        );
        assert_eq!(
            items(&c.naming),
            [
                "openapp_text::P::has_x",
                "openapp_text::P::text",
                "openapp_widgets::W::anchor_signal",
                "openapp_widgets::W::caret",
                "openapp_widgets::W::is_open"
            ],
            "one arm over every crate (was: a widgets half and a proposal half): {:?}",
            c.naming
        );
        assert!(c.naming.iter().any(|f| f.item.ends_with("is_open")
            && f.why.contains("_signal")
            && f.why.contains("not `bool`")));

        let fixed = index(&[
            ("openapp_signals", "pub mod maybe_signal { pub struct MaybeSignal<T>(Repr<T>); pub(crate) enum Repr<T> { A(T) } pub(crate) struct MappedProjection; } pub use maybe_signal::MaybeSignal;"),
            ("openapp_trace", "pub mod owned { pub struct TraceOrigin(u64); pub struct TraceRecord { pub origin_window: TraceOrigin } } pub use owned::{TraceRecord, TraceOrigin};"),
            ("openapp_paint", "pub mod color { #[non_exhaustive] pub struct Color(u32); } pub use color::Color;"),
            ("openapp", "pub use openapp_signals::MaybeSignal; pub use openapp_trace::{TraceRecord, TraceOrigin}; pub use openapp_paint::Color;"),
        ]);
        let c = residue_census(&fixed, &fixed, &fixed.crate_public(), &[]);
        assert!(
            c.maybe_signal.is_empty() && c.trace_origin.is_empty() && c.representation.is_empty(),
            "{:?} {:?} {:?}",
            c.maybe_signal,
            c.trace_origin,
            c.representation
        );
    }

    // API residue census: the live umbrella has no residue finding in any arm
    // (A25b, A26, A8, A38, A13, A40 in every crate).
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=cargo xtask audit-api-shape's residue census reports no finding in any arm on the live workspace
    #[test]
    fn the_live_umbrella_has_no_residue_findings() {
        let root = crate::walk::resolve_workspace_root();
        let index = Index::workspace(&root);
        assert!(index.errors.is_empty(), "{:?}", index.errors);
        let c = residue_census(&index, &index, &index.crate_public(), &arm_path_scan(&root));
        assert!(
            c.methods > 500 && c.arrays > 200 && c.newtypes > 5,
            "non-vacuity: {} methods, {} pub consts, {} newtypes",
            c.methods,
            c.arrays,
            c.newtypes
        );
        let all: Vec<_> = c.all().map(Finding::render).collect();
        assert!(
            all.is_empty(),
            "API residue census: {}:\n{}",
            c.arms()
                .iter()
                .map(|(n, l)| format!("{n} {}", l.len()))
                .collect::<Vec<_>>()
                .join(", "),
            all.join("\n")
        );
    }
}
