//! Card `w7-01` stage a — the builder → reader census (AP#15 source presence).
//!
//! For every `pub fn x(mut self, ..) -> Self` builder in `openapp-widgets/src`
//! and `openapp-widget/src` that writes a field, that field must be READ by a
//! paint, publish, layout, hit-test or lowering path of its crate, or be
//! forwarded to something that is. Everything is derived from the source; there
//! is no list of fields:
//!
//! * the **corpus** is each crate's module tree, walked from `lib.rs` through
//!   its `mod` declarations (`#[path]` honoured); a module, impl, fn or struct
//!   under `cfg(test)` / `cfg(feature = "__test-support")`, and a `*_for_test` /
//!   `__*` fn, is not part of it;
//! * a **store** is a write in a builder's body rooted at `self.<field>`: an
//!   assignment (`self.f = ..`, `self.f.g = ..`, `*self.f.borrow_mut() = ..`),
//!   a compound assignment, a mutating method call on `self.f` (`push`,
//!   `insert`, `update`, `set`, …), or a field of a `Self { f: .., ..self }`
//!   rebuild;
//! * a **surface root** is every method of a trait impl (the widget's paint,
//!   layout, hit-test, event, mount and accessibility doors, `From` lowering, …)
//!   except the value traits (`Debug`, `Clone`, `Default`, `PartialEq`, `Eq`,
//!   `Hash`, `PartialOrd`, `Ord`, `Drop`), every inherent fn that consumes
//!   `self` into another type (`build`, an `into_*` lowering), and every
//!   constructor (no receiver, `-> Self`: it lowers its arguments into the
//!   widget's tree);
//! * the **surface** is every fn reachable from a root through calls on `self`,
//!   `Self::` / `Type::` paths, free fns and methods by name — and from an
//!   openapp-widgets fn into openapp-widget's `pub` doors of that name (the
//!   dependent crate calls them); builders are never part of it, so a builder
//!   reading its own field is no reader;
//! * a store of `T.f` is **read** when a surface fn of `T` reads `self.f`; when a
//!   surface fn matches a `T { f, .. }` pattern; when a surface fn reads `x.f` on
//!   another value reached through a name that holds a `T`: a binding whose
//!   written type names `T` (a parameter `x: &T`, `let x: T`, a typed closure
//!   parameter; a generic parameter brings its bounds), an untyped binding whose
//!   value comes from something that does (`let r = labelled_of(id)` with
//!   `L: FnMut(..) -> AxRelations`; the return type of the fn or method called,
//!   the type of the field read, `T::new(..)`, through `map` / `as_ref` /
//!   `clone` …; `if let`, `for`, `match` arms and `recv.map(|x| ..)` closure
//!   parameters bind the same way), `snake_case(T)` itself, or the name of a
//!   field or method whose type names `T` (`active.preview.opacity` with
//!   `preview: Option<DragPreview>`) — a field name alone is no evidence
//!   (`.color`, `.height` are everywhere); when a builder that reads it that way stores
//!   into a field that is itself read (forwarding, to a fixpoint); or when a
//!   `pub` getter of `T` (`&self`, not a builder) reads it (the app-read
//!   contract, the FormField.required ruling of 2026-10-02); or when the field's
//!   declared type is a lifetime anchor — `EffectHandle`, `Subscription`, or an
//!   `Option` / `Vec` of one: the argument is consumed by the effect or
//!   subscription the builder creates, and the field only keeps it alive (the
//!   one exemption, ruled 2026-10-09; derived from the type, never the name — a
//!   `_keep: String` is still a finding). A `pub` field is
//!   no reader by itself (pre-w7-01b2a `DragPreview`: public, set by the app,
//!   consumed by nothing); openapp-widgets' surface may read openapp-widget's
//!   `pub` fields. A presence test (`x.f.is_some()` / `is_none()`) is no read:
//!   the value never reaches the surface (pre-w7-01b1 `Toast::action`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use proc_macro2::{TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

/// The two crates whose builders the census walks (each is its own read corpus:
/// a private field is readable only inside its crate, and a `pub` one is app-read).
pub const CRATES: [&str; 2] = ["crates/openapp-widgets/src", "crates/openapp-widget/src"];

const VALUE_TRAITS: [&str; 9] = [
    "Debug",
    "Clone",
    "Default",
    "PartialEq",
    "Eq",
    "Hash",
    "PartialOrd",
    "Ord",
    "Drop",
];

/// A method that only tests whether a stored value is there (w5-161: the toast
/// action's label was read as `is_some()` and never painted).
const PRESENCE_TESTS: [&str; 2] = ["is_some", "is_none"];

const WRITE_METHODS: [&str; 24] = [
    "push",
    "push_str",
    "push_back",
    "push_front",
    "insert",
    "extend",
    "append",
    "update",
    "set",
    "replace",
    "get_or_insert",
    "get_or_insert_with",
    "borrow_mut",
    "clear",
    "retain",
    "truncate",
    "entry",
    "take",
    "swap",
    "get_mut",
    "as_mut",
    "iter_mut",
    "last_mut",
    "modify",
];

/// One builder write: `ty::builder` stores into `self.field` at `file:line`.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Store {
    pub file: String,
    pub line: usize,
    pub ty: String,
    pub builder: String,
    pub field: String,
}

impl Store {
    pub fn display(&self) -> String {
        format!(
            "{}:{} `{}::{}` stores `{}`",
            self.file, self.line, self.ty, self.builder, self.field
        )
    }
}

