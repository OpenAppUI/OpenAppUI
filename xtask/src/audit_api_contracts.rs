//! API heat 3, lane P — the contract census `cargo xtask audit-api-shape`
//! runs beside the P1 / P2 shape rules: what an umbrella-reachable fn SAYS
//! about panicking against what its body DOES, the part-style builders that
//! reject a field of their own parameter at runtime, and who may mint a
//! `WidgetId`.
//!
//! The surface and the cfg rule are the shape census's (`Index` and the
//! `Surface` the w6-10 graph or the xtask resolver provides): `cfg(test)`
//! and the `__test-support` / `__runtime-internal` worlds are outside the app
//! API, `#[doc(hidden)]` alone exempts nothing.
//!
//! ## A31 — the panic contract
//!
//! A REACHABLE FN is a production `pub fn` the umbrella reaches (a free fn
//! whose definition is reachable), a `pub fn` of an inherent impl whose self
//! type is reachable, or a provided method of a reachable trait. Trait-impl
//! methods are out: their contract is the trait's.
//!
//! * A PANIC PATH is, in the fn's own block, an `assert!` / `assert_eq!` /
//!   `assert_ne!` / `panic!` / `unreachable!` / `todo!` / `unimplemented!`
//!   invocation or an `.unwrap()` / `.expect(..)` call. `debug_assert*` is
//!   not (it is compiled out of a release build); nested items, closures and
//!   async blocks are not walked (their bodies run later, under another
//!   fn's contract). The walk is shallow: a panic one call down is the
//!   callee's contract.
//! * A PANIC CLAIM is a `# Panics` rustdoc heading, or a rustdoc line that
//!   starts `Panics` (`Panics if …`, `Panics when …`).
//! * **docs (a)** — a claim is ENFORCED when the fn's block has a panic
//!   path, a panic path inside one of its closures (`unwrap_or_else(||
//!   panic!(..))`), an index expression (`self.starts[i]`), or a direct call
//!   (`f(..)`, `self.f(..)`, `Self::f(..)`, `T::f(..)`, matched by name, or
//!   `self.field.f(..)` on a facade over a same-named type) of a fn that panics or whose own claim is enforced: a
//!   delegating fn may state its callee's contract. A claim that is not
//!   enforced is a finding (the doc is false). The name match only ever
//!   lets a claim stand, never makes one up.
//! * **docs (b)** — a panic path in the fn's own block (not in a closure,
//!   not an index) under a doc with no claim is a finding (the panic is
//!   undocumented).
//!
//! ## A31 — runtime part-field rejections
//!
//! A PART-STYLE BUILDER is a reachable fn with a parameter whose type is a
//! part kind (a path ending in `Style`). A REJECTION is an assert in its
//! block whose condition is `<that parameter>.<field>….is_none()`: the
//! builder accepts the kind and refuses one of its fields when the app runs.
//! Every rejection is a finding: a part without that field takes a kind
//! without that field, so the refusal is a compile error.
//!
//! ## A35 — `WidgetId` minting
//!
//! * **umbrella** — `WidgetId::from_raw` is a reachable fn: a finding (an app
//!   can forge an id that aliases a live arena slot).
//! * **call** — a production call to `WidgetId::from_raw` (any spelling that
//!   resolves to it, rustdoc examples included) is a finding: production
//!   code reaches an id through the arena or through the runtime door
//!   `openapp_geo::__runtime`, and `from_raw` is the `__test-support` fixture
//!   door only.
//! * **door** — a production call into `openapp_geo::__runtime` from a file
//!   that `tests/misc_13/widget_id_mint_sites.txt` does not register is a
//!   finding; a registry line whose file does not call the door (or is
//!   listed twice, or carries no reason) is a finding.
//! * **marker** — a `widget-id-forge-` `ok` marker comment anywhere under
//!   `crates/`, `tests/` or `examples/` is a finding: the marker was the
//!   per-site waiver of the public door, and the door is gone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::audit_api_shape::{crate_label, name, production, Finding, Index, Surface};

/// A definition path: `[crate, module…, item]`.
pub type Id = Vec<String>;

/// The registry of files that may call the runtime minting door.
pub const MINT_SITES: &str = "tests/misc_13/widget_id_mint_sites.txt";

