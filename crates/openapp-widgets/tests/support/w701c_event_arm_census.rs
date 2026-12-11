//! Card `w7-01c` — the event-arm census (AP#15 source presence): an arm over an
//! event that no production path produces is dead.
//!
//! Everything is derived from the source; there is no list of arms or events:
//!
//! * the **corpus** is the production module tree of openapp-platform,
//!   openapp-widget and openapp-widgets, walked from each `lib.rs` through its
//!   `mod` declarations (`#[path]` honoured). Items under `cfg(test)` /
//!   `cfg(feature = "__test-support")` and `*_for_test` / `__*` fns are out; every
//!   other `cfg` — every host's `target_os` branch — is IN: the producer set is
//!   the union over the hosts;
//! * the **producers** are the fns reachable from the event loop's entries —
//!   the methods of the winit `ApplicationHandler` impl (`window_event`, the
//!   `about_to_wait` drains, …) and the runtime's `dispatch_*` doors — through
//!   calls on `self`, `Self::` / `Type::` paths, free fns and methods by name;
//! * a **produced variant** is a `UiEvent::V` a producer constructs — not a
//!   re-build inside an arm / `if let` that matched `V` (a projection of the
//!   received event into local coordinates produces nothing); a field's
//!   **domain** is the set of `T::X` values the producers put into it — read
//!   from the construction (`button: MouseButton::Left`), or from what the
//!   called fn returns (`key: translate_key(..)` → every `Key::X` its match arms
//!   return, through further calls). Anything else (a variable, a field, an
//!   arithmetic) makes the domain OPEN: no finding can come from an open
//!   domain. A `let x = ..` is its initializer; a fn parameter is the union of
//!   the argument at every producer's call of that fn (none → open); a value
//!   bound by a pattern (`UiEvent::KeyDown { key, .. }` re-built with `key`)
//!   passes a received event's value on and adds nothing;
//! * an **arm** is a pattern over `UiEvent::V { .. }` (a `match` arm, `if let`,
//!   `let .. else`, `matches!`) in openapp-widget / openapp-widgets, with its
//!   field sub-patterns (`key: Key::F13`, `button: MouseButton::Middle`) and the
//!   `T::X` values its guard compares against (`if key == Key::Escape`), or a
//!   bare `match` arm over a `Key` / `MouseButton` / `ScrollPhase` value;
//! * an arm is **dead** when its variant is never produced, or one of its values
//!   lies outside a CLOSED domain of the field it constrains (for a bare value
//!   arm: outside the union of every field of that type, all closed).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

/// The producer crates (index 0..3) — the arms are read in openapp-widget and
/// openapp-widgets.
pub const CRATES: [&str; 3] = [
    "crates/openapp-platform/src",
    "crates/openapp-widget/src",
    "crates/openapp-widgets/src",
];
const ARM_CRATES: [usize; 2] = [1, 2];

/// The event-value types an arm can constrain.
const VALUE_TYPES: [&str; 3] = ["Key", "MouseButton", "ScrollPhase"];

/// One dead arm.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Finding {
    pub file: String,
    pub line: usize,
    pub owner: String,
    pub arm: String,
    pub rule: String,
}

impl Finding {
    pub fn display(&self) -> String {
        format!(
            "{}:{} `{}` arm `{}` — {}",
            self.file, self.line, self.owner, self.arm, self.rule
        )
    }
}

/// A field's producible values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Domain {
    Closed(BTreeSet<String>),
    Open,
}

impl Domain {
    fn join(&mut self, other: Domain) {
        match (&mut *self, other) {
            (Domain::Open, _) => {}
            (_, Domain::Open) => *self = Domain::Open,
            (Domain::Closed(a), Domain::Closed(b)) => a.extend(b),
        }
    }
}

pub struct Census {
    pub produced: BTreeSet<String>,
    /// Variant → the producers that construct it (`file: Type::fn <- caller [call] <- … <- root`).
    pub producers_of: BTreeMap<String, BTreeSet<String>>,
    /// (variant, field) → domain, for the fields of a value type.
    pub domains: BTreeMap<(String, String), Domain>,
    /// (variant, field) → the producers that open it (`file: Type::fn: expr`).
    pub openers: BTreeMap<(String, String), Vec<String>>,
    pub producers: usize,
    pub fns: usize,
    pub arms: usize,
    pub findings: Vec<Finding>,
}

struct Func {
    krate: usize,
    file: String,
    ty: Option<String>,
    trait_name: Option<String>,
    name: String,
    has_receiver: bool,
    /// The parameter names, in order (a parameter's value comes from its callers).
    params: Vec<String>,
    block: syn::Block,
}