/// How a stored field is read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reader {
    /// Read through `self` by a surface fn of the same type.
    Surface(String),
    /// Read by name on another value by a surface fn that names the type.
    SurfaceByName(String),
    /// Read by a builder that forwards it into a field that is read.
    Forwarded(String),
    /// A distinct public builder reads the stored choice in an admission check
    /// whose rejected branch consists solely of panic (observable API behavior).
    BuilderGuard(String),
    /// A `pub` getter of the type reads it: the app-read contract.
    PublicGetter(String),
    /// The field's declared type is a lifetime anchor (`EffectHandle`,
    /// `Subscription`, or an `Option` / `Vec` of them): the builder's argument
    /// is consumed by the effect / subscription it creates, and the field only
    /// keeps that consumer alive.
    KeepAlive,
}

impl Reader {
    pub fn kind(&self) -> &'static str {
        match self {
            Reader::Surface(_) => "surface",
            Reader::SurfaceByName(_) => "surface-by-name",
            Reader::Forwarded(_) => "forwarded",
            Reader::BuilderGuard(_) => "builder-guard",
            Reader::PublicGetter(_) => "pub-getter",
            Reader::KeepAlive => "keep-alive",
        }
    }
    pub fn display(&self) -> String {
        match self {
            Reader::Surface(f)
            | Reader::SurfaceByName(f)
            | Reader::Forwarded(f)
            | Reader::BuilderGuard(f)
            | Reader::PublicGetter(f) => {
                format!("{} {f}", self.kind())
            }
            Reader::KeepAlive => self.kind().to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Receiver {
    None,
    Ref,
    Value,
    ValueMut,
}

/// Where an untyped binding's value comes from (`let x = <origin>`).
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Origin {
    Local(String),
    Fn(String),
    Method(String),
    Field(String),
    Type(String),
}

/// Methods whose result carries their receiver's (or their closure's) type.
const PASSTHROUGH: [&str; 34] = [
    "clone",
    "cloned",
    "copied",
    "unwrap",
    "expect",
    "as_ref",
    "as_mut",
    "as_deref",
    "borrow",
    "borrow_mut",
    "get",
    "peek",
    "with",
    "take",
    "map",
    "and_then",
    "unwrap_or",
    "unwrap_or_else",
    "unwrap_or_default",
    "or_else",
    "filter",
    "iter",
    "iter_mut",
    "into_iter",
    "first",
    "last",
    "get_mut",
    "find",
    "next",
    "rev",
    "ok",
    "deref",
    "values",
    "flatten",
];

fn origin(expr: &syn::Expr) -> Vec<Origin> {
    match expr {
        syn::Expr::Path(p) => {
            let segments: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            match segments.as_slice() {
                [one] if one == "self" => vec![Origin::Type("Self".into())],
                [one] if one.starts_with(|c: char| c.is_ascii_lowercase() || c == '_') => {
                    vec![Origin::Local(one.clone())]
                }
                [.., last] => vec![Origin::Type(last.clone())],
                [] => vec![],
            }
        }
        syn::Expr::Field(f) => match &f.member {
            syn::Member::Named(n) => vec![Origin::Field(n.to_string())],
            syn::Member::Unnamed(_) => origin(&f.base),
        },
        syn::Expr::MethodCall(m) => {
            let name = m.method.to_string();
            if PASSTHROUGH.contains(&name.as_str()) {
                let mut out = origin(&m.receiver);
                for arg in &m.args {
                    if let syn::Expr::Closure(c) = arg {
                        out.extend(origin(&c.body));
                    }
                }
                out
            } else {
                vec![Origin::Method(name)]
            }
        }
        syn::Expr::Call(c) => match &*c.func {
            syn::Expr::Path(p) => {
                let segments: Vec<String> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                match segments.as_slice() {
                    [one] => vec![Origin::Fn(one.clone()), Origin::Local(one.clone())],
                    [.., ty, f] if ty == "Self" => {
                        vec![Origin::Method(f.clone()), Origin::Type("Self".into())]
                    }
                    [.., ty, f] if ty.starts_with(|c: char| c.is_ascii_uppercase()) => {
                        vec![Origin::Type(ty.clone()), Origin::Method(f.clone())]
                    }
                    [.., f] => vec![Origin::Fn(f.clone())],
                    [] => vec![],
                }
            }
            func => origin(func),
        },
        syn::Expr::Struct(s) => s
            .path
            .segments
            .last()
            .map(|l| vec![Origin::Type(l.ident.to_string())])
            .unwrap_or_default(),
        syn::Expr::Reference(r) => origin(&r.expr),
        syn::Expr::Paren(p) => origin(&p.expr),
        syn::Expr::Unary(u) => origin(&u.expr),
        syn::Expr::Try(t) => origin(&t.expr),
        syn::Expr::Group(g) => origin(&g.expr),
        syn::Expr::Closure(c) => origin(&c.body),
        syn::Expr::Block(b) => b
            .block
            .stmts
            .last()
            .map(|s| match s {
                syn::Stmt::Expr(e, None) => origin(e),
                _ => vec![],
            })
            .unwrap_or_default(),
        _ => vec![],
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Call {
    OnSelf(String),
    OnType(String, String),
    Free(String),
    Method(String),
}

struct Func {
    krate: usize,
    file: String,
    ty: Option<String>,
    is_trait: bool,
    trait_name: Option<String>,
    name: String,
    public: bool,
    receiver: Receiver,
    returns_self: bool,
    block: syn::Block,
    sig_idents: BTreeSet<String>,
    sig_bindings: BTreeMap<String, BTreeSet<String>>,
    /// A generic parameter → the identifiers of its bounds (`L: FnMut(..) -> T`).
    generic_bounds: BTreeMap<String, BTreeSet<String>>,
    /// The identifiers of the return type (`Self` → the impl's type).
    ret_idents: BTreeSet<String>,
}

impl Func {
    fn builder(&self) -> bool {
        self.ty.is_some()
            && !self.is_trait
            && self.public
            && self.receiver == Receiver::ValueMut
            && self.returns_self
    }
    fn root(&self) -> bool {
        if self.is_trait {
            return !self
                .trait_name
                .as_deref()
                .is_some_and(|t| VALUE_TRAITS.contains(&t));
        }
        self.ty.is_some()
            && match self.receiver {
                Receiver::Value | Receiver::ValueMut => !self.returns_self,
                Receiver::None => self.returns_self,
                Receiver::Ref => false,
            }
    }
    fn label(&self) -> String {
        match &self.ty {
            Some(ty) => format!("{ty}::{} ({})", self.name, self.file),
            None => format!("{} ({})", self.name, self.file),
        }
    }
}

// A plain read by another builder remains insufficient. This recognizes only
// an immediate, field-equality admission decision with a solely panicking branch;
// no closures, presence probes, literal fixtures, or silent comparisons qualify.
// An immediately called private &self helper may carry this same admission test.
fn builder_guard_reads(block: &syn::Block, field: &str) -> bool {
    block.stmts.iter().any(|stmt| {
        let syn::Stmt::Expr(syn::Expr::If(branch), _) = stmt else { return false; };
        if branch.else_branch.is_some() || branch.then_branch.stmts.len() != 1 { return false; }
        let panics = match &branch.then_branch.stmts[0] {
            syn::Stmt::Macro(node) => node.mac.path.is_ident("panic"),
            syn::Stmt::Expr(syn::Expr::Macro(node), _) => node.mac.path.is_ident("panic"),
            _ => false,
        };
        if !panics { return false; }
        let syn::Expr::Binary(condition) = branch.cond.as_ref() else { return false; };
        if !matches!(condition.op, syn::BinOp::Eq(_) | syn::BinOp::Ne(_)) { return false; }
        let syn::Expr::Field(read) = condition.left.as_ref() else { return false; };
        let syn::Expr::Path(owner) = read.base.as_ref() else { return false; };
        if !owner.path.is_ident("self") || !matches!(&read.member, syn::Member::Named(name) if name == field) { return false; }
        matches!(condition.right.as_ref(), syn::Expr::Lit(_))
            || matches!(condition.right.as_ref(), syn::Expr::Path(value) if value.path.segments.len() > 1)
    })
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

/// `EffectHandle`, `Subscription`, or `Option<..>` / `Vec<..>` of one (paths
/// qualified or not): a value held only for its drop.
fn lifetime_anchor(ty: &syn::Type) -> bool {
    let syn::Type::Path(p) = ty else { return false };
    let Some(last) = p.path.segments.last() else {
        return false;
    };
    match last.ident.to_string().as_str() {
        // `EventSubscription`: openapp-signals' event subscription since main's
        // api-compat-residue rename.
        "EffectHandle" | "Subscription" | "EventSubscription" => {
            matches!(last.arguments, syn::PathArguments::None)
        }
        "Option" | "Vec" => {
            let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
                return false;
            };
            args.args.len() == 1
                && matches!(args.args.first(), Some(syn::GenericArgument::Type(inner)) if lifetime_anchor(inner))
        }
        _ => false,
    }
}

fn last_ident(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        syn::Type::Reference(r) => last_ident(&r.elem),
        _ => None,
    }
}

fn test_name(name: &str) -> bool {
    name.ends_with("_for_test") || name.starts_with("__")
}

struct Corpus {
    funcs: Vec<Func>,
    /// (crate, type) → (declaring file, field → `pub`).
    fields: BTreeMap<(usize, String), (String, BTreeMap<String, bool>)>,
    /// (crate, type, field) of every field whose declared type is a lifetime anchor.
    keep_alive: BTreeSet<(usize, String, String)>,
    /// (crate, type) → the names of the fields (of any struct) whose type names it.
    held_as: BTreeMap<(usize, String), BTreeSet<String>>,
}

struct Walk<'r> {
    root: &'r Path,
    krate: usize,
    corpus: Corpus,
}

impl Walk<'_> {
    /// Parse `path` and walk its items; child modules live in `child_dir`.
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
                        let func = func(
                            self.krate,
                            rel,
                            Some(&ty),
                            imp.trait_.is_some(),
                            trait_name.clone(),
                            matches!(f.vis, syn::Visibility::Public(_)),
                            &f.sig,
                            &f.block,
                        );
                        self.corpus.funcs.push(func);
                    }
                }
                syn::Item::Fn(f)
                    if !test_only(&f.attrs) && !test_name(&f.sig.ident.to_string()) =>
                {
                    let func = func(
                        self.krate,
                        rel,
                        None,
                        false,
                        None,
                        matches!(f.vis, syn::Visibility::Public(_)),
                        &f.sig,
                        &f.block,
                    );
                    self.corpus.funcs.push(func);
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
                syn::Item::Struct(s) if !test_only(&s.attrs) => {
                    if let syn::Fields::Named(named) = &s.fields {
                        let entry = self
                            .corpus
                            .fields
                            .entry((self.krate, s.ident.to_string()))
                            .or_insert_with(|| (rel.to_string(), BTreeMap::new()));
                        for field in &named.named {
                            if let Some(ident) = &field.ident {
                                entry.1.insert(
                                    ident.to_string(),
                                    matches!(field.vis, syn::Visibility::Public(_)),
                                );
                            }
                        }
                        for field in &named.named {
                            if let (Some(ident), true) = (&field.ident, lifetime_anchor(&field.ty))
                            {
                                self.corpus.keep_alive.insert((
                                    self.krate,
                                    s.ident.to_string(),
                                    ident.to_string(),
                                ));
                            }
                        }
                        for field in &named.named {
                            let (Some(ident), mut held) = (&field.ident, Uses::default()) else {
                                continue;
                            };
                            held.visit_type(&field.ty);
                            for ty in held.idents {
                                self.corpus
                                    .held_as
                                    .entry((self.krate, ty))
                                    .or_default()
                                    .insert(ident.to_string());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn func(
    krate: usize,
    file: &str,
    ty: Option<&str>,
    is_trait: bool,
    trait_name: Option<String>,
    public: bool,
    sig: &syn::Signature,
    block: &syn::Block,
) -> Func {
    let receiver = match sig.inputs.first() {
        Some(syn::FnArg::Receiver(r)) if r.reference.is_some() => Receiver::Ref,
        Some(syn::FnArg::Receiver(r)) if r.mutability.is_some() => Receiver::ValueMut,
        Some(syn::FnArg::Receiver(_)) => Receiver::Value,
        _ => Receiver::None,
    };
    let returns_self = match &sig.output {
        syn::ReturnType::Type(_, t) => {
            last_ident(t).is_some_and(|n| n == "Self" || Some(n.as_str()) == ty)
        }
        syn::ReturnType::Default => false,
    };
    let mut sig_uses = Uses::default();
    sig_uses.visit_signature(sig);
    let sig_idents = sig_uses.idents;
    let sig_bindings = sig_uses.bindings;
    let mut generic_bounds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for param in &sig.generics.params {
        if let syn::GenericParam::Type(tp) = param {
            let mut b = Uses::default();
            tp.bounds
                .iter()
                .for_each(|bound| b.visit_type_param_bound(bound));
            generic_bounds
                .entry(tp.ident.to_string())
                .or_default()
                .extend(b.idents);
        }
    }
    for pred in sig.generics.where_clause.iter().flat_map(|w| &w.predicates) {
        if let syn::WherePredicate::Type(pt) = pred {
            let (mut t, mut b) = (Uses::default(), Uses::default());
            t.visit_type(&pt.bounded_ty);
            pt.bounds
                .iter()
                .for_each(|bound| b.visit_type_param_bound(bound));
            for name in t.idents {
                generic_bounds
                    .entry(name)
                    .or_default()
                    .extend(b.idents.iter().cloned());
            }
        }
    }
    let mut ret_idents = BTreeSet::new();
    if let syn::ReturnType::Type(_, t) = &sig.output {
        let mut r = Uses::default();
        r.visit_type(t);
        ret_idents = r.idents;
        if ret_idents.remove("Self") {
            ret_idents.extend(ty.map(str::to_string));
        }
    }
    Func {
        krate,
        file: file.to_string(),
        ty: ty.map(str::to_string),
        is_trait,
        trait_name,
        name: sig.ident.to_string(),
        public,
        receiver,
        returns_self,
        block: block.clone(),
        sig_idents,
        sig_bindings,
        generic_bounds,
        ret_idents,
    }
}

/// The last identifier of a field access's base: `preview` in `preview.f`,
/// `active.preview.f` and `active.preview().f`.
fn base_ident(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        syn::Expr::Field(f) => match &f.member {
            syn::Member::Named(n) => Some(n.to_string()),
            syn::Member::Unnamed(_) => None,
        },
        syn::Expr::MethodCall(m) => Some(m.method.to_string()),
        syn::Expr::Paren(p) => base_ident(&p.expr),
        syn::Expr::Reference(r) => base_ident(&r.expr),
        syn::Expr::Unary(u) => base_ident(&u.expr),
        _ => None,
    }
}

fn snake(ty: &str) -> String {
    let mut out = String::new();
    for (i, c) in ty.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn is_self(expr: &syn::Expr) -> bool {
    matches!(expr, syn::Expr::Path(p) if p.path.is_ident("self"))
}

/// `self.f…` → `f` for a place / receiver chain rooted at `self`.
fn self_root(expr: &syn::Expr) -> Option<(String, usize)> {
    match expr {
        syn::Expr::Field(f) => {
            if is_self(&f.base) {
                if let syn::Member::Named(name) = &f.member {
                    return Some((name.to_string(), f.member.span().start().line));
                }
                None
            } else {
                self_root(&f.base)
            }
        }
        syn::Expr::MethodCall(m) => self_root(&m.receiver),
        syn::Expr::Index(i) => self_root(&i.expr),
        syn::Expr::Unary(u) => self_root(&u.expr),
        syn::Expr::Paren(p) => self_root(&p.expr),
        syn::Expr::Reference(r) => self_root(&r.expr),
        _ => None,
    }
}

/// The stores of one builder body.
struct Writes(Vec<(String, usize)>);
impl<'a> Visit<'a> for Writes {
    fn visit_expr_assign(&mut self, e: &'a syn::ExprAssign) {
        self.0.extend(self_root(&e.left));
        visit::visit_expr_assign(self, e);
    }
    fn visit_expr_binary(&mut self, e: &'a syn::ExprBinary) {
        if matches!(
            e.op,
            syn::BinOp::AddAssign(_)
                | syn::BinOp::SubAssign(_)
                | syn::BinOp::MulAssign(_)
                | syn::BinOp::DivAssign(_)
                | syn::BinOp::BitOrAssign(_)
                | syn::BinOp::BitAndAssign(_)
        ) {
            self.0.extend(self_root(&e.left));
        }
        visit::visit_expr_binary(self, e);
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        let name = e.method.to_string();
        if WRITE_METHODS.contains(&name.as_str())
            || name.starts_with("set_")
            || name.starts_with("push_")
        {
            self.0.extend(self_root(&e.receiver));
        }
        visit::visit_expr_method_call(self, e);
    }
    fn visit_expr_struct(&mut self, e: &'a syn::ExprStruct) {
        if e.rest.as_deref().is_some_and(is_self) {
            for field in &e.fields {
                if let syn::Member::Named(name) = &field.member {
                    self.0
                        .push((name.to_string(), field.member.span().start().line));
                }
            }
        }
        visit::visit_expr_struct(self, e);
    }
}

/// The reads, calls and named identifiers of one fn body.
#[derive(Default)]
struct Uses {
    /// `self.f` reads.
    own: BTreeSet<String>,
    /// `x.f` reads on any other value: (field, the base's last identifier).
    by_name: BTreeSet<(String, Option<String>)>,
    /// `Type { f, .. }` pattern reads: (type, field).
    typed: BTreeSet<(String, String)>,
    /// A binding with a written type (a parameter, a `let x: T`, a typed closure
    /// parameter) → the identifiers of its type.
    bindings: BTreeMap<String, BTreeSet<String>>,
    /// An untyped binding (`let x = e`, `if let Some(x) = e`, `for x in e`, a
    /// `match e` arm, `recv.map(|x| ..)`) → where its value comes from.
    lets: BTreeMap<String, BTreeSet<Origin>>,
    calls: BTreeSet<Call>,
    idents: BTreeSet<String>,
}

impl Uses {
    fn tokens(&mut self, tokens: TokenStream) {
        let trees: Vec<TokenTree> = tokens.into_iter().collect();
        for (i, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Group(g) => self.tokens(g.stream()),
                TokenTree::Ident(id) => {
                    self.idents.insert(id.to_string());
                }
                TokenTree::Punct(p) if p.as_char() == '.' => {
                    let Some(TokenTree::Ident(member)) = trees.get(i + 1) else {
                        continue;
                    };
                    let called = matches!(trees.get(i + 2), Some(TokenTree::Group(g)) if g.delimiter() == proc_macro2::Delimiter::Parenthesis);
                    let on_self =
                        i > 0 && matches!(&trees[i - 1], TokenTree::Ident(s) if s == "self");
                    let member = member.to_string();
                    match (called, on_self) {
                        (true, true) => {
                            self.calls.insert(Call::OnSelf(member));
                        }
                        (true, false) => {
                            self.calls.insert(Call::Method(member));
                        }
                        (false, true) => {
                            self.own.insert(member);
                        }
                        (false, false) => {
                            let base = match i.checked_sub(1).map(|k| &trees[k]) {
                                Some(TokenTree::Ident(b)) => Some(b.to_string()),
                                _ => None,
                            };
                            self.by_name.insert((member, base));
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl Uses {
    fn bind_origin(&mut self, pat: &syn::Pat, origins: &[Origin]) {
        match pat {
            syn::Pat::Ident(name) => {
                self.lets
                    .entry(name.ident.to_string())
                    .or_default()
                    .extend(origins.iter().cloned());
                if let Some((_, sub)) = &name.subpat {
                    self.bind_origin(sub, origins);
                }
            }
            syn::Pat::TupleStruct(t) => t.elems.iter().for_each(|p| self.bind_origin(p, origins)),
            syn::Pat::Tuple(t) => t.elems.iter().for_each(|p| self.bind_origin(p, origins)),
            syn::Pat::Reference(r) => self.bind_origin(&r.pat, origins),
            syn::Pat::Or(o) => o.cases.iter().for_each(|p| self.bind_origin(p, origins)),
            _ => {}
        }
    }
    fn bind(&mut self, pat: &syn::Pat, ty: &syn::Type) {
        let syn::Pat::Ident(name) = pat else { return };
        let mut types = Uses::default();
        types.visit_type(ty);
        self.bindings
            .entry(name.ident.to_string())
            .or_default()
            .extend(types.idents);
    }
}

impl<'a> Visit<'a> for Uses {
    fn visit_ident(&mut self, i: &'a proc_macro2::Ident) {
        self.idents.insert(i.to_string());
    }
    fn visit_pat_type(&mut self, p: &'a syn::PatType) {
        self.bind(&p.pat, &p.ty);
        visit::visit_pat_type(self, p);
    }
    fn visit_local(&mut self, l: &'a syn::Local) {
        if let Some(init) = &l.init {
            self.bind_origin(&l.pat, &origin(&init.expr));
        }
        visit::visit_local(self, l);
    }
    fn visit_expr_let(&mut self, e: &'a syn::ExprLet) {
        self.bind_origin(&e.pat, &origin(&e.expr));
        visit::visit_expr_let(self, e);
    }
    fn visit_expr_for_loop(&mut self, e: &'a syn::ExprForLoop) {
        self.bind_origin(&e.pat, &origin(&e.expr));
        visit::visit_expr_for_loop(self, e);
    }
    fn visit_expr_match(&mut self, e: &'a syn::ExprMatch) {
        let origins = origin(&e.expr);
        for arm in &e.arms {
            self.bind_origin(&arm.pat, &origins);
        }
        visit::visit_expr_match(self, e);
    }
    fn visit_expr_field(&mut self, e: &'a syn::ExprField) {
        if let syn::Member::Named(name) = &e.member {
            if is_self(&e.base) {
                self.own.insert(name.to_string());
            } else {
                self.by_name.insert((name.to_string(), base_ident(&e.base)));
            }
        }
        visit::visit_expr_field(self, e);
    }
    fn visit_expr_assign(&mut self, e: &'a syn::ExprAssign) {
        // `self.f = v` writes `f`: only the place's base is read.
        match &*e.left {
            syn::Expr::Field(field) => self.visit_expr(&field.base),
            left => self.visit_expr(left),
        }
        self.visit_expr(&e.right);
    }
    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        let name = e.method.to_string();
        // `x.f.is_some()` tests presence: the value never reaches the surface.
        if let (true, syn::Expr::Field(field)) =
            (PRESENCE_TESTS.contains(&name.as_str()), &*e.receiver)
        {
            self.visit_expr(&field.base);
            e.args.iter().for_each(|a| self.visit_expr(a));
            return;
        }
        let receiver = origin(&e.receiver);
        for arg in &e.args {
            if let syn::Expr::Closure(c) = arg {
                c.inputs.iter().for_each(|p| self.bind_origin(p, &receiver));
            }
        }
        self.calls.insert(if is_self(&e.receiver) {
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
                self.calls.insert(Call::OnSelf(name.clone()));
            }
            [.., ty, name] if ty.starts_with(|c: char| c.is_ascii_uppercase()) => {
                self.calls.insert(Call::OnType(ty.clone(), name.clone()));
            }
            [.., name] => {
                self.calls.insert(Call::Free(name.clone()));
            }
            [] => {}
        }
        visit::visit_expr_path(self, e);
    }
    fn visit_pat_struct(&mut self, p: &'a syn::PatStruct) {
        for field in &p.fields {
            if let syn::Member::Named(name) = &field.member {
                match p.path.segments.last().map(|s| s.ident.to_string()) {
                    Some(ty) if ty == "Self" => {
                        self.own.insert(name.to_string());
                    }
                    Some(ty) => {
                        self.typed.insert((ty, name.to_string()));
                    }
                    None => {}
                }
            }
        }
        visit::visit_pat_struct(self, p);
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        visit::visit_path(self, &m.path);
        match m.parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated) {
            Ok(exprs) => exprs.iter().for_each(|e| self.visit_expr(e)),
            Err(_) => self.tokens(m.tokens.clone()),
        }
    }
}

/// The crate-wide type facts a binding's type is derived from.
struct Facts<'a> {
    funcs: &'a [Func],
    uses: &'a [Uses],
    /// A fn / method name → the identifiers of its return types.
    ret_by_name: &'a BTreeMap<&'a str, BTreeSet<String>>,
    /// A field name → the identifiers of its types.
    field_types: &'a BTreeMap<&'a str, BTreeSet<String>>,
}

impl Facts<'_> {
    /// The type identifiers the binding `name` of fn `j` holds.
    fn types_of(&self, j: usize, name: &str, depth: usize, out: &mut BTreeSet<String>) {
        if depth > 4 {
            return;
        }
        let (f, uses) = (&self.funcs[j], &self.uses[j]);
        if let Some(types) = uses.bindings.get(name) {
            out.extend(types.iter().cloned());
        }
        for origin in uses.lets.get(name).into_iter().flatten() {
            match origin {
                Origin::Local(y) if y != name => self.types_of(j, y, depth + 1, out),
                Origin::Local(_) => {}
                Origin::Fn(g) => {
                    out.extend(
                        self.ret_by_name
                            .get(g.as_str())
                            .into_iter()
                            .flatten()
                            .cloned(),
                    );
                    if let Some(types) = uses.bindings.get(g) {
                        out.extend(types.iter().cloned());
                    }
                }
                Origin::Method(m) => out.extend(
                    self.ret_by_name
                        .get(m.as_str())
                        .into_iter()
                        .flatten()
                        .cloned(),
                ),
                Origin::Field(fl) => out.extend(
                    self.field_types
                        .get(fl.as_str())
                        .into_iter()
                        .flatten()
                        .cloned(),
                ),
                Origin::Type(t) if t == "Self" => out.extend(f.ty.iter().cloned()),
                Origin::Type(t) => {
                    out.insert(t.clone());
                }
            }
        }
        let generics: Vec<String> = out
            .iter()
            .filter(|t| f.generic_bounds.contains_key(*t))
            .cloned()
            .collect();
        for g in generics {
            out.extend(f.generic_bounds[&g].iter().cloned());
        }
    }
}

/// The census over both crates.
pub struct Census {
    /// Every store, with its reader (None = unread).
    pub stores: Vec<(Store, Option<Reader>)>,
    pub builders: usize,
    pub fns: usize,
    pub surface_fns: usize,
}

impl Census {
    pub fn unread(&self) -> Vec<&Store> {
        self.stores
            .iter()
            .filter(|(_, r)| r.is_none())
            .map(|(s, _)| s)
            .collect()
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

/// The census over the two crates' trees under `root` (the control arm feeds it
/// a synthetic workspace).
pub fn run_at(root: &Path) -> Census {
    let mut corpus = Corpus {
        funcs: Vec::new(),
        fields: BTreeMap::new(),
        keep_alive: BTreeSet::new(),
        held_as: BTreeMap::new(),
    };
    for (krate, dir) in CRATES.iter().enumerate() {
        let src = root.join(dir);
        let mut walk = Walk {
            root,
            krate,
            corpus,
        };
        walk.file(&src.join("lib.rs"), &src);
        corpus = walk.corpus;
    }
    let funcs = &corpus.funcs;
    let uses: Vec<Uses> = funcs
        .iter()
        .map(|f| {
            let mut u = Uses::default();
            u.visit_block(&f.block);
            u.idents.extend(f.sig_idents.iter().cloned());
            for (name, types) in &f.sig_bindings {
                u.bindings
                    .entry(name.clone())
                    .or_default()
                    .extend(types.iter().cloned());
            }
            // `other: &Self` holds the impl's type.
            if let Some(ty) = &f.ty {
                for types in u.bindings.values_mut() {
                    if types.contains("Self") {
                        types.insert(ty.clone());
                    }
                }
            }
            u
        })
        .collect();

    // The surface: everything reachable from a root, never a builder.
    let mut by_ty_name: BTreeMap<(usize, &str, &str), Vec<usize>> = BTreeMap::new();
    let mut free: BTreeMap<(usize, &str), Vec<usize>> = BTreeMap::new();
    let mut methods: BTreeMap<(usize, &str), Vec<usize>> = BTreeMap::new();
    for (i, f) in funcs.iter().enumerate() {
        if f.builder() {
            continue;
        }
        match &f.ty {
            Some(ty) => {
                by_ty_name
                    .entry((f.krate, ty, &f.name))
                    .or_default()
                    .push(i);
                if f.receiver != Receiver::None {
                    methods.entry((f.krate, &f.name)).or_default().push(i);
                }
            }
            None => free.entry((f.krate, &f.name)).or_default().push(i),
        }
    }
    let mut surface = vec![false; funcs.len()];
    let mut queue: VecDeque<usize> = funcs
        .iter()
        .enumerate()
        .filter(|(_, f)| f.root() && !f.builder())
        .map(|(i, _)| i)
        .collect();
    for &i in &queue {
        surface[i] = true;
    }
    while let Some(i) = queue.pop_front() {
        let f = &funcs[i];
        for call in &uses[i].calls {
            let targets = match call {
                Call::OnSelf(name) => {
                    f.ty.as_deref()
                        .and_then(|ty| by_ty_name.get(&(f.krate, ty, name.as_str())))
                }
                Call::OnType(ty, name) => by_ty_name.get(&(f.krate, ty.as_str(), name.as_str())),
                Call::Free(name) => free.get(&(f.krate, name.as_str())),
                Call::Method(name) => methods.get(&(f.krate, name.as_str())),
            };
            // openapp-widgets (crate 0) depends on openapp-widget (crate 1): its
            // surface also calls openapp-widget's `pub` doors by name.
            let doors = (f.krate == 0)
                .then(|| match call {
                    Call::OnSelf(_) => None,
                    Call::OnType(ty, name) => by_ty_name.get(&(1, ty.as_str(), name.as_str())),
                    Call::Free(name) => free.get(&(1, name.as_str())),
                    Call::Method(name) => methods.get(&(1, name.as_str())),
                })
                .flatten();
            let doors = doors.into_iter().flatten().filter(|&&t| funcs[t].public);
            for &t in targets.into_iter().flatten().chain(doors) {
                if !surface[t] {
                    surface[t] = true;
                    queue.push_back(t);
                }
            }
        }
    }

    // Every builder's stores.
    let mut stores: Vec<(usize, Store)> = Vec::new();
    let mut builders = 0;
    for (i, f) in funcs.iter().enumerate() {
        if !f.builder() {
            continue;
        }
        builders += 1;
        let mut writes = Writes(Vec::new());
        writes.visit_block(&f.block);
        let mut seen = BTreeSet::new();
        for (field, line) in writes.0 {
            if seen.insert(field.clone()) {
                let ty = f.ty.clone().unwrap();
                stores.push((
                    i,
                    Store {
                        file: f.file.clone(),
                        line,
                        ty,
                        builder: f.name.clone(),
                        field,
                    },
                ));
            }
        }
    }

    // Crate-wide type facts for the bindings (both crates: openapp-widgets
    // calls openapp-widget's doors and reads its `pub` fields).
    let mut ret_by_name: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for f in funcs.iter() {
        ret_by_name
            .entry(&f.name)
            .or_default()
            .extend(f.ret_idents.iter().cloned());
    }
    let mut field_types: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for ((_, ty), names) in &corpus.held_as {
        for name in names {
            field_types.entry(name).or_default().insert(ty.clone());
        }
    }
    let facts = Facts {
        funcs,
        uses: &uses,
        ret_by_name: &ret_by_name,
        field_types: &field_types,
    };

    // `reader_of(T, f)` over the readers allowed so far: the surface, plus the
    // builders whose own stores are already read (forwarding).
    let reads = |j: usize, krate: usize, ty: &str, field: &str| -> bool {
        let g = &funcs[j];
        let declared = corpus.fields.get(&(krate, ty.to_string()));
        let public = declared
            .and_then(|(_, m)| m.get(field))
            .copied()
            .unwrap_or(false);
        // openapp-widgets reads openapp-widget's `pub` fields.
        if g.krate != krate && !(g.krate == 0 && krate == 1 && public) {
            return false;
        }
        if g.krate == krate && g.ty.as_deref() == Some(ty) && uses[j].own.contains(field) {
            return true;
        }
        if uses[j].typed.contains(&(ty.to_string(), field.to_string())) {
            return true;
        }
        let snake = snake(ty);
        uses[j].by_name.iter().any(|(f, base)| {
            f == field
                && base.as_deref().is_some_and(|b| {
                    if b == snake
                        || field_types.get(b).is_some_and(|types| types.contains(ty))
                        || ret_by_name.get(b).is_some_and(|types| types.contains(ty))
                    {
                        return true;
                    }
                    let mut types = BTreeSet::new();
                    facts.types_of(j, b, 0, &mut types);
                    types.contains(ty)
                })
        })
    };
    // A called private `mut self -> Self` helper can lower those same inputs
    // through another builder. It is not a surface root: the route must write a
    // distinct field whose existing reader is already proven by the fixpoint.
    let mut forwarding_methods: BTreeMap<(usize, &str, &str), Vec<usize>> = BTreeMap::new();
    let forwarding_writes: Vec<Vec<String>> = funcs
        .iter()
        .enumerate()
        .map(|(i, f)| {
            if !f.is_trait && f.receiver == Receiver::ValueMut && f.returns_self {
                if let Some(ty) = f.ty.as_deref() {
                    forwarding_methods
                        .entry((f.krate, ty, &f.name))
                        .or_default()
                        .push(i);
                }
            }
            let mut writes = Writes(Vec::new());
            writes.visit_block(&f.block);
            writes.0.into_iter().map(|(field, _)| field).collect()
        })
        .collect();
    let forwarding_routes: Vec<BTreeSet<usize>> = funcs
        .iter()
        .enumerate()
        .map(|(b, f)| {
            let mut route = BTreeSet::new();
            if !f.builder() {
                return route;
            }
            route.insert(b);
            let mut pending = VecDeque::from([b]);
            while let Some(j) = pending.pop_front() {
                for call in &uses[j].calls {
                    let Call::OnSelf(name) = call else { continue };
                    if let Some(targets) =
                        forwarding_methods.get(&(f.krate, f.ty.as_deref().unwrap(), name.as_str()))
                    {
                        for &target in targets {
                            if route.insert(target) {
                                pending.push_back(target);
                            }
                        }
                    }
                }
            }
            route
        })
        .collect();
    let mut readers: Vec<Option<Reader>> = vec![None; stores.len()];
    loop {
        let read_builders: BTreeSet<usize> = stores
            .iter()
            .zip(&readers)
            .filter(|(_, r)| r.is_some())
            .map(|((b, _), _)| *b)
            .collect();
        let read_fields: BTreeSet<(usize, &str, &str)> = stores
            .iter()
            .zip(&readers)
            .filter(|(_, reader)| reader.is_some())
            .map(|((b, store), _)| (funcs[*b].krate, store.ty.as_str(), store.field.as_str()))
            .collect();
        let mut changed = false;
        for (k, (b, store)) in stores.iter().enumerate() {
            if readers[k].is_some() {
                continue;
            }
            let krate = funcs[*b].krate;
            let own = |j: usize| {
                funcs[j].krate == krate
                    && funcs[j].ty.as_deref() == Some(store.ty.as_str())
                    && uses[j].own.contains(&store.field)
            };
            let found = (0..funcs.len())
                .find(|&j| surface[j] && own(j))
                .map(|j| Reader::Surface(funcs[j].label()))
                .or_else(|| {
                    (0..funcs.len())
                        .find(|&j| surface[j] && reads(j, krate, &store.ty, &store.field))
                        .map(|j| Reader::SurfaceByName(funcs[j].label()))
                })
                .or_else(|| {
                    read_builders
                        .iter()
                        .find(|&&j| j != *b && reads(j, krate, &store.ty, &store.field))
                        .map(|&j| Reader::Forwarded(funcs[j].label()))
                })
                .or_else(|| {
                    let route = &forwarding_routes[*b];
                    let lowers_to_reader = route.iter().any(|&j| {
                        forwarding_writes[j].iter().any(|field| {
                            field != &store.field
                                && read_fields.contains(&(krate, store.ty.as_str(), field.as_str()))
                        })
                    });
                    if !lowers_to_reader {
                        return None;
                    }
                    route
                        .iter()
                        .find(|&&j| j != *b && reads(j, krate, &store.ty, &store.field))
                        .map(|&j| {
                            Reader::Forwarded(format!(
                                "{} via {}",
                                funcs[*b].label(),
                                funcs[j].label()
                            ))
                        })
                })
                .or_else(|| {
                    funcs
                        .iter()
                        .enumerate()
                        .find(|(j, g)| {
                            *j != *b
                                && g.krate == krate
                                && g.ty.as_deref() == Some(store.ty.as_str())
                                && g.builder()
                                && (builder_guard_reads(&g.block, &store.field)
                                    || g.block.stmts.iter().any(|stmt| {
                                        let syn::Stmt::Expr(syn::Expr::MethodCall(call), _) = stmt
                                        else {
                                            return false;
                                        };
                                        if !is_self(&call.receiver) {
                                            return false;
                                        }
                                        funcs.iter().any(|helper| {
                                            helper.krate == g.krate
                                                && helper.ty == g.ty
                                                && !helper.public
                                                && helper.receiver == Receiver::Ref
                                                && !helper.returns_self
                                                && call.method == helper.name.as_str()
                                                && builder_guard_reads(&helper.block, &store.field)
                                        })
                                    }))
                        })
                        .map(|(_, g)| Reader::BuilderGuard(g.label()))
                })
                .or_else(|| {
                    corpus
                        .keep_alive
                        .contains(&(krate, store.ty.clone(), store.field.clone()))
                        .then_some(Reader::KeepAlive)
                })
                .or_else(|| {
                    funcs
                        .iter()
                        .enumerate()
                        .find(|(j, g)| {
                            *j != *b
                                && g.krate == krate
                                && g.ty.as_deref() == Some(store.ty.as_str())
                                && !g.is_trait
                                && g.public
                                && g.receiver == Receiver::Ref
                                && uses[*j].own.contains(&store.field)
                        })
                        .map(|(_, g)| Reader::PublicGetter(g.label()))
                });
            if found.is_some() {
                readers[k] = found;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut out: Vec<(Store, Option<Reader>)> =
        stores.into_iter().map(|(_, s)| s).zip(readers).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Census {
        stores: out,
        builders,
        fns: funcs.len(),
        surface_fns: surface.iter().filter(|s| **s).count(),
    }
}