/// Where `API_CENSUS_OUT` writes the contract census artefact.
pub const ARTEFACT_DIR: &str = "docs/build/style-axes/reports/api-heat3";

/// The forge-waiver marker, spelled in two halves so this file is not a hit.
pub fn forge_marker() -> String {
    ["widget-id-forge", "-ok"].concat()
}

/// A direct call of the fn's block, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Callee {
    /// `f(..)`.
    Free(String),
    /// `self.f(..)` or `Self::f(..)`.
    SelfMethod(String),
    /// `self.field.f(..)` (matched only on a same-named wrapped type).
    FieldMethod(String),
    /// `…::T::f(..)`: (`T`, `f`).
    Path(String, String),
}

/// Where a recorded fn sits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FnKind {
    /// A free `fn`.
    Free,
    /// A method of an inherent impl; the self type as written.
    Inherent(Id),
    /// A method of a trait impl.
    TraitImpl,
    /// A provided method of a trait declared in the same module.
    TraitDefault(String),
}

/// One production fn of the workspace.
#[derive(Clone, Debug)]
pub struct FnSite {
    /// The module it is declared in.
    pub context: Id,
    /// Free / inherent / trait impl / provided.
    pub kind: FnKind,
    /// The fn name.
    pub name: String,
    /// Plain `pub` (a trait's provided method counts as public).
    pub public: bool,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line of the name.
    pub line: usize,
    /// The doc carries a panic claim.
    pub claims_panic: bool,
    /// Panic paths in the fn's own block: (line, what).
    pub panic_paths: Vec<(usize, String)>,
    /// Panic paths inside a closure or async block of the fn's block, and
    /// slice / map index expressions: they make a claim true but do not
    /// require one (docs (a) only).
    pub implicit_panics: usize,
    /// The fns the block calls directly, for a claim that names a callee's
    /// contract (docs (a) only).
    pub callees: Vec<Callee>,
    /// A parameter's type is a part kind (a path ending in `Style`).
    pub part_builder: bool,
    /// Part-field rejections: (line, `param.field`).
    pub rejections: Vec<(usize, String)>,
    /// Every path the body calls, with its line (A35: resolved by the census).
    pub calls: Vec<(usize, Id)>,
}

impl FnSite {
    /// `crate::module::Type::name`, the self type as written.
    pub fn item(&self) -> String {
        match &self.kind {
            FnKind::Inherent(ty) => format!("{}::{}::{}", name(&self.context), name(ty), self.name),
            FnKind::TraitDefault(t) => format!("{}::{t}::{}", name(&self.context), self.name),
            _ => format!("{}::{}", name(&self.context), self.name),
        }
    }
}

const PANIC_MACROS: &[&str] = &[
    "assert",
    "assert_eq",
    "assert_ne",
    "panic",
    "unreachable",
    "todo",
    "unimplemented",
];

fn doc_text(attrs: &[syn::Attribute]) -> Vec<String> {
    let mut out = Vec::new();
    for a in attrs {
        if let syn::Meta::NameValue(n) = &a.meta {
            if n.path.is_ident("doc") {
                if let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) = &n.value
                {
                    out.extend(s.value().lines().map(|l| l.trim().to_owned()));
                }
            }
        }
    }
    out
}

/// A `# Panics` heading or a line that starts `Panics`.
pub fn claims_panic(doc: &[String]) -> bool {
    doc.iter().any(|l| {
        let heading = l.trim_start_matches('#').trim();
        (l.starts_with('#') && heading == "Panics")
            || l.starts_with("Panics ")
            || l.starts_with("**Panics")
    })
}

fn path_id(path: &syn::Path) -> Id {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}

/// The fn's parameters whose type is a part kind (a path ending in `Style`).
fn style_params(sig: &syn::Signature) -> BTreeSet<String> {
    sig.inputs
        .iter()
        .filter_map(|arg| match arg {
            syn::FnArg::Typed(t) => {
                let syn::Pat::Ident(ident) = t.pat.as_ref() else {
                    return None;
                };
                let ty = match t.ty.as_ref() {
                    syn::Type::Reference(r) => r.elem.as_ref(),
                    other => other,
                };
                let syn::Type::Path(p) = ty else { return None };
                p.path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident.to_string().ends_with("Style"))
                    .then(|| ident.ident.to_string())
            }
            syn::FnArg::Receiver(_) => None,
        })
        .collect()
}