fn params(sig: &syn::Signature) -> Vec<String> {
    sig.inputs
        .iter()
        .filter_map(|a| match a {
            syn::FnArg::Typed(t) => Some(match &*t.pat {
                syn::Pat::Ident(i) => i.ident.to_string(),
                _ => String::new(),
            }),
            syn::FnArg::Receiver(_) => None,
        })
        .collect()
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        let syn::Meta::List(list) = &a.meta else {
            return false;
        };
        let tokens = list.tokens.to_string();
        a.path().is_ident("cfg") && tokens.contains("test") && !tokens.contains("not")
    })
}

fn path_attr(attrs: &[syn::Attribute]) -> Option<String> {
    attrs.iter().find_map(|a| {
        let syn::Meta::NameValue(nv) = &a.meta else {
            return None;
        };
        if !nv.path.is_ident("path") {
            return None;
        }
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) = &nv.value
        else {
            return None;
        };
        Some(s.value())
    })
}

fn test_name(name: &str) -> bool {
    name.ends_with("_for_test") || name.starts_with("__")
}

fn last_ident(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        syn::Type::Reference(r) => last_ident(&r.elem),
        _ => None,
    }
}

struct Walk<'r> {
    root: &'r Path,
    krate: usize,
    funcs: Vec<Func>,
    /// `UiEvent` variant → field → the field type's last identifier.
    event_fields: BTreeMap<String, BTreeMap<String, String>>,
}