/// `param.field….is_none()` with `param` one of `params`: `Some("param.field…")`.
fn rejection(cond: &syn::Expr, params: &BTreeSet<String>) -> Option<String> {
    let syn::Expr::MethodCall(m) = cond else {
        return None;
    };
    if m.method != "is_none" || !m.args.is_empty() {
        return None;
    }
    let mut fields = Vec::new();
    let mut receiver = m.receiver.as_ref();
    while let syn::Expr::Field(f) = receiver {
        if let syn::Member::Named(n) = &f.member {
            fields.push(n.to_string());
        }
        receiver = f.base.as_ref();
    }
    let syn::Expr::Path(p) = receiver else {
        return None;
    };
    let root = p.path.get_ident()?.to_string();
    if fields.is_empty() || !params.contains(&root) {
        return None;
    }
    fields.reverse();
    Some(format!("{root}.{}", fields.join(".")))
}

struct Body<'a> {
    params: &'a BTreeSet<String>,
    panics: Vec<(usize, String)>,
    implicit: usize,
    callees: Vec<Callee>,
    rejections: Vec<(usize, String)>,
    calls: Vec<(usize, Id)>,
    /// Inside a closure / async block: calls are still recorded (A35 reads
    /// all production code), panic paths are not (their contract is later).
    deferred: usize,
}

impl<'ast> syn::visit::Visit<'ast> for Body<'_> {
    fn visit_item(&mut self, _: &'ast syn::Item) {}
    fn visit_expr_closure(&mut self, c: &'ast syn::ExprClosure) {
        self.deferred += 1;
        syn::visit::visit_expr_closure(self, c);
        self.deferred -= 1;
    }
    fn visit_expr_async(&mut self, a: &'ast syn::ExprAsync) {
        self.deferred += 1;
        syn::visit::visit_expr_async(self, a);
        self.deferred -= 1;
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let Some(last) = mac.path.segments.last() else {
            return;
        };
        let ident = last.ident.to_string();
        let line = last.ident.span().start().line;
        // The arguments of a call-shaped macro are expressions: walk them
        // (an `assert!(x.unwrap() > 0)`, a `vec![id.raw()]`, a
        // `format!("{}", WidgetId::from_raw(n))` is still code).
        let args = syn::parse::Parser::parse2(
            syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated,
            mac.tokens.clone(),
        );
        if self.deferred > 0 && PANIC_MACROS.contains(&ident.as_str()) {
            self.implicit += 1;
        }
        if self.deferred == 0 && PANIC_MACROS.contains(&ident.as_str()) {
            self.panics.push((line, format!("{ident}!")));
            if ident == "assert" {
                if let Some(cond) = args.as_ref().ok().and_then(|a| a.first()) {
                    if let Some(field) = rejection(cond, self.params) {
                        self.rejections.push((line, field));
                    }
                }
            }
        }
        if let Ok(args) = args {
            for e in &args {
                self.visit_expr(e);
            }
        }
    }
    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        let panics = (m.method == "unwrap" && m.args.is_empty())
            || (m.method == "expect" && m.args.len() == 1);
        if panics && self.deferred == 0 {
            self.panics
                .push((m.method.span().start().line, format!(".{}()", m.method)));
        }
        if panics && self.deferred > 0 {
            self.implicit += 1;
        }
        let is_self = |e: &syn::Expr| matches!(e, syn::Expr::Path(p) if p.path.is_ident("self"));
        match m.receiver.as_ref() {
            r if is_self(r) => self.callees.push(Callee::SelfMethod(m.method.to_string())),
            syn::Expr::Field(f) if is_self(&f.base) => {
                self.callees.push(Callee::FieldMethod(m.method.to_string()))
            }
            _ => {}
        }
        syn::visit::visit_expr_method_call(self, m);
    }
    fn visit_expr_index(&mut self, i: &'ast syn::ExprIndex) {
        self.implicit += 1;
        syn::visit::visit_expr_index(self, i);
    }
    fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
        if let syn::Expr::Path(p) = c.func.as_ref() {
            let segs: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            // A one-segment callee is a path too (`use …::widget_id; widget_id(n)`);
            // longer paths are recorded by `visit_expr_path`.
            if let [f] = segs.as_slice() {
                let line = p
                    .path
                    .segments
                    .last()
                    .map_or(0, |s| s.ident.span().start().line);
                self.calls.push((line, vec![f.clone()]));
            }
            match segs.as_slice() {
                [f] => self.callees.push(Callee::Free(f.clone())),
                [.., t, f] if t == "Self" => self.callees.push(Callee::SelfMethod(f.clone())),
                [.., t, f] => self.callees.push(Callee::Path(t.clone(), f.clone())),
                [] => {}
            }
        }
        syn::visit::visit_expr_call(self, c);
    }
    fn visit_expr_path(&mut self, p: &'ast syn::ExprPath) {
        if p.qself.is_none() && p.path.segments.len() > 1 {
            let line = p
                .path
                .segments
                .last()
                .map_or(0, |s| s.ident.span().start().line);
            self.calls.push((line, path_id(&p.path)));
        }
        syn::visit::visit_expr_path(self, p);
    }
}

/// Record one fn: `at` is its (module, workspace-relative file).
fn record(
    out: &mut Vec<FnSite>,
    at: (&Id, &str),
    kind: FnKind,
    public: bool,
    attrs: &[syn::Attribute],
    sig: &syn::Signature,
    block: &syn::Block,
) {
    let (context, file) = at;
    let params = style_params(sig);
    let mut body = Body {
        params: &params,
        panics: Vec::new(),
        implicit: 0,
        callees: Vec::new(),
        rejections: Vec::new(),
        calls: Vec::new(),
        deferred: 0,
    };
    syn::visit::Visit::visit_block(&mut body, block);
    let line = sig.ident.span().start().line;
    out.push(FnSite {
        context: context.clone(),
        kind,
        name: sig.ident.to_string(),
        public,
        file: file.to_owned(),
        line,
        claims_panic: claims_panic(&doc_text(attrs)),
        panic_paths: body.panics,
        implicit_panics: body.implicit,
        callees: body.callees,
        part_builder: !params.is_empty(),
        rejections: body.rejections,
        calls: body.calls,
    });
}

fn self_path(ty: &syn::Type) -> Option<Id> {
    match ty {
        syn::Type::Path(p) if p.qself.is_none() => Some(path_id(&p.path)),
        _ => None,
    }
}

/// Record the production fns of one module item (called by
/// [`Index::add_source`] for every item of every production module).
pub fn collect(out: &mut Vec<FnSite>, context: &Id, file: &str, item: &syn::Item) {
    let public = |vis: &syn::Visibility| matches!(vis, syn::Visibility::Public(_));
    match item {
        syn::Item::Fn(f) if production(&f.attrs) => record(
            out,
            (context, file),
            FnKind::Free,
            public(&f.vis),
            &f.attrs,
            &f.sig,
            &f.block,
        ),
        syn::Item::Impl(i) if production(&i.attrs) => {
            let kind = match (&i.trait_, self_path(&i.self_ty)) {
                (Some(_), _) => FnKind::TraitImpl,
                (None, Some(ty)) => FnKind::Inherent(ty),
                (None, None) => return,
            };
            for member in &i.items {
                if let syn::ImplItem::Fn(f) = member {
                    if production(&f.attrs) {
                        record(
                            out,
                            (context, file),
                            kind.clone(),
                            public(&f.vis),
                            &f.attrs,
                            &f.sig,
                            &f.block,
                        );
                    }
                }
            }
        }
        syn::Item::Trait(t) if production(&t.attrs) => {
            for member in &t.items {
                if let syn::TraitItem::Fn(f) = member {
                    if let (true, Some(block)) = (production(&f.attrs), &f.default) {
                        record(
                            out,
                            (context, file),
                            FnKind::TraitDefault(t.ident.to_string()),
                            public(&t.vis),
                            &f.attrs,
                            &f.sig,
                            block,
                        );
                    }
                }
            }
        }
        _ => {}
    }
}

/// Whether the umbrella reaches `site` (see the module doc).
pub fn reachable(site: &FnSite, surface: &dyn Surface) -> bool {
    if !site.public {
        return false;
    }
    match &site.kind {
        FnKind::Free => {
            let mut id = site.context.clone();
            id.push(site.name.clone());
            surface.reachable().contains(&id)
        }
        FnKind::Inherent(ty) => surface
            .resolve(&site.context, ty)
            .is_some_and(|t| surface.reachable().contains(&t)),
        FnKind::TraitDefault(t) => {
            let mut id = site.context.clone();
            id.push(t.clone());
            surface.reachable().contains(&id)
        }
        FnKind::TraitImpl => false,
    }
}