impl Walk<'_> {
    fn file(&mut self, path: &Path, child_dir: &Path) {
        let rel = path
            .strip_prefix(self.root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{rel}: {e}"));
        let file = syn::parse_file(&source).unwrap_or_else(|e| panic!("{rel}: {e}"));
        if test_only(&file.attrs) {
            return;
        }
        self.items(&file.items, &rel, path.parent().unwrap(), child_dir);
    }

    fn items(&mut self, items: &[syn::Item], rel: &str, file_dir: &Path, child_dir: &Path) {
        for item in items {
            match item {
                syn::Item::Impl(imp) if !test_only(&imp.attrs) => {
                    let Some(ty) = last_ident(&imp.self_ty) else {
                        continue;
                    };
                    let trait_name = imp
                        .trait_
                        .as_ref()
                        .and_then(|(_, p, _)| p.segments.last().map(|s| s.ident.to_string()));
                    for it in &imp.items {
                        let syn::ImplItem::Fn(f) = it else { continue };
                        if test_only(&f.attrs) || test_name(&f.sig.ident.to_string()) {
                            continue;
                        }
                        self.funcs.push(Func {
                            krate: self.krate,
                            file: rel.to_string(),
                            ty: Some(ty.clone()),
                            trait_name: trait_name.clone(),
                            name: f.sig.ident.to_string(),
                            has_receiver: f.sig.receiver().is_some(),
                            params: params(&f.sig),
                            block: f.block.clone(),
                        });
                    }
                }
                syn::Item::Fn(f)
                    if !test_only(&f.attrs) && !test_name(&f.sig.ident.to_string()) =>
                {
                    self.funcs.push(Func {
                        krate: self.krate,
                        file: rel.to_string(),
                        ty: None,
                        trait_name: None,
                        name: f.sig.ident.to_string(),
                        has_receiver: false,
                        params: params(&f.sig),
                        block: (*f.block).clone(),
                    });
                }
                syn::Item::Enum(e) if e.ident == "UiEvent" && self.krate == 0 => {
                    for v in &e.variants {
                        let fields = self.event_fields.entry(v.ident.to_string()).or_default();
                        if let syn::Fields::Named(named) = &v.fields {
                            for f in &named.named {
                                if let (Some(name), Some(ty)) = (&f.ident, last_ident(&f.ty)) {
                                    fields.insert(name.to_string(), ty);
                                }
                            }
                        }
                    }
                }
                syn::Item::Mod(m) if !test_only(&m.attrs) => {
                    let name = m.ident.to_string();
                    match &m.content {
                        Some((_, items)) => {
                            self.items(items, rel, file_dir, &child_dir.join(&name))
                        }
                        None => {
                            let (path, dir) = match path_attr(&m.attrs) {
                                Some(p) => {
                                    let path = file_dir.join(p);
                                    let dir = path.with_extension("");
                                    (path, dir)
                                }
                                None if child_dir.join(format!("{name}.rs")).is_file() => {
                                    (child_dir.join(format!("{name}.rs")), child_dir.join(&name))
                                }
                                None => {
                                    (child_dir.join(&name).join("mod.rs"), child_dir.join(&name))
                                }
                            };
                            self.file(&path, &dir);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Call {
    OnSelf(String),
    OnType(String, String),
    Free(String),
    Method(String),
}

/// The calls of one body (macro bodies parsed as expression lists where they can be).
#[derive(Default)]
struct Calls(BTreeSet<Call>);
impl<'a> Visit<'a> for Calls {
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        let name = e.method.to_string();
        let on_self = matches!(&*e.receiver, syn::Expr::Path(p) if p.path.is_ident("self"));
        self.0.insert(if on_self {
            Call::OnSelf(name)
        } else {
            Call::Method(name)
        });
        visit::visit_expr_method_call(self, e);
    }
    fn visit_expr_path(&mut self, e: &'a syn::ExprPath) {
        let segments: Vec<String> = e
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        match segments.as_slice() {
            [.., ty, name] if ty == "Self" => {
                self.0.insert(Call::OnSelf(name.clone()));
            }
            [.., ty, name] if ty.starts_with(|c: char| c.is_ascii_uppercase()) => {
                self.0.insert(Call::OnType(ty.clone(), name.clone()));
            }
            [.., name] => {
                self.0.insert(Call::Free(name.clone()));
            }
            [] => {}
        }
        visit::visit_expr_path(self, e);
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        if let Ok(exprs) =
            m.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        {
            exprs.iter().for_each(|e| self.visit_expr(e));
        }
    }
}

/// `UiEvent::V` → `V` for a path whose second-last segment is `UiEvent`.
fn event_variant(path: &syn::Path) -> Option<String> {
    let n = path.segments.len();
    (n >= 2 && path.segments[n - 2].ident == "UiEvent")
        .then(|| path.segments[n - 1].ident.to_string())
}

/// `T::X` → (`T`, `X`) for a value type's variant path.
fn value_path(path: &syn::Path) -> Option<(String, String)> {
    let n = path.segments.len();
    if n < 2 {
        return None;
    }
    let ty = path.segments[n - 2].ident.to_string();
    VALUE_TYPES
        .contains(&ty.as_str())
        .then(|| (ty, path.segments[n - 1].ident.to_string()))
}

/// The constructions of one producer body: (variant, field → value expression).
/// A construction of `V` inside an arm / `if let` that matched `V` re-builds the
/// received event (a projection into local coordinates) and produces nothing.
#[derive(Default)]
struct Constructions {
    built: Vec<(String, Vec<(String, syn::Expr)>)>,
    matched: Vec<Vec<String>>,
}

impl Constructions {
    fn matched_variants(pat: &syn::Pat) -> Vec<String> {
        let mut alts = Vec::new();
        alternatives(pat, &mut alts);
        alts.into_iter().filter_map(|a| a.variant).collect()
    }
    fn projecting(&self, v: &str) -> bool {
        self.matched.iter().any(|m| m.iter().any(|x| x == v))
    }
}

impl<'a> Visit<'a> for Constructions {
    fn visit_arm(&mut self, a: &'a syn::Arm) {
        self.matched.push(Self::matched_variants(&a.pat));
        visit::visit_arm(self, a);
        self.matched.pop();
    }
    fn visit_expr_if(&mut self, e: &'a syn::ExprIf) {
        if let syn::Expr::Let(l) = &*e.cond {
            self.visit_expr(&l.expr);
            self.matched.push(Self::matched_variants(&l.pat));
            self.visit_block(&e.then_branch);
            self.matched.pop();
            if let Some((_, other)) = &e.else_branch {
                self.visit_expr(other);
            }
        } else {
            visit::visit_expr_if(self, e);
        }
    }
    fn visit_expr_struct(&mut self, e: &'a syn::ExprStruct) {
        // `UiEvent::V { .. }` with no base is a pattern parsed out of a macro
        // (`matches!`), never a construction.
        let pattern_like = e.dot2_token.is_some() && e.rest.is_none();
        if let (Some(v), false) = (event_variant(&e.path), pattern_like) {
            if self.projecting(&v) {
                visit::visit_expr_struct(self, e);
                return;
            }
            let fields = e
                .fields
                .iter()
                .filter_map(|f| match &f.member {
                    syn::Member::Named(n) => Some((n.to_string(), f.expr.clone())),
                    syn::Member::Unnamed(_) => None,
                })
                .collect();
            self.built.push((v, fields));
        }
        visit::visit_expr_struct(self, e);
    }
    fn visit_expr_path(&mut self, e: &'a syn::ExprPath) {
        if let Some(v) = event_variant(&e.path) {
            if !self.projecting(&v) {
                self.built.push((v, Vec::new()));
            }
        }
        visit::visit_expr_path(self, e);
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        // `matches!(e, UiEvent::V { .. })` names a pattern, never a construction.
        if m.path.is_ident("matches") {
            return;
        }
        if let Ok(exprs) =
            m.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        {
            exprs.iter().for_each(|e| self.visit_expr(e));
        }
    }
}

/// The leaf expressions a body yields: its tail, `return`s, and the arms /
/// branches / blocks of a tail `match` / `if`.
fn yielded(expr: &syn::Expr, out: &mut Vec<syn::Expr>) {
    match expr {
        syn::Expr::Match(m) => m.arms.iter().for_each(|a| yielded(&a.body, out)),
        syn::Expr::If(i) => {
            yielded_block(&i.then_branch, out);
            if let Some((_, e)) = &i.else_branch {
                yielded(e, out);
            }
        }
        syn::Expr::Block(b) => yielded_block(&b.block, out),
        syn::Expr::Paren(p) => yielded(&p.expr, out),
        syn::Expr::Return(r) => {
            if let Some(e) = &r.expr {
                yielded(e, out);
            }
        }
        other => out.push(other.clone()),
    }
}

fn yielded_block(block: &syn::Block, out: &mut Vec<syn::Expr>) {
    struct Returns<'o>(&'o mut Vec<syn::Expr>);
    impl<'a> Visit<'a> for Returns<'_> {
        fn visit_expr_return(&mut self, r: &'a syn::ExprReturn) {
            if let Some(e) = &r.expr {
                yielded(e, self.0);
            }
        }
        fn visit_expr_closure(&mut self, _: &'a syn::ExprClosure) {}
    }
    Returns(out).visit_block(block);
    if let Some(syn::Stmt::Expr(e, None)) = block.stmts.last() {
        yielded(e, out);
    }
}

/// `let x = <init>;` bindings of one body (simple identifier patterns).
#[derive(Default)]
struct Lets(BTreeMap<String, syn::Expr>);
impl<'a> Visit<'a> for Lets {
    fn visit_local(&mut self, l: &'a syn::Local) {
        let pat = match &l.pat {
            syn::Pat::Type(t) => &*t.pat,
            p => p,
        };
        if let (syn::Pat::Ident(i), Some(init)) = (pat, &l.init) {
            self.0.insert(i.ident.to_string(), (*init.expr).clone());
        }
        visit::visit_local(self, l);
    }
}

/// Every call of one body: (callee name, its arguments).
#[derive(Default)]
struct CallSites(Vec<(String, Vec<syn::Expr>)>);
impl<'a> Visit<'a> for CallSites {
    fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
        if let syn::Expr::Path(p) = &*e.func {
            if let Some(last) = p.path.segments.last() {
                self.0
                    .push((last.ident.to_string(), e.args.iter().cloned().collect()));
            }
        }
        visit::visit_expr_call(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        self.0
            .push((e.method.to_string(), e.args.iter().cloned().collect()));
        visit::visit_expr_method_call(self, e);
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        if let Ok(exprs) =
            m.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        {
            exprs.iter().for_each(|e| self.visit_expr(e));
        }
    }
}

/// A local identifier behind `x`, `x.clone()`, `*x`, `&x`, `(x)`.
fn local_ident(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Path(p) if p.path.segments.len() == 1 && p.qself.is_none() => {
            Some(p.path.segments[0].ident.to_string())
        }
        syn::Expr::MethodCall(m) if m.method == "clone" && m.args.is_empty() => {
            local_ident(&m.receiver)
        }
        syn::Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => local_ident(&u.expr),
        syn::Expr::Reference(r) => local_ident(&r.expr),
        syn::Expr::Paren(p) => local_ident(&p.expr),
        _ => None,
    }
}

struct Facts<'a> {
    funcs: &'a [Func],
    by_name: BTreeMap<&'a str, Vec<usize>>,
    /// Per fn: its `let` bindings.
    lets: Vec<Lets>,
    /// Callee name → (calling producer, the arguments).
    sites: BTreeMap<String, Vec<(usize, Vec<syn::Expr>)>>,
}

impl Facts<'_> {
    /// The `ty` values `expr` can yield inside fn `ctx`.
    fn domain(&self, ctx: usize, expr: &syn::Expr, ty: &str, depth: usize) -> Domain {
        if depth > 6 {
            return Domain::Open;
        }
        if let Some(x) = local_ident(expr) {
            let f = &self.funcs[ctx];
            return if let Some(index) = f.params.iter().position(|p| *p == x) {
                self.param(ctx, index, ty, depth + 1)
            } else if let Some(init) = self.lets[ctx].0.get(&x) {
                self.domain(ctx, init, ty, depth + 1)
            } else {
                // A pattern binding passes a received event's value on.
                Domain::Closed(BTreeSet::new())
            };
        }
        match expr {
            syn::Expr::Path(p) => match value_path(&p.path) {
                Some((t, x)) if t == ty => Domain::Closed([x].into()),
                _ => Domain::Open,
            },
            syn::Expr::Call(c) => match &*c.func {
                syn::Expr::Path(p) => match value_path(&p.path) {
                    Some((t, x)) if t == ty => Domain::Closed([x].into()),
                    _ => self.returns(
                        p.path
                            .segments
                            .last()
                            .map(|s| s.ident.to_string())
                            .unwrap_or_default()
                            .as_str(),
                        ty,
                        depth,
                    ),
                },
                _ => Domain::Open,
            },
            syn::Expr::MethodCall(m) => self.returns(&m.method.to_string(), ty, depth),
            syn::Expr::Paren(p) => self.domain(ctx, &p.expr, ty, depth),
            syn::Expr::Match(_) | syn::Expr::If(_) | syn::Expr::Block(_) => {
                let mut leaves = Vec::new();
                yielded(expr, &mut leaves);
                self.join(ctx, &leaves, ty, depth)
            }
            _ => Domain::Open,
        }
    }

    fn join(&self, ctx: usize, leaves: &[syn::Expr], ty: &str, depth: usize) -> Domain {
        let mut d = Domain::Closed(BTreeSet::new());
        for leaf in leaves {
            d.join(self.domain(ctx, leaf, ty, depth + 1));
        }
        d
    }

    /// What every fn named `name` returns, as `ty` values.
    fn returns(&self, name: &str, ty: &str, depth: usize) -> Domain {
        let Some(fns) = self.by_name.get(name) else {
            return Domain::Open;
        };
        let mut d = Domain::Closed(BTreeSet::new());
        for &i in fns {
            let mut leaves = Vec::new();
            yielded_block(&self.funcs[i].block, &mut leaves);
            if leaves.is_empty() {
                return Domain::Open;
            }
            d.join(self.join(i, &leaves, ty, depth));
        }
        d
    }

    /// The `ty` values parameter `index` of fn `f` receives: the union of the
    /// argument at every producer's call of that name (none → open).
    fn param(&self, f: usize, index: usize, ty: &str, depth: usize) -> Domain {
        let Some(sites) = self.sites.get(&self.funcs[f].name) else {
            return Domain::Open;
        };
        let mut d = Domain::Closed(BTreeSet::new());
        for (caller, args) in sites {
            match args.get(index) {
                Some(arg) => d.join(self.domain(*caller, arg, ty, depth + 1)),
                None => return Domain::Open,
            }
        }
        d
    }
}

/// One alternative of an arm: the `UiEvent` variant it names (None for a bare
/// value arm) and its field constraints (field, type, value).
struct Alt {
    variant: Option<String>,
    values: Vec<(Option<String>, String, String)>,
}

/// One arm: its owner fn, line, a printable form, its alternatives and guard.
struct Arm {
    func: usize,
    line: usize,
    text: String,
    alts: Vec<Alt>,
    guard: Option<syn::Expr>,
}

/// A value-type path in a pattern (`Key::F13`, `MouseButton::Other(_)`).
fn pat_value(pat: &syn::Pat) -> Option<(String, String)> {
    match pat {
        syn::Pat::Path(p) => value_path(&p.path),
        syn::Pat::TupleStruct(t) => value_path(&t.path),
        syn::Pat::Ident(i) => i.subpat.as_ref().and_then(|(_, sub)| pat_value(sub)),
        syn::Pat::Reference(r) => pat_value(&r.pat),
        _ => None,
    }
}

/// A pattern's alternatives: one per `|` case that names a `UiEvent` variant
/// (with its field constraints), or one per bare value-type path.
fn alternatives(pat: &syn::Pat, out: &mut Vec<Alt>) {
    match pat {
        syn::Pat::Or(o) => o.cases.iter().for_each(|c| alternatives(c, out)),
        syn::Pat::Reference(r) => alternatives(&r.pat, out),
        syn::Pat::Ident(i) => {
            if let Some((_, sub)) = &i.subpat {
                alternatives(sub, out);
            }
        }
        syn::Pat::Struct(s) => {
            if let Some(v) = event_variant(&s.path) {
                // A field sub-pattern constrains only when it is ONE value path
                // (an or-pattern of values is reachable if any case is).
                let values = s
                    .fields
                    .iter()
                    .filter_map(|f| match &f.member {
                        syn::Member::Named(n) => {
                            pat_value(&f.pat).map(|(ty, x)| (Some(n.to_string()), ty, x))
                        }
                        syn::Member::Unnamed(_) => None,
                    })
                    .collect();
                out.push(Alt {
                    variant: Some(v),
                    values,
                });
            }
        }
        syn::Pat::TupleStruct(t) => {
            if let Some(v) = event_variant(&t.path) {
                out.push(Alt {
                    variant: Some(v),
                    values: Vec::new(),
                });
            } else if let Some((ty, x)) = value_path(&t.path) {
                out.push(Alt {
                    variant: None,
                    values: vec![(None, ty, x)],
                });
            }
        }
        syn::Pat::Path(p) => {
            if let Some(v) = event_variant(&p.path) {
                out.push(Alt {
                    variant: Some(v),
                    values: Vec::new(),
                });
            } else if let Some((ty, x)) = value_path(&p.path) {
                out.push(Alt {
                    variant: None,
                    values: vec![(None, ty, x)],
                });
            }
        }
        _ => {}
    }
}

/// `matches!(e, pat [if guard])` → its parts.
fn parse_matches(m: &syn::Macro) -> Option<(syn::Expr, syn::Pat, Option<syn::Expr>)> {
    m.parse_body_with(|input: syn::parse::ParseStream| {
        let e: syn::Expr = input.parse()?;
        let _: syn::Token![,] = input.parse()?;
        let p = syn::Pat::parse_multi_with_leading_vert(input)?;
        let guard = if input.peek(syn::Token![if]) {
            let _: syn::Token![if] = input.parse()?;
            Some(input.parse::<syn::Expr>()?)
        } else {
            None
        };
        let _ = input.parse::<proc_macro2::TokenStream>();
        Ok((e, p, guard))
    })
    .ok()
}

struct Arms<'f> {
    func: usize,
    out: &'f mut Vec<Arm>,
}

impl Arms<'_> {
    fn arm(&mut self, pat: &syn::Pat, guard: Option<&syn::Expr>) {
        let mut alts = Vec::new();
        alternatives(pat, &mut alts);
        if alts.is_empty() {
            return;
        }
        let text = quote_pat(pat, guard);
        self.out.push(Arm {
            func: self.func,
            line: pat.span().start().line,
            text,
            alts,
            guard: guard.cloned(),
        });
    }
}