/// The A31 / A35 census.
#[derive(Debug, Default)]
pub struct ContractCensus {
    /// Reachable fns inspected (non-vacuity).
    pub inspected: usize,
    /// docs (a): a panic claim over a body with no panic path.
    pub false_claims: Vec<Finding>,
    /// docs (b): a panic path under a doc with no claim.
    pub undocumented: Vec<Finding>,
    /// Part-style builders inspected (non-vacuity).
    pub builders: usize,
    /// Runtime rejections of a part-kind field.
    pub rejections: Vec<Finding>,
    /// A35 umbrella / call / door / marker findings.
    pub minting: Vec<Finding>,
}

impl ContractCensus {
    /// Every finding, in arm order.
    pub fn all(&self) -> impl Iterator<Item = &Finding> {
        self.false_claims
            .iter()
            .chain(&self.undocumented)
            .chain(&self.rejections)
            .chain(&self.minting)
    }
}

/// One registry line: `FILE  reason…`.
#[derive(Clone, Debug)]
pub struct MintSite {
    /// Workspace-relative file that may call the runtime door.
    pub file: String,
    /// Why that file mints.
    pub reason: String,
    /// 1-based registry line.
    pub line: usize,
}

/// Parse the mint-site registry; `#` and blank lines are skipped.
pub fn parse_mint_sites(text: &str) -> Vec<MintSite> {
    text.lines()
        .enumerate()
        .filter_map(|(n, raw)| {
            let l = raw.trim();
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            let mut parts = l.splitn(2, char::is_whitespace);
            let file = parts.next().unwrap_or("").to_owned();
            let reason = parts.next().unwrap_or("").trim().to_owned();
            Some(MintSite {
                file,
                reason,
                line: n + 1,
            })
        })
        .collect()
}

/// One text hit of the A35 source scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanHit {
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// A forge-waiver marker (`true`) or a rustdoc line that calls
    /// `WidgetId::from_raw(` (`false`).
    pub marker: bool,
}