fn quote_pat(pat: &syn::Pat, guard: Option<&syn::Expr>) -> String {
    let mut s = token_text(pat);
    if let Some(g) = guard {
        s.push_str(" if ");
        s.push_str(&token_text(g));
    }
    let short: String = s.chars().take(110).collect();
    if short.len() < s.len() {
        format!("{short}…")
    } else {
        short
    }
}

fn token_text<T: Spanned>(t: &T) -> String {
    t.span()
        .source_text()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl<'a> Visit<'a> for Arms<'_> {
    fn visit_arm(&mut self, a: &'a syn::Arm) {
        self.arm(&a.pat, a.guard.as_ref().map(|(_, g)| &**g));
        visit::visit_arm(self, a);
    }
    fn visit_expr_let(&mut self, e: &'a syn::ExprLet) {
        self.arm(&e.pat, None);
        visit::visit_expr_let(self, e);
    }
    fn visit_local(&mut self, l: &'a syn::Local) {
        if l.init.as_ref().is_some_and(|i| i.diverge.is_some()) {
            self.arm(&l.pat, None);
        }
        visit::visit_local(self, l);
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        if m.path.is_ident("matches") {
            if let Some((e, p, guard)) = parse_matches(m) {
                self.visit_expr(&e);
                self.arm(&p, guard.as_ref());
            }
        } else if let Ok(exprs) =
            m.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
        {
            exprs.iter().for_each(|e| self.visit_expr(e));
        }
    }
}

/// The judge: the produced variants and the field domains.
struct Judge<'a> {
    produced: &'a BTreeSet<String>,
    domains: &'a BTreeMap<(String, String), Domain>,
    event_fields: &'a BTreeMap<String, BTreeMap<String, String>>,
}

impl Judge<'_> {
    /// Why `ty::x` cannot be in the fields of `variant` it could constrain
    /// (`field` named, or every field of that type) — None when it can.
    fn value_dead(&self, variant: &str, field: Option<&str>, ty: &str, x: &str) -> Option<String> {
        let fields = self.event_fields.get(variant)?;
        let candidates: Vec<&String> = fields
            .iter()
            .filter(|(n, t)| *t == ty && field.is_none_or(|f| f == n.as_str()))
            .map(|(n, _)| n)
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let dead = candidates.iter().all(|n| {
            matches!(
                self.domains.get(&(variant.to_string(), (*n).clone())),
                Some(Domain::Closed(set)) if !set.contains(x)
            )
        });
        dead.then(|| {
            format!(
                "no producer of `UiEvent::{variant}` puts `{ty}::{x}` into `{}`",
                candidates
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join("` / `")
            )
        })
    }

    /// Why a bare `ty::x` arm is dead: no field of that type, anywhere, can
    /// carry it (every such domain closed).
    fn bare_dead(&self, ty: &str, x: &str) -> Option<String> {
        let mut any = false;
        for ((v, field), dom) in self.domains {
            if self
                .event_fields
                .get(v)
                .and_then(|m| m.get(field))
                .map(String::as_str)
                != Some(ty)
            {
                continue;
            }
            any = true;
            match dom {
                Domain::Open => return None,
                Domain::Closed(set) if set.contains(x) => return None,
                Domain::Closed(_) => {}
            }
        }
        any.then(|| format!("no producer yields `{ty}::{x}` in any event field"))
    }

    /// Why a guard can never hold for `variant` — only the clear forms:
    /// `a == T::X`, `matches!(a, T::X | ..)`, and `&&` / `||` / `( )` of them.
    fn guard_dead(&self, variant: &str, g: &syn::Expr) -> Option<String> {
        match g {
            syn::Expr::Paren(p) => self.guard_dead(variant, &p.expr),
            syn::Expr::Binary(b) => match b.op {
                syn::BinOp::And(_) => self
                    .guard_dead(variant, &b.left)
                    .or_else(|| self.guard_dead(variant, &b.right)),
                syn::BinOp::Or(_) => {
                    let l = self.guard_dead(variant, &b.left)?;
                    let r = self.guard_dead(variant, &b.right)?;
                    Some(format!("{l}; {r}"))
                }
                syn::BinOp::Eq(_) => {
                    let side = |e: &syn::Expr| match e {
                        syn::Expr::Path(p) => value_path(&p.path),
                        syn::Expr::Call(c) => match &*c.func {
                            syn::Expr::Path(p) => value_path(&p.path),
                            _ => None,
                        },
                        _ => None,
                    };
                    let (ty, x) = side(&b.left).or_else(|| side(&b.right))?;
                    self.value_dead(variant, None, &ty, &x)
                }
                _ => None,
            },
            syn::Expr::Macro(m) if m.mac.path.is_ident("matches") => {
                let (_, pat, None) = parse_matches(&m.mac)? else {
                    return None;
                };
                let mut alts = Vec::new();
                alternatives(&pat, &mut alts);
                if alts.is_empty() || alts.iter().any(|a| a.variant.is_some()) {
                    return None;
                }
                let reasons: Option<Vec<String>> = alts
                    .iter()
                    .map(|a| {
                        a.values
                            .first()
                            .and_then(|(_, ty, x)| self.value_dead(variant, None, ty, x))
                    })
                    .collect();
                reasons.map(|r| r.join("; "))
            }
            _ => None,
        }
    }

    /// Why every alternative of the arm is dead — None when one can be reached.
    fn arm_dead(&self, arm: &Arm) -> Option<String> {
        let mut reasons = Vec::new();
        for alt in &arm.alts {
            let reason = match &alt.variant {
                Some(v) if !self.produced.contains(v) => {
                    Some(format!("no production path constructs `UiEvent::{v}`"))
                }
                Some(v) => alt
                    .values
                    .iter()
                    .find_map(|(field, ty, x)| self.value_dead(v, field.as_deref(), ty, x))
                    .or_else(|| arm.guard.as_ref().and_then(|g| self.guard_dead(v, g))),
                None => alt
                    .values
                    .first()
                    .and_then(|(_, ty, x)| self.bare_dead(ty, x)),
            };
            reasons.push(reason?);
        }
        reasons.dedup();
        Some(reasons.join("; "))
    }
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// The census over this workspace.
pub fn run() -> Census {
    run_at(&root())
}