/// The A35 text scan of `root`: every forge-waiver marker under `crates/`,
/// `tests/` and `examples/`, and every rustdoc line (`///`, `//!`) under a
/// `crates/*/src` tree that calls `WidgetId::from_raw(` (an example an app
/// copies; a prose mention names it without the call).
pub fn source_scan(root: &Path) -> Vec<ScanHit> {
    fn walk(dir: &Path, root: &Path, marker: &str, out: &mut Vec<ScanHit>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if path.is_dir() {
                if !matches!(file, "target" | ".git") {
                    walk(&path, root, marker, out);
                }
            } else if file.ends_with(".rs") {
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let src = rel.starts_with("crates/") && rel.split('/').nth(2) == Some("src");
                for (i, l) in text.lines().enumerate() {
                    if l.contains(marker) {
                        out.push(ScanHit {
                            file: rel.clone(),
                            line: i + 1,
                            marker: true,
                        });
                    }
                    let doc = l.trim_start();
                    if src
                        && (doc.starts_with("///") || doc.starts_with("//!"))
                        && doc.contains("WidgetId::from_raw(")
                    {
                        out.push(ScanHit {
                            file: rel.clone(),
                            line: i + 1,
                            marker: false,
                        });
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    let marker = forge_marker();
    for dir in ["crates", "tests", "examples"] {
        walk(&root.join(dir), root, &marker, &mut out);
    }
    out
}

/// The crate that defines `WidgetId` and its runtime door module.
const GEO: &str = "openapp_geo";

fn self_type(site: &FnSite) -> Option<&str> {
    match &site.kind {
        FnKind::Inherent(ty) => ty.last().map(String::as_str),
        _ => None,
    }
}

/// Whether `callee`, written in `caller`, can name `target` (by name: the
/// relaxation is one-sided, it only lets a claim stand).
fn names(caller: &FnSite, callee: &Callee, target: &FnSite) -> bool {
    let same_crate = caller.context.first() == target.context.first();
    match callee {
        Callee::Free(f) => same_crate && target.kind == FnKind::Free && &target.name == f,
        Callee::SelfMethod(f) => {
            same_crate
                && &target.name == f
                && matches!(target.kind, FnKind::Inherent(_) | FnKind::TraitDefault(_))
                && (self_type(caller).is_none()
                    || self_type(target).is_none()
                    || self_type(caller) == self_type(target))
        }
        // The facade pattern: `self.inner.f(..)` on a wrapper named like the
        // wrapped type (`openapp::WidgetApp` over `openapp_widget::WidgetApp`).
        Callee::FieldMethod(f) => {
            &target.name == f
                && self_type(caller).is_some()
                && self_type(caller) == self_type(target)
        }
        Callee::Path(t, f) => {
            &target.name == f
                && (self_type(target) == Some(t.as_str())
                    || target.kind == FnKind::Free && target.context.last() == Some(t))
        }
    }
}

/// The fns whose panic claim is ENFORCED: a panic path of any kind in the
/// block, or a direct call of a fn that panics (its own path, or its own
/// enforced claim — a delegating fn may state its callee's contract).
pub fn enforced(fns: &[FnSite]) -> Vec<bool> {
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, f) in fns.iter().enumerate() {
        by_name.entry(f.name.as_str()).or_default().push(i);
    }
    let mut panics: Vec<bool> = fns
        .iter()
        .map(|f| !f.panic_paths.is_empty() || f.implicit_panics > 0)
        .collect();
    let mut enforced = panics.clone();
    loop {
        let mut changed = false;
        for (i, f) in fns.iter().enumerate() {
            if enforced[i] {
                continue;
            }
            let hit = f.callees.iter().any(|c| {
                let name = match c {
                    Callee::Free(n)
                    | Callee::SelfMethod(n)
                    | Callee::FieldMethod(n)
                    | Callee::Path(_, n) => n.as_str(),
                };
                by_name.get(name).is_some_and(|ix| {
                    ix.iter()
                        .any(|&j| j != i && panics[j] && names(f, c, &fns[j]))
                })
            });
            if hit {
                enforced[i] = true;
                if f.claims_panic {
                    panics[i] = true;
                }
                changed = true;
            }
        }
        if !changed {
            return enforced;
        }
    }
}

/// What the census reads from the tree besides the source index.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// The parsed [`MINT_SITES`] registry.
    pub mint_sites: Vec<MintSite>,
    /// The [`source_scan`] hits.
    pub scan: Vec<ScanHit>,
    /// The `publish = false` workspace crates (`_` names): dev-only
    /// fixtures, no app reaches their code, so A35 / call does not read them.
    pub dev_only: BTreeSet<String>,
}

impl Tree {
    /// Read the registry, the text scan and the manifests under `root`.
    pub fn read(root: &Path) -> Result<Tree, String> {
        let mint_sites = std::fs::read_to_string(root.join(MINT_SITES))
            .map(|t| parse_mint_sites(&t))
            .map_err(|e| format!("{MINT_SITES}: {e}"))?;
        let mut dev_only = BTreeSet::new();
        let dirs = std::fs::read_dir(root.join("crates")).map_err(|e| format!("crates/: {e}"))?;
        for dir in dirs.filter_map(Result::ok) {
            let Ok(text) = std::fs::read_to_string(dir.path().join("Cargo.toml")) else {
                continue;
            };
            let Ok(table) = text.parse::<toml::Table>() else {
                return Err(format!("{}: unparsable manifest", dir.path().display()));
            };
            let Some(package) = table.get("package").and_then(toml::Value::as_table) else {
                continue;
            };
            if package.get("publish").and_then(toml::Value::as_bool) == Some(false) {
                if let Some(n) = package.get("name").and_then(toml::Value::as_str) {
                    dev_only.insert(n.replace('-', "_"));
                }
            }
        }
        Ok(Tree {
            mint_sites,
            scan: source_scan(root),
            dev_only,
        })
    }
}

/// Run the A31 / A35 census over `surface`.
pub fn contract_census(index: &Index, surface: &dyn Surface, tree: &Tree) -> ContractCensus {
    let (mint_sites, scan) = (&tree.mint_sites, &tree.scan);
    let mut c = ContractCensus::default();
    let geo: Id = vec![GEO.to_owned()];
    // The definition the crate root re-exports (`openapp_geo::widget_id::WidgetId`).
    let widget_id: Id = surface
        .resolve(&geo, &["WidgetId".to_owned()])
        .unwrap_or_else(|| vec![GEO.into(), "WidgetId".into()]);
    let door: Id = vec![GEO.to_owned(), "__runtime".to_owned()];
    let mut door_files: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let enforced = enforced(&index.fns);
    for (i, site) in index.fns.iter().enumerate() {
        if !seen.insert((site.file.clone(), site.line, site.name.clone())) {
            continue;
        }
        let finding = |line: usize, why: String| Finding {
            file: site.file.clone(),
            line,
            item: site.item(),
            why,
        };
        // A35 call / door: every production fn of a published crate, reachable or not.
        let dev_only = site
            .context
            .first()
            .is_some_and(|k| tree.dev_only.contains(k));
        for (line, path) in site.calls.iter().filter(|_| !dev_only) {
            let (prefix, last) = path.split_at(path.len() - 1);
            // The owner of the last segment, and (for a one-segment call
            // through an import) the callee itself.
            let resolved = if prefix.is_empty() {
                surface.resolve(&site.context, path)
            } else {
                surface.resolve(&site.context, prefix)
            };
            let inside_geo = site.context.first().is_some_and(|k| k == GEO);
            if last[0] == "from_raw" && resolved.as_ref() == Some(&widget_id)
                || (inside_geo
                    && prefix == ["Self"]
                    && last[0] == "from_raw"
                    && matches!(&site.kind, FnKind::Inherent(t) if t == &["WidgetId".to_owned()]))
            {
                c.minting.push(finding(*line, "production call to WidgetId::from_raw: an id comes from the arena, or through the runtime door openapp_geo::__runtime (A35 / call)".into()));
            }
            if resolved.as_ref().is_some_and(|r| r.starts_with(&door)) && !inside_geo {
                door_files.entry(site.file.clone()).or_insert(*line);
            }
        }
        if !reachable(site, surface) {
            continue;
        }
        if site.name == "from_raw"
            && matches!(&site.kind, FnKind::Inherent(t) if surface.resolve(&site.context, t).as_ref() == Some(&widget_id))
        {
            c.minting.push(finding(site.line, "WidgetId::from_raw is umbrella-reachable: an app can forge an id that aliases a live arena slot (A35 / umbrella)".into()));
        }
        c.inspected += 1;
        if site.claims_panic && !enforced[i] {
            c.false_claims.push(finding(site.line, "rustdoc claims a panic but neither the body nor a fn it calls has an assert / panic / unwrap / expect / unreachable / index path (A31 / docs (a); delete the claim)".into()));
        }
        if !site.claims_panic {
            if let Some((line, what)) = site.panic_paths.first() {
                c.undocumented.push(finding(*line, format!("{what} in a reachable fn whose rustdoc has no `# Panics` section ({} panic path(s); A31 / docs (b))", site.panic_paths.len())));
            }
        }
        c.builders += usize::from(site.part_builder);
        for (line, field) in &site.rejections {
            c.rejections.push(finding(*line, format!("part-style builder rejects `{field}` at runtime: the part takes a kind without that field (A31 / part kinds)")));
        }
    }
    let registered: BTreeSet<&str> = mint_sites.iter().map(|m| m.file.as_str()).collect();
    for (file, line) in &door_files {
        if !registered.contains(file.as_str()) {
            c.minting.push(Finding {
                file: file.clone(),
                line: *line,
                item: name(&door),
                why: format!("calls the runtime minting door outside {MINT_SITES} (A35 / door)"),
            });
        }
    }
    let mut listed = BTreeSet::new();
    for m in mint_sites {
        let premise = |why: String| Finding {
            file: MINT_SITES.into(),
            line: m.line,
            item: m.file.clone(),
            why,
        };
        if !listed.insert(m.file.as_str()) {
            c.minting
                .push(premise("registry entry is listed twice".into()));
            continue;
        }
        if m.reason.is_empty() {
            c.minting
                .push(premise("registry entry carries no reason".into()));
        }
        if !door_files.contains_key(&m.file) {
            c.minting.push(premise(
                "false premise: the file does not call openapp_geo::__runtime".into(),
            ));
        }
    }
    for hit in scan {
        c.minting.push(if hit.marker {
            Finding { file: hit.file.clone(), line: hit.line, item: forge_marker(),
                why: "forge-waiver marker: the public door it waived is gone; delete the marker (A35 / marker)".into() }
        } else {
            Finding { file: hit.file.clone(), line: hit.line, item: "WidgetId::from_raw".into(),
                why: "rustdoc example forges an id: an example takes its id from a mounted widget (A35 / call)".into() }
        });
    }
    for list in [
        &mut c.false_claims,
        &mut c.undocumented,
        &mut c.rejections,
        &mut c.minting,
    ] {
        list.sort();
        list.dedup();
    }
    c
}

/// `crate: n, …` for a list.
pub fn per_crate(list: &[Finding]) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for f in list {
        *counts.entry(crate_label(&f.file)).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The census artefact (`API_CENSUS_OUT=1`).
pub fn render_report(c: &ContractCensus) -> String {
    let mut out = String::from(
        "# API heat 3 lane P census: panic contracts, part-field rejections, WidgetId minting\n\n",
    );
    out.push_str(&format!("reachable fns inspected: {}\n\n", c.inspected));
    for (title, list) in [
        ("docs (a): false panic claims", &c.false_claims),
        ("docs (b): undocumented panic paths", &c.undocumented),
        ("part kinds: runtime field rejections", &c.rejections),
        ("A35: WidgetId minting", &c.minting),
    ] {
        out.push_str(&format!(
            "## {title} ({}; {})\n\n",
            list.len(),
            per_crate(list)
        ));
        for f in list {
            out.push_str(&f.render());
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=a panic claim stands on a direct path, an index or a delegated callee and falls alone; an undocumented direct unwrap and a part-field assert are findings
    #[test]
    fn contract_rules_discriminate() {
        let mut index = Index::default();
        index.synthetic("leaf", "crates/openapp-leaf/src/lib.rs", "pub struct PartStyle { pub padding: Option<u8> } pub struct W { v: Vec<u8> } \
            impl W { /// # Panics\n/// Out of range.\npub fn at(&self, i: usize) -> u8 { self.v[i] } \
                /// # Panics\n/// Never.\npub fn lies(&self) -> u8 { 0 } \
                /// # Panics\n/// As `at`.\npub fn via(&self) -> u8 { self.at(0) } \
                pub fn quiet(&self) -> u8 { *self.v.first().unwrap() } \
                /// # Panics\n/// If padding is set.\npub fn part_style(self, style: PartStyle) -> Self { assert!(style.padding.is_none()); self } }");
        index.synthetic(
            "umbrella",
            "crates/openapp-umbrella/src/lib.rs",
            "pub use leaf::{W, PartStyle};",
        );
        index.finish(&vec!["umbrella".into()]);
        let c = contract_census(&index, &index, &Tree::default());
        let items = |l: &[Finding]| l.iter().map(|f| f.item.clone()).collect::<Vec<_>>();
        assert_eq!(items(&c.false_claims), ["leaf::W::lies"]);
        assert_eq!(items(&c.undocumented), ["leaf::W::quiet"]);
        assert_eq!(items(&c.rejections), ["leaf::W::part_style"]);
        assert!(c.minting.is_empty(), "{:?}", c.minting);
    }

    // API heat 3 lane P census (RED until the lane lands): the live umbrella
    // has no A31 / A35 contract finding. Registered in scripts/known_red_tests.txt.
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=cargo xtask audit-api-shape's contract census reports no false or missing panic claim, no runtime part-field rejection and no WidgetId forging door on the live tree
    #[test]
    fn the_live_umbrella_has_no_contract_findings() {
        let root = crate::walk::resolve_workspace_root();
        let index = Index::workspace(&root);
        assert!(index.errors.is_empty(), "{:?}", index.errors);
        let c = contract_census(&index, &index, &Tree::read(&root).unwrap());
        let total = c.all().count();
        assert!(total == 0, "API heat 3 lane P census: {} false panic claims, {} undocumented panic paths, {} part-field rejections, {} minting findings \
            (full lists: API_CENSUS_OUT=1 cargo xtask audit-api-shape)",
            c.false_claims.len(), c.undocumented.len(), c.rejections.len(), c.minting.len());
    }
}