/// The census over the three crates' trees under `root` (the control arm feeds
/// it a synthetic workspace).
pub fn run_at(root: &Path) -> Census {
    let mut walk = Walk {
        root,
        krate: 0,
        funcs: Vec::new(),
        event_fields: BTreeMap::new(),
    };
    for (krate, dir) in CRATES.iter().enumerate() {
        walk.krate = krate;
        let src = root.join(dir);
        walk.file(&src.join("lib.rs"), &src);
    }
    let Walk {
        funcs,
        event_fields,
        ..
    } = walk;
    let calls: Vec<Calls> = funcs
        .iter()
        .map(|f| {
            let mut c = Calls::default();
            c.visit_block(&f.block);
            c
        })
        .collect();

    // The producers: reachable from the event loop's entries.
    let mut by_ty_name: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    let mut free: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut methods: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, f) in funcs.iter().enumerate() {
        by_name.entry(&f.name).or_default().push(i);
        match &f.ty {
            Some(ty) => {
                by_ty_name.entry((ty, &f.name)).or_default().push(i);
                if f.has_receiver {
                    methods.entry(&f.name).or_default().push(i);
                }
            }
            None => free.entry(&f.name).or_default().push(i),
        }
    }
    let root_fn = |f: &Func| {
        f.trait_name.as_deref() == Some("ApplicationHandler")
            || (f.name.starts_with("dispatch_")
                && matches!(f.ty.as_deref(), Some("Runtime" | "WidgetApp")))
    };
    let mut producer = vec![false; funcs.len()];
    let mut parent: Vec<Option<(usize, String)>> = vec![None; funcs.len()];
    let mut queue: VecDeque<usize> = funcs
        .iter()
        .enumerate()
        .filter(|(_, f)| root_fn(f))
        .map(|(i, _)| i)
        .collect();
    for &i in &queue {
        producer[i] = true;
    }
    while let Some(i) = queue.pop_front() {
        let f = &funcs[i];
        for call in &calls[i].0 {
            let targets = match call {
                Call::OnSelf(name) => {
                    f.ty.as_deref()
                        .and_then(|ty| by_ty_name.get(&(ty, name.as_str())))
                }
                Call::OnType(ty, name) => by_ty_name.get(&(ty.as_str(), name.as_str())),
                Call::Free(name) => free.get(name.as_str()),
                Call::Method(name) => methods.get(name.as_str()),
            };
            for &t in targets.into_iter().flatten() {
                if !producer[t] {
                    producer[t] = true;
                    parent[t] = Some((i, format!("{call:?}")));
                    queue.push_back(t);
                }
            }
        }
    }
    let label = |i: usize| {
        let f = &funcs[i];
        format!(
            "{}{}",
            f.ty.as_ref().map(|t| format!("{t}::")).unwrap_or_default(),
            f.name
        )
    };
    let chain = |mut i: usize| {
        let mut hops = vec![label(i)];
        while let Some((p, how)) = &parent[i] {
            hops.push(format!("{} [{how}]", label(*p)));
            i = *p;
            if hops.len() > 12 {
                break;
            }
        }
        hops.join(" <- ")
    };

    // Produced variants and field domains.
    let lets: Vec<Lets> = funcs
        .iter()
        .map(|f| {
            let mut l = Lets::default();
            l.visit_block(&f.block);
            l
        })
        .collect();
    let mut sites: BTreeMap<String, Vec<(usize, Vec<syn::Expr>)>> = BTreeMap::new();
    for (i, f) in funcs.iter().enumerate() {
        if producer[i] {
            let mut c = CallSites::default();
            c.visit_block(&f.block);
            for (name, args) in c.0 {
                sites.entry(name).or_default().push((i, args));
            }
        }
    }
    let facts = Facts {
        funcs: &funcs,
        by_name,
        lets,
        sites,
    };
    let mut produced = BTreeSet::new();
    let mut producers_of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut domains: BTreeMap<(String, String), Domain> = BTreeMap::new();
    let mut openers: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (i, f) in funcs.iter().enumerate() {
        if !producer[i] {
            continue;
        }
        let mut c = Constructions::default();
        c.visit_block(&f.block);
        for (variant, fields) in c.built {
            produced.insert(variant.clone());
            producers_of
                .entry(variant.clone())
                .or_default()
                .insert(format!("{}: {}", f.file, chain(i)));
            let types = event_fields.get(&variant).cloned().unwrap_or_default();
            for (field, ty) in &types {
                if !VALUE_TYPES.contains(&ty.as_str()) {
                    continue;
                }
                let value = fields
                    .iter()
                    .find(|(n, _)| n == field)
                    .map(|(_, e)| facts.domain(i, e, ty, 0));
                // A field the literal does not name (`..base`) is open.
                let value = value.unwrap_or(Domain::Open);
                if value == Domain::Open {
                    let expr = fields
                        .iter()
                        .find(|(n, _)| n == field)
                        .map(|(_, e)| token_text(e))
                        .unwrap_or_else(|| "..base".into());
                    let who = format!(
                        "{}: {}{}: {expr}",
                        f.file,
                        f.ty.as_ref().map(|t| format!("{t}::")).unwrap_or_default(),
                        f.name
                    );
                    openers
                        .entry((variant.clone(), field.clone()))
                        .or_default()
                        .push(who);
                }
                domains
                    .entry((variant.clone(), field.clone()))
                    .or_insert(Domain::Closed(BTreeSet::new()))
                    .join(value);
            }
        }
    }

    // The arms.
    let mut arms = Vec::new();
    for (i, f) in funcs.iter().enumerate() {
        if ARM_CRATES.contains(&f.krate) {
            Arms {
                func: i,
                out: &mut arms,
            }
            .visit_block(&f.block);
        }
    }
    let judge = Judge {
        produced: &produced,
        domains: &domains,
        event_fields: &event_fields,
    };
    let mut findings = Vec::new();
    for arm in &arms {
        let Some(rule) = judge.arm_dead(arm) else {
            continue;
        };
        let f = &funcs[arm.func];
        let owner = match &f.ty {
            Some(ty) => format!("{ty}::{}", f.name),
            None => f.name.clone(),
        };
        findings.push(Finding {
            file: f.file.clone(),
            line: arm.line,
            owner,
            arm: arm.text.clone(),
            rule,
        });
    }
    findings.sort();
    findings.dedup();
    Census {
        produced,
        producers_of,
        domains,
        openers,
        producers: producer.iter().filter(|p| **p).count(),
        fns: funcs.len(),
        arms: arms.len(),
        findings,
    }
}
