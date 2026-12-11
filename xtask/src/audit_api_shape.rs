//! `cargo xtask audit-api-shape` — public-API audit stage S2, gate half:
//! policy P1 (enums EXHAUSTIVE by default, `#[non_exhaustive]` only on a
//! registered growable enum; all-pub-field structs `#[non_exhaustive]`) and
//! policy P2 (every trait is sealed or marked user-implementable). API heat 1
//! census, enum rules inverted by API heat 2 (owner ruling 2026-10-22).
//!
//! ## What it measures
//!
//! The surface is every item reachable from the `openapp` umbrella, resolved
//! the way the w6-10 source graph resolves it
//! (`tests/misc_13/conf_w610_umbrella_reachability.rs`): `pub use` edges,
//! globs, `pub mod`s, `#[path]` modules and the three schema macros
//! (`theme_scale!`, `theme_tokens!`, `with_style_fields!`), under the same
//! three-valued cfg rule (`cfg(test)` and the `__test-support` /
//! `__runtime-internal` worlds are outside the app API; `#[doc(hidden)]` alone
//! exempts nothing). On that surface:
//!
//! * **P1 / enum (a)** — a `pub enum` carrying `#[non_exhaustive]` is a
//!   finding unless `tests/misc_13/growable_enums.txt` registers it (an INPUT
//!   enum the user builds and the framework consumes, or an OPEN-WORLD
//!   classification such as a platform error kind). Every other enum is
//!   exhaustive: the user's `match` then breaks on upgrade instead of a
//!   wildcard arm swallowing the new variant. An uninhabited marker enum
//!   (`pub enum Window {}`) is never a finding.
//! * **P1 / pending (c)** — a registered growable enum that is still
//!   exhaustive (the heat-2 work list).
//! * **P1 / variant (d)** — a struct-like variant (`Variant { .. }`) without
//!   its own `#[non_exhaustive]`, on a registered growable enum that is
//!   `#[non_exhaustive]`, is a finding. The same variants on a pending
//!   growable enum are listed as *latent* (they become findings when it flips).
//! * **P1 / home match (e)** — a `match` in one workspace crate whose arm
//!   names a variant of a registered growable enum defined in another crate.
//!   The house rule: a growable enum is matched only at home, and consumers
//!   call a method defined next to it. The walk covers every fn, impl and
//!   trait body of each crate's module tree in every cfg world (inline
//!   cfg-gated test modules in their parent's context), with paths resolved
//!   by the same resolver as the surface (`Self`, fn-local `use` aliases and
//!   globs included). Not read: a `match` inside a `macro_rules!` body,
//!   behind a module-level `use Enum::*`, in an out-of-line cfg-gated module,
//!   or in `tests/`, `examples/` and `crates/*/tests/` (the compiler names
//!   those when the enum flips). `if let`, `matches!` and `==` are not matches.
//! * **P1 / struct** — a `pub struct` with at least one field, every field
//!   `pub`, and no `#[non_exhaustive]` is a finding, unless
//!   `tests/misc_13/closed_set_structs.txt` registers it.
//! * **P1 / registry (b)** — a registry line whose premise is false (no such
//!   item in that file, not umbrella-reachable, an uninhabited enum, a struct
//!   already `#[non_exhaustive]` or not all-pub, listed twice, no reason) is a
//!   finding.
//! * **P2 / unmarked** — a reachable `pub trait` that is neither SEALED (a
//!   supertrait that resolves to a private or umbrella-unreachable trait, a
//!   hidden seal module's included: a `#[doc(hidden)] pub mod __sealed` /
//!   `__private` lets a sibling crate implement the seal, and the w6-10 graph
//!   admits it while the umbrella does not reach the module; not
//!   transitive, because a sealed supertrait may be blanket-implemented, as
//!   `ModelChannels` is for every `ModelPublisher`) nor marked
//!   USER-IMPLEMENTABLE is a finding.
//! * **P2 / marker** — the user-implementable marker is a rustdoc line that
//!   starts `User-implementable:` and names, in backticks, exactly the trait's
//!   required items (fns, associated types and consts without a default):
//!   ``/// User-implementable: required `paint`, `layout`; every other item has a default.``
//!   A list that differs from the body, or a trait that is both sealed and
//!   marked, is a finding. A marked trait MAY gain a required item in a 0.x
//!   bump (policy P2, relaxed by owner ruling 2026-10-23: the compile error in
//!   the app's impl is the migration guide, and the sealed set is the
//!   protection), but its marker line changes with it: a new required item on
//!   a marked trait whose line is stale turns it RED. No crate uses an attribute for this today
//!   (`rg -i 'user-implementable' crates` finds only prose), so the doc line is
//!   the marker.
//!
//! * **P5 / error convention** — the error set is every reachable `pub`
//!   enum or struct named `*Error` / `*Refused`, plus every workspace type in
//!   the error position of a `Result` in a reachable signature (a `pub fn`,
//!   a `pub` inherent method of a reachable type, a method of a reachable
//!   trait, nested arguments and `impl Fn` callbacks included; a `type X<T> =
//!   Result<T, E>` alias is read through; a trait impl's associated `Err` /
//!   `Error` counts; a `Result<T, Self>` hand-back is not an error position). Each member implements `Display` and
//!   `std::error::Error` (*impls*), embeds no foreign type in a field
//!   (*foreign*; a foreign type in an error position is one too) and is named
//!   `*Error` or `*Refused` (*names*). No reachable signature carries
//!   `Result<_, String>`, `Result<_, &str>` or `Result<_, Box<dyn Error>>`
//!   (*strings*). Not read: impls written by a macro, and error types only a
//!   struct field names.
//!
//! API heat 3 lane P runs one more census on the same index and surface, in
//! this leg: the A31 panic-contract and part-kind arms and the A35 `WidgetId`
//! minting arm (`crate::audit_api_contracts`).
//!
//! * **A20b / contract** — every item on `openapp_widget::Widget` is on the
//!   reviewed widget-author contract `tests/misc_13/widget_contract_items.txt`
//!   (`NAME  reason…`); an item that is not is a framework probe and belongs on
//!   the sealed `WidgetInternals`. A listed name the trait does not carry, a
//!   line listed twice or without a reason is a finding, and so is a missing
//!   or unsealed `WidgetInternals` in openapp-widget or any
//!   `impl WidgetInternals for …` in the workspace outside openapp-widget's
//!   production source (tests and examples included). API W2 (owner ruling
//!   2026-10-24): `WidgetInternals` is workspace plumbing, so an
//!   umbrella-reachable one (a root re-export or a prelude entry) is a
//!   finding, and the erasure `into_boxed_widget` is contract (a provided
//!   `Widget` method), so a `Widget` without it is one.
//!
//! The API residue lane runs one more census on the same index and surface,
//! in this leg: the A25 stage b opaque-`MaybeSignal`, A26 representation,
//! A8 trace-origin, A38 cfg-surface, A13 enum-array and A40 accessor-naming
//! arms (`crate::audit_api_residue`).
//!
//! ## The two runners
//!
//! The rules live here once. `tests/misc_13/conf_api_non_exhaustive.rs` and
//! `tests/misc_13/conf_api_trait_markers.rs` feed them the w6-10 `Graph`'s
//! reachability; this leg feeds them its own resolver (`Index`), a port of
//! the graph's `resolve` / `exports` / `reachable`. The misc_13 test
//! `the_xtask_twin_resolves_the_same_surface` pins the two surfaces equal on
//! every census shape, so the leg and the tests cannot drift apart.
//!
//! The census is RED by design until the shape heats land (the planning
//! input). `API_CENSUS_OUT=1 cargo xtask audit-api-shape` writes the P1
//! artefact under `docs/build/style-axes/reports/api-heat2/` (with the
//! per-enum inventory the classification report reads) and the P2 artefact
//! under `docs/build/style-axes/reports/api-heat1/`. Only
//! this leg writes them: a test lane takes no private dump variable (the U5-15
//! S1 rule, `openapp_env::dump_dir` is the one dump-directory policy). Exit 0 PASS, 1 FAIL (N
//! findings), 2 tool error. No allow-list beyond the two reviewed registries.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// A definition path: `[crate, module…, item]`, crate names with `_`.
pub type Id = Vec<String>;

/// The reviewed growable-enum registry (the only enums that may carry
/// `#[non_exhaustive]`), relative to the workspace root.
pub const GROWABLE_ENUMS: &str = "tests/misc_13/growable_enums.txt";
/// The closed-set struct registry (all-pub-field structs kept literal).
pub const CLOSED_STRUCTS: &str = "tests/misc_13/closed_set_structs.txt";
/// Where `API_CENSUS_OUT` writes the P1 census artefact.
pub const ARTEFACT_DIR: &str = "docs/build/style-axes/reports/api-heat2";
/// Where `API_CENSUS_OUT` writes the P2 census artefact.
pub const TRAIT_ARTEFACT_DIR: &str = "docs/build/style-axes/reports/api-heat1";
/// Where `API_CENSUS_OUT` writes the P5 census artefact.
pub const ERROR_ARTEFACT_DIR: &str = "docs/build/style-axes/reports/api-heat3";

/// The shape kinds the census reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// `pub enum`.
    Enum,
    /// `pub struct`.
    Struct,
    /// `pub trait`.
    Trait,
}

/// One production enum variant.
#[derive(Clone, Debug)]
pub struct Variant {
    /// The variant name.
    pub name: String,
    /// 1-based source line.
    pub line: usize,
    /// `Variant { .. }`.
    pub struct_like: bool,
    /// Carries its own `#[non_exhaustive]`.
    pub non_exhaustive: bool,
}

/// One declaration the census classifies.
#[derive(Clone, Debug)]
pub struct Shape {
    /// Definition path.
    pub id: Id,
    /// Enum, struct or trait.
    pub kind: Kind,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line of the name.
    pub line: usize,
    /// `#[non_exhaustive]` on the declaration.
    pub non_exhaustive: bool,
    /// Production variants (enums).
    pub variants: Vec<Variant>,
    /// Field count (structs).
    pub fields: usize,
    /// Every field is plain `pub` (structs).
    pub all_pub: bool,
    /// Named field names, in order (structs; empty for tuple structs and
    /// schema-generated ones).
    pub field_names: Vec<String>,
    /// Rustdoc lines.
    pub doc: Vec<String>,
    /// Supertrait paths as written (traits).
    pub supertraits: Vec<Id>,
    /// Items without a default (traits).
    pub required: Vec<String>,
    /// Every production item, in declaration order (traits).
    pub items: Vec<String>,
    /// Generated by a schema macro.
    pub generated: bool,
    /// Every type and trait-bound path written in the fields (structs, enum
    /// variants), nested arguments included, as written (P5 / foreign).
    pub field_types: Vec<Id>,
}

impl Shape {
    /// The module the shape is declared in.
    pub fn context(&self) -> Id {
        self.id[..self.id.len() - 1].to_vec()
    }
    /// The bare name.
    pub fn name(&self) -> &str {
        self.id.last().map(String::as_str).unwrap_or("")
    }
    /// The crate label used for counts (`crates/openapp-widgets/…` → `widgets`).
    pub fn krate(&self) -> String {
        crate_label(&self.file)
    }
}

/// One `match` arm pattern that may name an enum variant, as written (P1 / e).
#[derive(Clone, Debug)]
pub struct MatchSite {
    /// The module the `match` sits in (its first segment is the crate).
    pub context: Id,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line of the `match` keyword.
    pub line: usize,
    /// The candidate variant path: `Enum::Variant` with `Self` and fn-local
    /// `use` aliases / globs already substituted; the prefix is resolved
    /// against the surface by the census.
    pub path: Id,
}

/// The `match` walker over one item's bodies (every cfg world).
struct MatchWalker<'a> {
    context: &'a Id,
    file: &'a str,
    self_ty: Option<Id>,
    /// fn-local `use` scopes: (alias, target) and glob targets.
    aliases: Vec<Vec<(String, Id)>>,
    globs: Vec<Vec<Id>>,
    out: &'a mut Vec<MatchSite>,
}

impl MatchWalker<'_> {
    fn candidates(&self, written: &Id, bare: bool) -> Vec<Id> {
        let Some(first) = written.first() else {
            return Vec::new();
        };
        let mut found = Vec::new();
        if first == "Self" {
            if let Some(ty) = &self.self_ty {
                let mut p = ty.clone();
                p.extend_from_slice(&written[1..]);
                found.push(p);
            }
            return found;
        }
        if let Some((_, target)) = self
            .aliases
            .iter()
            .rev()
            .flatten()
            .find(|(a, _)| a == first)
        {
            let mut p = target.clone();
            p.extend_from_slice(&written[1..]);
            found.push(p);
        } else if written.len() > 1 {
            found.push(written.clone());
        }
        if written.len() == 1 && (bare || found.is_empty()) {
            for g in self.globs.iter().flatten() {
                found.push(child(g, first));
            }
        }
        found.retain(|p| p.len() > 1);
        found
    }

    fn pattern(&mut self, pat: &syn::Pat, line: usize) {
        let mut paths: Vec<(Id, bool)> = Vec::new();
        fn walk(pat: &syn::Pat, out: &mut Vec<(Id, bool)>) {
            match pat {
                syn::Pat::Path(p) => out.push((path_id(&p.path), false)),
                syn::Pat::TupleStruct(p) => {
                    out.push((path_id(&p.path), false));
                    for e in &p.elems {
                        walk(e, out);
                    }
                }
                syn::Pat::Struct(p) => {
                    out.push((path_id(&p.path), false));
                    for f in &p.fields {
                        walk(&f.pat, out);
                    }
                }
                syn::Pat::Ident(i) => {
                    out.push((vec![i.ident.to_string()], true));
                    if let Some((_, sub)) = &i.subpat {
                        walk(sub, out);
                    }
                }
                syn::Pat::Or(o) => {
                    for c in &o.cases {
                        walk(c, out);
                    }
                }
                syn::Pat::Tuple(t) => {
                    for e in &t.elems {
                        walk(e, out);
                    }
                }
                syn::Pat::Slice(s) => {
                    for e in &s.elems {
                        walk(e, out);
                    }
                }
                syn::Pat::Reference(r) => walk(&r.pat, out),
                syn::Pat::Paren(p) => walk(&p.pat, out),
                syn::Pat::Type(t) => walk(&t.pat, out),
                _ => {}
            }
        }
        walk(pat, &mut paths);
        for (written, bare) in paths {
            for path in self.candidates(&written, bare) {
                self.out.push(MatchSite {
                    context: self.context.clone(),
                    file: self.file.to_owned(),
                    line,
                    path,
                });
            }
        }
    }
}

fn self_path(ty: &syn::Type) -> Option<Id> {
    match ty {
        syn::Type::Path(p) if p.qself.is_none() => Some(path_id(&p.path)),
        _ => None,
    }
}

impl<'ast> syn::visit::Visit<'ast> for MatchWalker<'_> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        // A production module is read by `Index::add_source` in its own
        // context; an inline cfg-gated one (`#[cfg(test)] mod tests { use
        // super::*; … }`) is walked here, in its parent's context.
        if let syn::Item::Mod(m) = item {
            if !production(&m.attrs) {
                if let Some((_, items)) = &m.content {
                    for i in items {
                        self.visit_item(i);
                    }
                }
            }
            return;
        }
        // Every cfg world: a test-only match in a sibling crate breaks that
        // crate's test build when the enum flips, like a production one.
        let outer = self.self_ty.clone();
        syn::visit::visit_item(self, item);
        self.self_ty = outer;
    }
    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        let outer = std::mem::replace(&mut self.self_ty, self_path(&i.self_ty));
        syn::visit::visit_item_impl(self, i);
        self.self_ty = outer;
    }
    fn visit_block(&mut self, b: &'ast syn::Block) {
        let (mut aliases, mut globs) = (Vec::new(), Vec::new());
        for stmt in &b.stmts {
            if let syn::Stmt::Item(syn::Item::Use(u)) = stmt {
                let mut found = Vec::new();
                imports(&u.tree, &Vec::new(), false, &mut found);
                for i in found {
                    match i.alias {
                        Some(a) => aliases.push((a, i.target)),
                        None => globs.push(i.target),
                    }
                }
            }
        }
        self.aliases.push(aliases);
        self.globs.push(globs);
        syn::visit::visit_block(self, b);
        self.aliases.pop();
        self.globs.pop();
    }
    fn visit_expr_match(&mut self, m: &'ast syn::ExprMatch) {
        let line = m.match_token.span.start().line;
        for arm in &m.arms {
            self.pattern(&arm.pat, line);
        }
        syn::visit::visit_expr_match(self, m);
    }
}

// ── P5 facts: error positions, trait impls, field types ──────────────────

/// What sits in the error position of a `Result` written in a signature
/// (or in a trait impl's associated `Err` / `Error` type), as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorSlot {
    /// A text error: `String`, `&str` or `Box<dyn Error>` (P5 / strings).
    Text(&'static str),
    /// A type path as written (`Self` already substituted), resolved by the census.
    Named(Id),
    /// A one-argument (or bare) `Result` path: a `type Result<T> = …` alias,
    /// resolved by the census to the alias body's error type.
    Alias(Id),
}

/// Whose signature an error slot sits in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A `pub fn` at module level: its definition path.
    Free(Id),
    /// A `pub fn` in an inherent `impl`: the self type as written.
    Inherent(Id),
    /// A method of a trait declaration: the trait's definition path.
    TraitDef(Id),
    /// An associated `Err` / `Error` type of a trait impl, as written.
    TraitImpl {
        /// The self type.
        self_path: Id,
        /// The trait.
        trait_path: Id,
    },
}

/// One signature with at least one error slot (production cfg).
#[derive(Clone, Debug)]
pub struct Signature {
    /// The module the signature is written in.
    pub context: Id,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line of the fn (or associated type) name.
    pub line: usize,
    /// The fn or associated type name.
    pub name: String,
    /// Where it sits.
    pub owner: Owner,
    /// Its error slots, in source order.
    pub slots: Vec<ErrorSlot>,
}

/// One `impl Trait for Type` (production cfg), paths as written.
#[derive(Clone, Debug)]
pub struct ImplFact {
    /// The module the impl is written in.
    pub context: Id,
    /// The trait path.
    pub trait_path: Id,
    /// The self type path (generic arguments dropped).
    pub self_path: Id,
}

fn generic_types(args: &syn::PathArguments) -> Vec<&syn::Type> {
    match args {
        syn::PathArguments::AngleBracketed(a) => a
            .args
            .iter()
            .filter_map(|g| match g {
                syn::GenericArgument::Type(t) => Some(t),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Classify the type in a `Result`'s error position.
fn classify(ty: &syn::Type, self_ty: Option<&Id>) -> Option<ErrorSlot> {
    match ty {
        syn::Type::Reference(r) if matches!(&*r.elem, syn::Type::Path(p) if p.qself.is_none() && p.path.is_ident("str")) => {
            Some(ErrorSlot::Text("&str"))
        }
        syn::Type::Paren(p) => classify(&p.elem, self_ty),
        syn::Type::Group(g) => classify(&g.elem, self_ty),
        syn::Type::Path(p) if p.qself.is_none() => {
            let last = p.path.segments.last()?;
            if last.ident == "String" {
                return Some(ErrorSlot::Text("String"));
            }
            if last.ident == "Box" && generic_types(&last.arguments).first().is_some_and(|t| matches!(t, syn::Type::TraitObject(o)
                if o.bounds.iter().any(|b| matches!(b, syn::TypeParamBound::Trait(t) if t.path.segments.last().is_some_and(|s| s.ident == "Error"))))) {
                return Some(ErrorSlot::Text("Box<dyn Error>"));
            }
            let id = path_id(&p.path);
            // `Result<T, Self>` hands the receiver back (`Rc::try_unwrap`,
            // `MaybeSignal::into_static`): not an error position.
            if id == ["Self"] && last.arguments.is_none() {
                return None;
            }
            if id[0] == "Self" {
                let mut full = self_ty?.clone();
                full.extend_from_slice(&id[1..]);
                return Some(ErrorSlot::Named(full));
            }
            Some(ErrorSlot::Named(id))
        }
        _ => None,
    }
}

/// Every `Result` error slot in a syntax node (nested arguments, `impl Fn`
/// bounds and callback parameters included).
struct Slots<'a> {
    self_ty: Option<&'a Id>,
    out: Vec<ErrorSlot>,
}
impl<'ast> syn::visit::Visit<'ast> for Slots<'_> {
    fn visit_type_path(&mut self, p: &'ast syn::TypePath) {
        if p.qself.is_none() {
            if let Some(last) = p.path.segments.last() {
                if last.ident == "Result" {
                    let args = generic_types(&last.arguments);
                    if args.len() >= 2 {
                        if let Some(slot) = classify(args[1], self.self_ty) {
                            self.out.push(slot);
                        }
                    } else {
                        self.out.push(ErrorSlot::Alias(path_id(&p.path)));
                    }
                }
            }
        }
        syn::visit::visit_type_path(self, p);
    }
    // A body is not a signature.
    fn visit_block(&mut self, _: &'ast syn::Block) {}
}

fn signature_slots(sig: &syn::Signature, self_ty: Option<&Id>) -> Vec<ErrorSlot> {
    let mut v = Slots {
        self_ty,
        out: Vec::new(),
    };
    syn::visit::Visit::visit_signature(&mut v, sig);
    v.out
}

/// Every type and trait-bound path written in a field list.
fn type_paths(fields: &syn::Fields) -> Vec<Id> {
    struct Paths(Vec<Id>);
    impl<'ast> syn::visit::Visit<'ast> for Paths {
        fn visit_type_path(&mut self, p: &'ast syn::TypePath) {
            if p.qself.is_none() {
                self.0.push(path_id(&p.path));
            }
            syn::visit::visit_type_path(self, p);
        }
        fn visit_trait_bound(&mut self, b: &'ast syn::TraitBound) {
            self.0.push(path_id(&b.path));
            syn::visit::visit_trait_bound(self, b);
        }
    }
    let mut v = Paths(Vec::new());
    for f in fields.iter().filter(|f| production(&f.attrs)) {
        syn::visit::Visit::visit_type(&mut v, &f.ty);
    }
    v.0
}

/// `crates/openapp-widgets/src/x.rs` → `widgets`; `crates/openapp/…` → `openapp`.
pub fn crate_label(file: &str) -> String {
    let dir = file.split('/').nth(1).unwrap_or("?");
    dir.strip_prefix("openapp-").unwrap_or(dir).to_owned()
}

/// The surface a census runs against: reachability and name resolution.
pub trait Surface {
    /// Every umbrella-reachable definition / module.
    fn reachable(&self) -> &BTreeSet<Id>;
    /// Resolve `path` written in module `context` to a definition.
    fn resolve(&self, context: &Id, path: &[String]) -> Option<Id>;
    /// `Some(public)` for a definition, `None` for anything else.
    fn def_public(&self, id: &Id) -> Option<bool>;
    /// Whether `module` is a hidden seal module: a `#[doc(hidden)] pub mod`
    /// named [`SEAL_MODULES`] (P2: a supertrait defined there seals like a
    /// private one while the module is umbrella-unreachable).
    fn seal_module(&self, module: &Id) -> bool;
}

/// The names a hidden seal module may carry (`#[doc(hidden)] pub mod __sealed`
/// / `__private`): the workspace seam a sibling crate implements a seal
/// through, which the umbrella does not re-export.
pub const SEAL_MODULES: &[&str] = &["__sealed", "__private"];

/// `#[doc(hidden)]` on an item (the w6-10 graph's `doc_hidden`).
fn doc_hidden(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("doc") && matches!(&a.meta, syn::Meta::List(l)
        if l.tokens.clone().into_iter().any(|t| matches!(t, proc_macro2::TokenTree::Ident(i) if i == "hidden"))))
}

// ── cfg rule (the w6-10 census's `possible` / `production`) ────────────────

fn possible(meta: &syn::Meta) -> Option<bool> {
    match meta {
        syn::Meta::Path(p) if p.is_ident("test") => Some(false),
        syn::Meta::NameValue(n) if n.path.is_ident("feature") => match &n.value {
            syn::Expr::Lit(l) if matches!(&l.lit, syn::Lit::Str(s) if matches!(s.value().as_str(), "__test-support" | "__runtime-internal")) => {
                Some(false)
            }
            _ => None,
        },
        syn::Meta::List(l) => {
            use syn::parse::Parser;
            let Ok(args) =
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated
                    .parse2(l.tokens.clone())
            else {
                return None;
            };
            let values: Vec<_> = args.iter().map(possible).collect();
            if l.path.is_ident("not") {
                values.first().copied().flatten().map(|v| !v)
            } else if l.path.is_ident("all") {
                if values.contains(&Some(false)) {
                    Some(false)
                } else if values.iter().all(|v| *v == Some(true)) {
                    Some(true)
                } else {
                    None
                }
            } else if l.path.is_ident("any") {
                if values.contains(&Some(true)) {
                    Some(true)
                } else if values.iter().all(|v| *v == Some(false)) {
                    Some(false)
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

/// `false` only for a declaration that can exist in a test world alone.
pub fn production(attrs: &[syn::Attribute]) -> bool {
    !attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && match &a.meta {
                syn::Meta::List(l) => syn::parse2::<syn::Meta>(l.tokens.clone())
                    .ok()
                    .is_some_and(|m| possible(&m) == Some(false)),
                _ => false,
            }
    })
}

fn pub_vis(vis: &syn::Visibility) -> bool {
    matches!(vis, syn::Visibility::Public(_))
}
fn path_id(path: &syn::Path) -> Id {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}
fn child(parent: &Id, name: &str) -> Id {
    let mut id = parent.clone();
    id.push(name.into());
    id
}
/// `a::b::C`.
pub fn name(id: &Id) -> String {
    id.join("::")
}
fn has_attr(attrs: &[syn::Attribute], ident: &str) -> bool {
    attrs.iter().any(|a| a.path().is_ident(ident))
}
fn doc_lines(attrs: &[syn::Attribute]) -> Vec<String> {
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
fn line_of(ident: &proc_macro2::Ident) -> usize {
    ident.span().start().line
}

// ── the index: shapes + the module table its resolver reads ───────────────

#[derive(Clone)]
struct Import {
    alias: Option<String>,
    target: Id,
    public: bool,
}
#[derive(Default)]
struct Module {
    public: bool,
    hidden: bool,
    imports: Vec<Import>,
    externs: BTreeSet<String>,
    source_parent: Option<PathBuf>,
}
#[derive(Clone, Copy)]
struct Def {
    public: bool,
    function: bool,
}

/// Every shape declaration of the workspace, plus the module table the
/// xtask-side resolver reads (the twin of the w6-10 graph).
#[derive(Default)]
pub struct Index {
    /// Every enum / struct / trait declaration (production cfg), in source order.
    pub shapes: Vec<Shape>,
    /// Every `match` arm path that may name a variant (every cfg world; P1 / e).
    pub matches: Vec<MatchSite>,
    /// Every `pub` signature (and trait-impl `Err` / `Error` type) with an
    /// error slot (production cfg; P5).
    pub signatures: Vec<Signature>,
    /// Every trait impl (production cfg; P5 reads `Display` and `Error`).
    pub impls: Vec<ImplFact>,
    /// `type X<…> = Result<T, E>` aliases: the alias's module and E (P5).
    alias_slots: BTreeMap<Id, (Id, ErrorSlot)>,
    /// Every production fn with its panic contract and calls (API heat 3
    /// lane P; `crate::audit_api_contracts`).
    pub fns: Vec<crate::audit_api_contracts::FnSite>,
    /// Methods, const arrays, struct fields and module declarations the
    /// residue arms read (production cfg; `crate::audit_api_residue`).
    pub residue: crate::audit_api_residue::Facts,
    modules: BTreeMap<Id, Module>,
    defs: BTreeMap<Id, Def>,
    macros: BTreeMap<Id, syn::ItemMacro>,
    calls: Vec<(Id, String, syn::ItemMacro)>,
    /// Unreadable or unparsable sources (fail closed).
    pub errors: Vec<String>,
    reachable: BTreeSet<Id>,
    root: PathBuf,
}

fn imports(tree: &syn::UseTree, prefix: &Id, public: bool, out: &mut Vec<Import>) {
    match tree {
        syn::UseTree::Path(p) => {
            imports(&p.tree, &child(prefix, &p.ident.to_string()), public, out)
        }
        syn::UseTree::Name(n) => {
            let (alias, target) = if n.ident == "self" {
                (prefix.last().cloned().unwrap_or_default(), prefix.clone())
            } else {
                (n.ident.to_string(), child(prefix, &n.ident.to_string()))
            };
            out.push(Import {
                alias: Some(alias),
                target,
                public,
            });
        }
        syn::UseTree::Rename(r) => out.push(Import {
            alias: Some(r.rename.to_string()),
            target: if r.ident == "self" {
                prefix.clone()
            } else {
                child(prefix, &r.ident.to_string())
            },
            public,
        }),
        syn::UseTree::Glob(_) => out.push(Import {
            alias: None,
            target: prefix.clone(),
            public,
        }),
        syn::UseTree::Group(g) => {
            for t in &g.items {
                imports(t, prefix, public, out);
            }
        }
    }
}

/// `(field count, every field plain pub)` of a brace/paren field list as
/// written in a macro template (repetitions `$( … )*` are read through,
/// attributes skipped, `pub(crate)` is not `pub`).
fn template_fields(stream: proc_macro2::TokenStream, out: &mut Vec<bool>) {
    use proc_macro2::{Delimiter, TokenTree};
    let toks: Vec<TokenTree> = stream.into_iter().collect();
    let mut vis: Option<bool> = None;
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            TokenTree::Ident(id) if id == "pub" => {
                if matches!(toks.get(i + 1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
                {
                    vis = Some(false);
                    i += 1;
                } else {
                    vis = Some(true);
                }
            }
            TokenTree::Punct(p)
                if p.as_char() == '#'
                    && matches!(toks.get(i + 1), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Bracket) =>
            {
                i += 1;
            }
            TokenTree::Punct(p) if p.as_char() == '$' => {
                if let Some(TokenTree::Group(g)) = toks.get(i + 1) {
                    template_fields(g.stream(), out);
                    i += 1;
                } else {
                    i += 1;
                } // `$name`
            }
            TokenTree::Punct(p)
                if p.as_char() == ':'
                    && p.spacing() == proc_macro2::Spacing::Alone
                    && !matches!(i.checked_sub(1).and_then(|j| toks.get(j)), Some(TokenTree::Punct(q)) if q.as_char() == ':') =>
            {
                out.push(vis == Some(true));
                // skip the type to the next top-level comma
                let mut depth = 0i32;
                while i + 1 < toks.len() {
                    match &toks[i + 1] {
                        TokenTree::Punct(q) if q.as_char() == '<' => depth += 1,
                        TokenTree::Punct(q) if q.as_char() == '>' => depth -= 1,
                        TokenTree::Punct(q) if q.as_char() == ',' && depth <= 0 => break,
                        _ => {}
                    }
                    i += 1;
                }
                vis = None;
            }
            TokenTree::Punct(p) if p.as_char() == ',' => vis = None,
            _ => {}
        }
        i += 1;
    }
}

/// The brace group after `struct <name>` (or `struct $var`) in a template,
/// and whether an `non_exhaustive` attribute ident precedes it.
fn template_struct(
    stream: &proc_macro2::TokenStream,
    wanted: Option<&str>,
) -> Option<(String, proc_macro2::TokenStream, bool)> {
    use proc_macro2::TokenTree;
    let toks: Vec<TokenTree> = stream.clone().into_iter().collect();
    for i in 0..toks.len() {
        if !matches!(&toks[i], TokenTree::Ident(id) if id == "struct") {
            continue;
        }
        let (declared, body_at) = match (toks.get(i + 1), toks.get(i + 2)) {
            (Some(TokenTree::Punct(p)), Some(TokenTree::Ident(v))) if p.as_char() == '$' => {
                (format!("${v}"), i + 3)
            }
            (Some(TokenTree::Ident(n)), _) => (n.to_string(), i + 2),
            _ => continue,
        };
        if wanted.is_some_and(|w| w != declared) {
            continue;
        }
        let Some(TokenTree::Group(body)) = toks.get(body_at) else {
            continue;
        };
        // Attributes written in the template just before this declaration.
        let mut marked = false;
        let mut j = i;
        while j > 0 {
            j -= 1;
            match &toks[j] {
                TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Bracket => {
                    marked |= g
                        .stream()
                        .into_iter()
                        .any(|t| matches!(t, TokenTree::Ident(id) if id == "non_exhaustive"))
                }
                TokenTree::Punct(p)
                    if p.as_char() == '#' || p.as_char() == '$' || p.as_char() == '*' => {}
                TokenTree::Ident(id) if id == "pub" => {}
                TokenTree::Group(g) if g.delimiter() == proc_macro2::Delimiter::Parenthesis => {} // $(#[$outer])*
                _ => break,
            }
        }
        return Some((declared, body.stream(), marked));
    }
    // The expansion sits inside a macro arm's `{ … }` group.
    toks.iter().find_map(|t| match t {
        TokenTree::Group(g) => template_struct(&g.stream(), wanted),
        _ => None,
    })
}

impl Index {
    /// Read one module's items (the twin of `Graph::source`).
    pub fn add_source(
        &mut self,
        context: Id,
        file: &str,
        items: &[syn::Item],
        directory: Option<&Path>,
    ) {
        self.modules.entry(context.clone()).or_default();
        for item in items {
            let mut walker = MatchWalker {
                context: &context,
                file,
                self_ty: None,
                aliases: Vec::new(),
                globs: Vec::new(),
                out: &mut self.matches,
            };
            syn::visit::Visit::visit_item(&mut walker, item);
            crate::audit_api_contracts::collect(&mut self.fns, &context, file, item);
            crate::audit_api_residue::collect(&mut self.residue, &context, file, item);
            match item {
                syn::Item::Use(u) if production(&u.attrs) => {
                    let mut found = Vec::new();
                    imports(&u.tree, &Vec::new(), pub_vis(&u.vis), &mut found);
                    if let Some(m) = self.modules.get_mut(&context) {
                        m.imports.extend(found);
                    }
                }
                syn::Item::Mod(m) if production(&m.attrs) => {
                    let id = child(&context, &m.ident.to_string());
                    self.modules.entry(id.clone()).or_default().public = pub_vis(&m.vis);
                    if let Some(module) = self.modules.get_mut(&id) {
                        module.hidden = doc_hidden(&m.attrs);
                    }
                    if let Some((_, nested)) = &m.content {
                        let nested_dir = directory.map(|dir| dir.join(m.ident.to_string()));
                        if let Some(module) = self.modules.get_mut(&id) {
                            module.source_parent = nested_dir.clone();
                        }
                        self.add_source(id, file, nested, nested_dir.as_deref());
                    } else if let Some(dir) = directory {
                        let explicit = m.attrs.iter().find_map(|a| match &a.meta {
                            syn::Meta::NameValue(n) if n.path.is_ident("path") => match &n.value {
                                syn::Expr::Lit(syn::ExprLit {
                                    lit: syn::Lit::Str(s),
                                    ..
                                }) => Some(
                                    self.modules
                                        .get(&context)
                                        .and_then(|m| m.source_parent.clone())
                                        .unwrap_or_else(|| dir.to_owned())
                                        .join(s.value()),
                                ),
                                _ => None,
                            },
                            _ => None,
                        });
                        let flat = dir.join(format!("{}.rs", m.ident));
                        let path = explicit.unwrap_or_else(|| {
                            if flat.exists() {
                                flat
                            } else {
                                dir.join(m.ident.to_string()).join("mod.rs")
                            }
                        });
                        if !path.exists() {
                            self.errors.push(format!(
                                "{}: missing source module {}",
                                name(&context),
                                path.display()
                            ));
                            continue;
                        }
                        let parsed = match std::fs::read_to_string(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|t| syn::parse_file(&t).map_err(|e| e.to_string()))
                        {
                            Ok(p) => p,
                            Err(e) => {
                                self.errors.push(format!("{}: {e}", path.display()));
                                continue;
                            }
                        };
                        let next = if path.file_name().is_some_and(|f| f == "mod.rs") {
                            path.parent().map(Path::to_owned).unwrap_or_default()
                        } else {
                            path.with_extension("")
                        };
                        if let Some(module) = self.modules.get_mut(&id) {
                            module.source_parent = path.parent().map(Path::to_owned);
                        }
                        let rel = self.relative(&path);
                        self.add_source(id, &rel, &parsed.items, Some(&next));
                    }
                }
                syn::Item::Struct(s) if production(&s.attrs) => {
                    let id = child(&context, &s.ident.to_string());
                    self.def(&id, pub_vis(&s.vis), false);
                    let vis: Vec<bool> = s.fields.iter().map(|f| pub_vis(&f.vis)).collect();
                    let field_names = s
                        .fields
                        .iter()
                        .filter_map(|f| f.ident.as_ref().map(ToString::to_string))
                        .collect();
                    self.shapes.push(Shape {
                        id,
                        kind: Kind::Struct,
                        file: file.into(),
                        line: line_of(&s.ident),
                        non_exhaustive: has_attr(&s.attrs, "non_exhaustive"),
                        variants: Vec::new(),
                        fields: vis.len(),
                        all_pub: vis.iter().all(|v| *v),
                        field_names,
                        doc: doc_lines(&s.attrs),
                        supertraits: Vec::new(),
                        required: Vec::new(),
                        items: Vec::new(),
                        generated: false,
                        field_types: type_paths(&s.fields),
                    });
                }
                syn::Item::Enum(e) if production(&e.attrs) => {
                    let id = child(&context, &e.ident.to_string());
                    self.def(&id, pub_vis(&e.vis), false);
                    let variants = e
                        .variants
                        .iter()
                        .filter(|v| production(&v.attrs))
                        .map(|v| Variant {
                            name: v.ident.to_string(),
                            line: line_of(&v.ident),
                            struct_like: matches!(v.fields, syn::Fields::Named(_)),
                            non_exhaustive: has_attr(&v.attrs, "non_exhaustive"),
                        })
                        .collect();
                    self.shapes.push(Shape {
                        id,
                        kind: Kind::Enum,
                        file: file.into(),
                        line: line_of(&e.ident),
                        non_exhaustive: has_attr(&e.attrs, "non_exhaustive"),
                        variants,
                        fields: 0,
                        all_pub: false,
                        field_names: Vec::new(),
                        doc: doc_lines(&e.attrs),
                        supertraits: Vec::new(),
                        required: Vec::new(),
                        items: Vec::new(),
                        generated: false,
                        field_types: e
                            .variants
                            .iter()
                            .filter(|v| production(&v.attrs))
                            .flat_map(|v| type_paths(&v.fields))
                            .collect(),
                    });
                }
                syn::Item::Trait(t) if production(&t.attrs) => {
                    let id = child(&context, &t.ident.to_string());
                    self.def(&id, pub_vis(&t.vis), false);
                    let supertraits = t
                        .supertraits
                        .iter()
                        .filter_map(|b| match b {
                            syn::TypeParamBound::Trait(b) => Some(path_id(&b.path)),
                            _ => None,
                        })
                        .collect();
                    let (mut required, mut items) = (Vec::new(), Vec::new());
                    for member in t.items.iter() {
                        if let syn::TraitItem::Fn(f) = member {
                            let slots = signature_slots(&f.sig, None);
                            if production(&f.attrs) && !slots.is_empty() {
                                self.signatures.push(Signature {
                                    context: context.clone(),
                                    file: file.into(),
                                    line: line_of(&f.sig.ident),
                                    name: f.sig.ident.to_string(),
                                    owner: Owner::TraitDef(id.clone()),
                                    slots,
                                });
                            }
                        }
                    }
                    for member in &t.items {
                        let (ident, default) = match member {
                            syn::TraitItem::Fn(f) if production(&f.attrs) => {
                                (f.sig.ident.to_string(), f.default.is_some())
                            }
                            syn::TraitItem::Type(a) if production(&a.attrs) => {
                                (a.ident.to_string(), a.default.is_some())
                            }
                            syn::TraitItem::Const(c) if production(&c.attrs) => {
                                (c.ident.to_string(), c.default.is_some())
                            }
                            _ => continue,
                        };
                        if !default {
                            required.push(ident.clone());
                        }
                        items.push(ident);
                    }
                    self.shapes.push(Shape {
                        id,
                        kind: Kind::Trait,
                        file: file.into(),
                        line: line_of(&t.ident),
                        non_exhaustive: false,
                        variants: Vec::new(),
                        fields: 0,
                        all_pub: false,
                        field_names: Vec::new(),
                        doc: doc_lines(&t.attrs),
                        supertraits,
                        required,
                        items,
                        generated: false,
                        field_types: Vec::new(),
                    });
                }
                syn::Item::Type(t) if production(&t.attrs) => {
                    let id = child(&context, &t.ident.to_string());
                    self.def(&id, pub_vis(&t.vis), false);
                    if let syn::Type::Path(p) = &*t.ty {
                        if let Some(last) = p
                            .path
                            .segments
                            .last()
                            .filter(|l| p.qself.is_none() && l.ident == "Result")
                        {
                            if let Some(slot) = generic_types(&last.arguments)
                                .get(1)
                                .and_then(|e| classify(e, None))
                            {
                                self.alias_slots.insert(id, (context.clone(), slot));
                            }
                        }
                    }
                }
                syn::Item::Impl(i) if production(&i.attrs) => {
                    let Some(self_written) = self_path(&i.self_ty) else {
                        continue;
                    };
                    match &i.trait_ {
                        None => {
                            for member in &i.items {
                                let syn::ImplItem::Fn(f) = member else {
                                    continue;
                                };
                                if !production(&f.attrs) || !pub_vis(&f.vis) {
                                    continue;
                                }
                                let slots = signature_slots(&f.sig, Some(&self_written));
                                if slots.is_empty() {
                                    continue;
                                }
                                self.signatures.push(Signature {
                                    context: context.clone(),
                                    file: file.into(),
                                    line: line_of(&f.sig.ident),
                                    name: f.sig.ident.to_string(),
                                    owner: Owner::Inherent(self_written.clone()),
                                    slots,
                                });
                            }
                        }
                        Some((_, trait_path, _)) => {
                            let trait_written = path_id(trait_path);
                            self.impls.push(ImplFact {
                                context: context.clone(),
                                trait_path: trait_written.clone(),
                                self_path: self_written.clone(),
                            });
                            for member in &i.items {
                                let syn::ImplItem::Type(a) = member else {
                                    continue;
                                };
                                if !production(&a.attrs)
                                    || !(a.ident == "Err" || a.ident == "Error")
                                {
                                    continue;
                                }
                                let Some(slot) = classify(&a.ty, Some(&self_written)) else {
                                    continue;
                                };
                                self.signatures.push(Signature {
                                    context: context.clone(),
                                    file: file.into(),
                                    line: line_of(&a.ident),
                                    name: a.ident.to_string(),
                                    owner: Owner::TraitImpl {
                                        self_path: self_written.clone(),
                                        trait_path: trait_written.clone(),
                                    },
                                    slots: vec![slot],
                                });
                            }
                        }
                    }
                }
                syn::Item::Fn(f) if production(&f.attrs) => {
                    self.def(
                        &child(&context, &f.sig.ident.to_string()),
                        pub_vis(&f.vis),
                        true,
                    );
                    let slots = signature_slots(&f.sig, None);
                    if pub_vis(&f.vis) && !slots.is_empty() {
                        self.signatures.push(Signature {
                            context: context.clone(),
                            file: file.into(),
                            line: line_of(&f.sig.ident),
                            name: f.sig.ident.to_string(),
                            owner: Owner::Free(child(&context, &f.sig.ident.to_string())),
                            slots,
                        });
                    }
                    for attr in &f.attrs {
                        if attr.path().is_ident("proc_macro_derive") {
                            if let syn::Meta::List(list) = &attr.meta {
                                if let Some(proc_macro2::TokenTree::Ident(derive)) =
                                    list.tokens.clone().into_iter().next()
                                {
                                    self.modules
                                        .entry(vec![context[0].clone()])
                                        .or_default()
                                        .imports
                                        .push(Import {
                                            alias: Some(derive.to_string()),
                                            target: vec!["crate".into(), f.sig.ident.to_string()],
                                            public: true,
                                        });
                                }
                            }
                        }
                    }
                }
                syn::Item::Const(c) if production(&c.attrs) => self.def(
                    &child(&context, &c.ident.to_string()),
                    pub_vis(&c.vis),
                    false,
                ),
                syn::Item::Static(c) if production(&c.attrs) => self.def(
                    &child(&context, &c.ident.to_string()),
                    pub_vis(&c.vis),
                    false,
                ),
                syn::Item::Macro(m) if m.ident.is_some() => {
                    let ident = m
                        .ident
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    let id = child(&context, &ident);
                    let exported = has_attr(&m.attrs, "macro_export");
                    if context.len() > 1 && exported {
                        let mut target = vec!["crate".to_string()];
                        target.extend_from_slice(&id[1..]);
                        self.modules
                            .entry(vec![context[0].clone()])
                            .or_default()
                            .imports
                            .push(Import {
                                alias: Some(ident.clone()),
                                target,
                                public: true,
                            });
                    }
                    self.macros.insert(id.clone(), m.clone());
                    self.defs.insert(
                        id,
                        Def {
                            public: exported,
                            function: false,
                        },
                    );
                }
                syn::Item::Macro(m) if production(&m.attrs) => {
                    self.calls
                        .push((context.clone(), file.to_owned(), m.clone()))
                }
                _ => {}
            }
        }
    }

    fn def(&mut self, id: &Id, public: bool, function: bool) {
        let entry = self
            .defs
            .entry(id.clone())
            .or_insert(Def { public, function });
        entry.public |= public;
    }

    /// The three schema macros declare public types (the twin of
    /// `Graph::generated`): read their declarations from the invocation and
    /// their field visibility from the template.
    fn generated(&mut self) {
        for (context, file, call) in self.calls.clone() {
            let Some(last) = call.mac.path.segments.last() else {
                continue;
            };
            let line = last.ident.span().start().line;
            let Some(owner) = self.resolve(&context, &path_id(&call.mac.path)) else {
                continue;
            };
            let Some(template) = self.macros.get(&owner).map(|m| m.mac.tokens.clone()) else {
                continue;
            };
            let mut declared: Vec<(String, Kind, usize, bool, Vec<bool>)> = Vec::new();
            match last.ident.to_string().as_str() {
                "theme_scale" => {
                    let parsed = syn::parse::Parser::parse2(
                        |input: syn::parse::ParseStream<'_>| {
                            let attrs = input.call(syn::Attribute::parse_outer)?;
                            input.parse::<syn::Token![pub]>()?;
                            input.parse::<syn::Token![struct]>()?;
                            let ident: syn::Ident = input.parse()?;
                            let _rest: proc_macro2::TokenStream = input.parse()?;
                            Ok((attrs, ident))
                        },
                        call.mac.tokens.clone(),
                    );
                    let Ok((attrs, ident)) = parsed else {
                        self.errors
                            .push(format!("{file}:{line}: theme_scale! grammar"));
                        continue;
                    };
                    let Some((_, body, marked)) = template_struct(&template, Some("$T")) else {
                        self.errors
                            .push(format!("{file}:{line}: theme_scale! template"));
                        continue;
                    };
                    let mut vis = Vec::new();
                    template_fields(body, &mut vis);
                    declared.push((
                        ident.to_string(),
                        Kind::Struct,
                        line_of(&ident),
                        marked || has_attr(&attrs, "non_exhaustive"),
                        vis,
                    ));
                }
                "theme_tokens" => {
                    let parsed = syn::parse::Parser::parse2(
                        |input: syn::parse::ParseStream<'_>| {
                            let mut out = Vec::new();
                            for kind in ["struct", "enum", "enum"] {
                                let attrs = input.call(syn::Attribute::parse_outer)?;
                                input.parse::<syn::Token![pub]>()?;
                                let actual =
                                    input.call(<syn::Ident as syn::ext::IdentExt>::parse_any)?;
                                if actual != kind {
                                    return Err(syn::Error::new(
                                        actual.span(),
                                        "theme schema declaration kind",
                                    ));
                                }
                                let ident: syn::Ident = input.parse()?;
                                input.parse::<syn::Token![;]>()?;
                                out.push((attrs, ident, kind));
                            }
                            let _rest: proc_macro2::TokenStream = input.parse()?;
                            Ok(out)
                        },
                        call.mac.tokens.clone(),
                    );
                    let Ok(decls) = parsed else {
                        self.errors
                            .push(format!("{file}:{line}: theme_tokens! grammar"));
                        continue;
                    };
                    for (attrs, ident, kind) in decls {
                        if kind == "struct" {
                            let Some((_, body, marked)) =
                                template_struct(&template, Some(&ident.to_string()))
                            else {
                                self.errors
                                    .push(format!("{file}:{line}: theme_tokens! template"));
                                continue;
                            };
                            let mut vis = Vec::new();
                            template_fields(body, &mut vis);
                            declared.push((
                                ident.to_string(),
                                Kind::Struct,
                                line_of(&ident),
                                marked || has_attr(&attrs, "non_exhaustive"),
                                vis,
                            ));
                        } else {
                            declared.push((
                                ident.to_string(),
                                Kind::Enum,
                                line_of(&ident),
                                has_attr(&attrs, "non_exhaustive"),
                                Vec::new(),
                            ));
                        }
                    }
                }
                "with_style_fields" => {
                    let mut tokens = call.mac.tokens.clone().into_iter();
                    let Some(proc_macro2::TokenTree::Ident(callback)) = tokens.next() else {
                        continue;
                    };
                    let rest: proc_macro2::TokenStream = tokens.skip(1).collect(); // `;`
                    let attrs = syn::parse::Parser::parse2(syn::Attribute::parse_outer, rest)
                        .unwrap_or_default();
                    let Some(target) = self.resolve(&context, &[callback.to_string()]) else {
                        continue;
                    };
                    let Some(callback_template) =
                        self.macros.get(&target).map(|m| m.mac.tokens.clone())
                    else {
                        continue;
                    };
                    let Some((decl, body, marked)) = template_struct(&callback_template, None)
                    else {
                        continue;
                    };
                    let mut vis = Vec::new();
                    template_fields(body, &mut vis);
                    declared.push((
                        decl,
                        Kind::Struct,
                        line,
                        marked || has_attr(&attrs, "non_exhaustive"),
                        vis,
                    ));
                }
                _ => continue,
            }
            for (decl, kind, line, non_exhaustive, vis) in declared {
                let id = child(&context, &decl);
                self.def(&id, true, false);
                self.shapes.push(Shape {
                    id,
                    kind,
                    file: file.clone(),
                    line,
                    non_exhaustive,
                    // A generated enum's variants are the table's unit rows.
                    variants: if kind == Kind::Enum {
                        vec![Variant {
                            name: "<table rows>".into(),
                            line,
                            struct_like: false,
                            non_exhaustive: false,
                        }]
                    } else {
                        Vec::new()
                    },
                    fields: vis.len(),
                    all_pub: !vis.is_empty() && vis.iter().all(|v| *v),
                    field_names: Vec::new(),
                    doc: Vec::new(),
                    supertraits: Vec::new(),
                    required: Vec::new(),
                    items: Vec::new(),
                    generated: true,
                    field_types: Vec::new(),
                });
            }
        }
    }

    /// The twin of `Graph::resolve` (type and value namespaces as the graph has them).
    pub fn resolve_depth(&self, context: &Id, path: &[String], depth: usize) -> Option<Id> {
        if path.is_empty() || depth > 60 || context.is_empty() {
            return None;
        }
        let mut rest = path;
        let mut base = context.clone();
        match rest[0].as_str() {
            "crate" => {
                base.truncate(1);
                rest = &rest[1..];
            }
            "self" => {
                rest = &rest[1..];
            }
            "super" => {
                while rest.first().is_some_and(|p| p == "super") {
                    base.pop();
                    rest = &rest[1..];
                }
            }
            first if self.modules.contains_key(&vec![first.to_owned()]) => {
                base = vec![first.to_owned()];
                rest = &rest[1..];
            }
            first
                if (self
                    .modules
                    .get(&vec![context[0].clone()])
                    .is_some_and(|m| m.externs.contains(first))
                    || matches!(first, "std" | "core" | "alloc" | "proc_macro"))
                    && !self.modules.contains_key(&child(context, first))
                    && !self.defs.contains_key(&child(context, first))
                    && !self.modules.get(context).is_some_and(|m| {
                        m.imports
                            .iter()
                            .any(|e| e.alias.as_deref() == Some(first) && e.target != [first])
                    }) =>
            {
                return Some(path.to_vec())
            }
            _ => (),
        }
        if rest.is_empty() {
            return Some(base);
        }
        let direct = child(&base, &rest[0]);
        if self.defs.contains_key(&direct) {
            return Some(direct);
        }
        if self.modules.contains_key(&direct) && rest.len() > 1 {
            return self.resolve_depth(&direct, &rest[1..], depth + 1);
        }
        if let Some(module) = self.modules.get(&base) {
            let mut value_export = None;
            for edge in &module.imports {
                if edge.alias.as_deref() == Some(&rest[0]) {
                    let Some(target) = self.resolve_depth(&base, &edge.target, depth + 1) else {
                        continue;
                    };
                    if rest.len() == 1 {
                        if self.defs.get(&target).is_some_and(|d| d.function) {
                            value_export = Some(target);
                            continue;
                        }
                        return Some(target);
                    }
                    if !self.modules.contains_key(&vec![target[0].clone()]) {
                        let mut full = target;
                        full.extend_from_slice(&rest[1..]);
                        return Some(full);
                    }
                    return self.resolve_depth(&target, &rest[1..], depth + 1);
                }
            }
            if value_export.is_some() {
                return value_export;
            }
            if self.modules.contains_key(&direct) && rest.len() == 1 {
                return Some(direct);
            }
            for edge in module.imports.iter().filter(|e| e.alias.is_none()) {
                if let Some(target) = self.resolve_depth(&base, &edge.target, depth + 1) {
                    if let Some(found) = self.resolve_depth(&target, rest, depth + 1) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    fn exports(&self, module: &Id, seen: &mut BTreeSet<Id>, out: &mut BTreeSet<Id>) {
        if !seen.insert(module.clone()) {
            return;
        }
        for (id, def) in self.defs.range(module.clone()..) {
            if !id.starts_with(module) {
                break;
            }
            if id.len() == module.len() + 1 && def.public {
                out.insert(id.clone());
            }
        }
        for (id, child) in self.modules.range(module.clone()..) {
            if !id.starts_with(module) {
                break;
            }
            if id.len() == module.len() + 1 && child.public {
                out.insert(id.clone());
            }
        }
        if let Some(m) = self.modules.get(module) {
            for edge in m.imports.iter().filter(|e| e.public) {
                if let Some(target) = self.resolve_depth(module, &edge.target, 0) {
                    if edge.alias.is_some() {
                        out.insert(target);
                    } else {
                        self.exports(&target, seen, out);
                    }
                }
            }
        }
    }

    fn compute_reachable(&self, root: &Id) -> BTreeSet<Id> {
        let mut todo = VecDeque::from([root.clone()]);
        let mut seen = BTreeSet::new();
        while let Some(id) = todo.pop_front() {
            if !seen.insert(id.clone()) {
                continue;
            }
            if self.modules.contains_key(&id) {
                let mut entries = BTreeSet::new();
                self.exports(&id, &mut BTreeSet::new(), &mut entries);
                todo.extend(entries);
            }
        }
        seen
    }
}

impl Index {
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// Index every workspace crate under `crates/` (the twin of the w6-10
    /// `workspace()`), expand the schema macros and resolve the surface of
    /// the `openapp` umbrella.
    pub fn workspace(root: &Path) -> Index {
        let mut index = Index {
            root: root.to_owned(),
            ..Index::default()
        };
        let mut dirs: Vec<PathBuf> = match std::fs::read_dir(root.join("crates")) {
            Ok(entries) => entries.filter_map(Result::ok).map(|e| e.path()).collect(),
            Err(e) => {
                index.errors.push(format!("crates/: {e}"));
                return index;
            }
        };
        dirs.sort();
        for dir in dirs {
            let manifest = dir.join("Cargo.toml");
            if !manifest.exists() || !dir.join("src/lib.rs").exists() {
                continue;
            }
            let table: toml::Table = match std::fs::read_to_string(&manifest)
                .map_err(|e| e.to_string())
                .and_then(|t| t.parse().map_err(|e: toml::de::Error| e.to_string()))
            {
                Ok(t) => t,
                Err(e) => {
                    index.errors.push(format!("{}: {e}", manifest.display()));
                    continue;
                }
            };
            let Some(package) = table
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
            else {
                continue;
            };
            let id = vec![package.replace('-', "_")];
            let lib = dir.join("src/lib.rs");
            let parsed = match std::fs::read_to_string(&lib)
                .map_err(|e| e.to_string())
                .and_then(|t| syn::parse_file(&t).map_err(|e| e.to_string()))
            {
                Ok(p) => p,
                Err(e) => {
                    index.errors.push(format!("{}: {e}", lib.display()));
                    continue;
                }
            };
            index.modules.entry(id.clone()).or_default().source_parent = Some(dir.join("src"));
            let rel = index.relative(&lib);
            index.add_source(id.clone(), &rel, &parsed.items, Some(&dir.join("src")));
            let mut externs = BTreeSet::new();
            for key in ["dependencies", "build-dependencies"] {
                if let Some(deps) = table.get(key).and_then(toml::Value::as_table) {
                    externs.extend(deps.keys().map(|n| n.replace('-', "_")));
                }
            }
            if let Some(targets) = table.get("target").and_then(toml::Value::as_table) {
                for target in targets.values() {
                    if let Some(deps) = target.get("dependencies").and_then(toml::Value::as_table) {
                        externs.extend(deps.keys().map(|n| n.replace('-', "_")));
                    }
                }
            }
            if let Some(m) = index.modules.get_mut(&id) {
                m.externs = externs;
            }
        }
        index.finish(&vec!["openapp".into()]);
        index
    }

    /// Every workspace crate root the index read.
    pub fn crate_roots(&self) -> Vec<Id> {
        self.modules
            .keys()
            .filter(|id| id.len() == 1)
            .cloned()
            .collect()
    }

    /// The union of every workspace crate's own public surface (what a
    /// direct dependent of that crate reaches through `pub` paths).
    pub fn crate_public(&self) -> BTreeSet<Id> {
        self.crate_roots()
            .iter()
            .flat_map(|root| self.compute_reachable(root))
            .collect()
    }

    /// Expand the schema macros and resolve the surface from `root`.
    pub fn finish(&mut self, root: &Id) {
        self.generated();
        self.reachable = self.compute_reachable(root);
    }

    /// A synthetic crate (discriminator controls): like `Graph::source` with
    /// no directory.
    pub fn synthetic(&mut self, krate: &str, file: &str, source: &str) {
        let parsed =
            syn::parse_file(source).unwrap_or_else(|e| panic!("synthetic source {krate}: {e}"));
        self.add_source(vec![krate.into()], file, &parsed.items, None);
    }

    /// A crate name a synthetic crate names as a dependency (the twin of
    /// `Graph::declare_extern`).
    pub fn declare_extern(&mut self, root: &str, krate: &str) {
        self.modules
            .entry(vec![root.to_owned()])
            .or_default()
            .externs
            .insert(krate.to_owned());
    }

    /// The shapes with this definition path.
    pub fn shapes_of<'a>(&'a self, id: &'a Id) -> impl Iterator<Item = &'a Shape> + 'a {
        self.shapes.iter().filter(move |s| &s.id == id)
    }
}

impl Surface for Index {
    fn reachable(&self) -> &BTreeSet<Id> {
        &self.reachable
    }
    fn resolve(&self, context: &Id, path: &[String]) -> Option<Id> {
        self.resolve_depth(context, path, 0)
    }
    fn def_public(&self, id: &Id) -> Option<bool> {
        self.defs.get(id).map(|d| d.public)
    }
    fn seal_module(&self, module: &Id) -> bool {
        module
            .last()
            .is_some_and(|n| SEAL_MODULES.contains(&n.as_str()))
            && self
                .modules
                .get(module)
                .is_some_and(|m| m.public && m.hidden)
    }
}

// ── registries ────────────────────────────────────────────────────────────

/// One closed-set registry line: `NAME  defining/file.rs  reason…`.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Bare item name.
    pub name: String,
    /// Workspace-relative defining file.
    pub file: String,
    /// One-line reason the set can never grow.
    pub reason: String,
    /// 1-based registry line.
    pub line: usize,
}

/// Parse a registry; `#` and blank lines are skipped.
pub fn parse_registry(text: &str) -> Vec<Entry> {
    text.lines()
        .enumerate()
        .filter_map(|(n, raw)| {
            let l = raw.trim();
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            let mut parts = l.split_whitespace();
            let name = parts.next().unwrap_or("").to_owned();
            let file = parts.next().unwrap_or("").to_owned();
            let reason = parts.collect::<Vec<_>>().join(" ");
            Some(Entry {
                name,
                file,
                reason,
                line: n + 1,
            })
        })
        .collect()
}

/// Read a registry from the workspace (a missing file is an empty registry
/// plus a premise finding, never a silent pass).
pub fn read_registry(root: &Path, rel: &str) -> Result<Vec<Entry>, String> {
    std::fs::read_to_string(root.join(rel))
        .map(|t| parse_registry(&t))
        .map_err(|e| format!("{rel}: {e}"))
}

// ── P1: the enum / struct shape census ────────────────────────────────────

/// One finding, named exactly.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// Definition path (`crate::module::Item` or `…::Enum::Variant`).
    pub item: String,
    /// What is wrong, and which rule.
    pub why: String,
}

impl Finding {
    /// `file:line item — why`.
    pub fn render(&self) -> String {
        format!("{}:{} {} — {}", self.file, self.line, self.item, self.why)
    }
    /// Count label.
    pub fn krate(&self) -> String {
        crate_label(&self.file)
    }
}

/// One inspected enum, for the census inventory (the classification
/// report's source of truth for attributes and cross-crate matches).
#[derive(Clone, Debug)]
pub struct EnumRow {
    /// Definition path.
    pub item: String,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// `#[non_exhaustive]` on the declaration.
    pub non_exhaustive: bool,
    /// Registered in `growable_enums.txt`.
    pub growable: bool,
    /// Production variants (a schema-generated enum counts its table as one).
    pub variants: usize,
    /// `match` sites in other workspace crates: `crate file:line`, sorted.
    pub foreign_matches: Vec<String>,
}

/// The P1 census.
#[derive(Debug, Default)]
pub struct ShapeCensus {
    /// (a) `#[non_exhaustive]` enums outside the growable registry.
    pub enums: Vec<Finding>,
    /// (c) registered growable enums that are still exhaustive.
    pub pending: Vec<Finding>,
    /// (d) struct-like variants without their own attribute, on a
    /// `#[non_exhaustive]` growable enum.
    pub variants: Vec<Finding>,
    /// (e) `match` sites naming a growable enum's variant outside its
    /// defining crate.
    pub foreign_matches: Vec<Finding>,
    /// All-pub-field structs without the attribute.
    pub structs: Vec<Finding>,
    /// (b) registry lines whose premise is false.
    pub registry: Vec<Finding>,
    /// Struct-like variants on pending growable enums.
    pub latent_variants: Vec<Finding>,
    /// Every inspected enum (markers aside), in census order.
    pub inventory: Vec<EnumRow>,
    /// Reachable shapes inspected, by kind (non-vacuity).
    pub inspected: BTreeMap<Kind, usize>,
    /// Uninhabited marker enums, never a finding.
    pub markers: Vec<String>,
}

impl ShapeCensus {
    /// Every finding of the shape arms that must reach zero ((a), (d) and the
    /// struct arm; (c) and (e) are the heat-2 work lists).
    pub fn shape_findings(&self) -> usize {
        self.enums.len() + self.variants.len() + self.structs.len()
    }
}

fn premise(
    entries: &[Entry],
    registry: &str,
    kind: Kind,
    index: &Index,
    surface: &dyn Surface,
    out: &mut Vec<Finding>,
) {
    let mut seen = BTreeSet::new();
    for e in entries {
        let finding = |why: String| Finding {
            file: registry.into(),
            line: e.line,
            item: e.name.clone(),
            why,
        };
        if !seen.insert((e.name.clone(), e.file.clone())) {
            out.push(finding("registry entry is listed twice".into()));
            continue;
        }
        if e.file.is_empty() || e.reason.is_empty() {
            out.push(finding(
                "registry entry needs NAME, defining file and a one-line reason".into(),
            ));
            continue;
        }
        let named: Vec<&Shape> = index
            .shapes
            .iter()
            .filter(|s| s.name() == e.name && s.file == e.file && s.kind == kind)
            .collect();
        let what = if kind == Kind::Enum {
            "pub enum"
        } else {
            "pub struct"
        };
        if named.is_empty() {
            out.push(finding(format!(
                "false premise: no {what} {} is declared in {}",
                e.name, e.file
            )));
            continue;
        }
        let reachable: Vec<&&Shape> = named
            .iter()
            .filter(|s| surface.reachable().contains(&s.id))
            .collect();
        if reachable.is_empty() {
            out.push(finding(format!(
                "false premise: {} is not umbrella-reachable",
                name(&named[0].id)
            )));
            continue;
        }
        for s in reachable {
            if kind == Kind::Enum && s.variants.is_empty() {
                out.push(finding(format!(
                    "false premise: {} is an uninhabited marker enum, never a finding",
                    name(&s.id)
                )));
            } else if kind == Kind::Struct && s.non_exhaustive {
                out.push(finding(format!(
                    "false premise: {} is already #[non_exhaustive]",
                    name(&s.id)
                )));
            } else if kind == Kind::Struct && (s.fields == 0 || !s.all_pub) {
                out.push(finding(format!(
                    "false premise: {} is not an all-pub-field struct",
                    name(&s.id)
                )));
            }
        }
    }
}

/// Every `match` site, keyed by the enum definition its path resolves to and
/// whose variant it names (any crate, any enum).
pub fn enum_match_sites<'a>(
    index: &'a Index,
    surface: &dyn Surface,
) -> BTreeMap<Id, Vec<&'a MatchSite>> {
    let enums: BTreeMap<&Id, &Shape> = index
        .shapes
        .iter()
        .filter(|s| s.kind == Kind::Enum)
        .map(|s| (&s.id, s))
        .collect();
    let mut out: BTreeMap<Id, Vec<&MatchSite>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for site in &index.matches {
        let (prefix, variant) = site.path.split_at(site.path.len() - 1);
        let Some(target) = surface.resolve(&site.context, prefix) else {
            continue;
        };
        let Some(shape) = enums.get(&target) else {
            continue;
        };
        if !shape.generated && !shape.variants.iter().any(|v| v.name == variant[0]) {
            continue;
        }
        if seen.insert((target.clone(), site.file.clone(), site.line)) {
            out.entry(target).or_default().push(site);
        }
    }
    out
}

/// Run P1 over `surface`.
pub fn shape_census(
    index: &Index,
    surface: &dyn Surface,
    growable_enums: &[Entry],
    closed_structs: &[Entry],
) -> ShapeCensus {
    let mut census = ShapeCensus::default();
    let registered = |entries: &[Entry], s: &Shape| {
        entries
            .iter()
            .any(|e| e.name == s.name() && e.file == s.file)
    };
    let sites = enum_match_sites(index, surface);
    let mut done = BTreeSet::new();
    for s in &index.shapes {
        if !surface.reachable().contains(&s.id) || surface.def_public(&s.id) == Some(false) {
            continue;
        }
        if !done.insert((s.id.clone(), s.file.clone(), s.line)) {
            continue;
        }
        *census.inspected.entry(s.kind).or_default() += 1;
        let item = name(&s.id);
        match s.kind {
            Kind::Enum => {
                if s.variants.is_empty() {
                    census.markers.push(item);
                    continue;
                }
                let growable = registered(growable_enums, s);
                let foreign: Vec<&&MatchSite> = sites
                    .get(&s.id)
                    .map(|v| v.iter().filter(|m| m.context[0] != s.id[0]).collect())
                    .unwrap_or_default();
                let mut foreign_matches: Vec<String> = foreign
                    .iter()
                    .map(|m| format!("{} {}:{}", m.context[0], m.file, m.line))
                    .collect();
                foreign_matches.sort();
                census.inventory.push(EnumRow {
                    item: item.clone(),
                    file: s.file.clone(),
                    line: s.line,
                    non_exhaustive: s.non_exhaustive,
                    growable,
                    variants: s.variants.len(),
                    foreign_matches,
                });
                if s.non_exhaustive && !growable {
                    census.enums.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                        why: "#[non_exhaustive] enum outside growable_enums.txt: the user's match needs a wildcard arm that swallows every later variant (P1 / enum (a); remove the attribute, or register an input or open-world enum)".into() });
                }
                if growable && !s.non_exhaustive {
                    census.pending.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                        why: format!("registered growable enum is still exhaustive (P1 / pending (c); add #[non_exhaustive]{})",
                            if foreign.is_empty() { String::new() } else { format!(" once its {} foreign match site(s) move home, see (e)", foreign.len()) }) });
                }
                if growable {
                    for m in &foreign {
                        census.foreign_matches.push(Finding { file: m.file.clone(), line: m.line, item: item.clone(),
                            why: format!("growable enum defined in {} is matched in {}: a growable enum is matched only at home (P1 / home match (e); call a method defined next to the enum)", s.id[0], m.context[0]) });
                    }
                    for v in s
                        .variants
                        .iter()
                        .filter(|v| v.struct_like && !v.non_exhaustive)
                    {
                        let f = Finding { file: s.file.clone(), line: v.line, item: format!("{item}::{}", v.name),
                            why: "struct-like variant of a growable enum without its own #[non_exhaustive]: a new field is a break (P1 / variant (d))".into() };
                        if s.non_exhaustive {
                            census.variants.push(f);
                        } else {
                            census.latent_variants.push(f);
                        }
                    }
                }
            }
            Kind::Struct => {
                if s.fields > 0 && s.all_pub && !s.non_exhaustive && !registered(closed_structs, s)
                {
                    census.structs.push(Finding { file: s.file.clone(), line: s.line, item,
                        why: if s.generated {
                            "schema-generated pub struct whose every field is pub, no #[non_exhaustive]: a new table row breaks every literal (P1 / struct)".into()
                        } else {
                            format!("pub struct with all {} field(s) pub and no #[non_exhaustive]: a new field breaks every literal (P1 / struct; or register a closed value in closed_set_structs.txt)", s.fields)
                        } });
                }
            }
            Kind::Trait => {}
        }
    }
    premise(
        growable_enums,
        GROWABLE_ENUMS,
        Kind::Enum,
        index,
        surface,
        &mut census.registry,
    );
    premise(
        closed_structs,
        CLOSED_STRUCTS,
        Kind::Struct,
        index,
        surface,
        &mut census.registry,
    );
    for list in [
        &mut census.enums,
        &mut census.pending,
        &mut census.variants,
        &mut census.foreign_matches,
        &mut census.structs,
        &mut census.registry,
        &mut census.latent_variants,
    ] {
        list.sort();
    }
    census
}

// ── A36: one vocabulary per concept ───────────────────────────────────────

/// The one umbrella-reachable reading direction (`Auto` / `Ltr` / `Rtl`).
pub const CANONICAL_DIRECTION: &[&str] = &["openapp_geo", "locale", "LayoutDirection"];
/// The one umbrella-reachable navigation direction (the four arrows).
pub const CANONICAL_NAVIGATION: &[&str] = &["openapp_grid", "engine", "selection", "CellDirection"];
/// The one umbrella-reachable cell address (`row` / `col`).
pub const CANONICAL_CELL: &[&str] = &["openapp_model", "grid", "CellAddr"];
/// The one umbrella-reachable flex main axis (`Row` / `Column`) — audit A27 stage b.
pub const CANONICAL_FLEX_DIRECTION: &[&str] = &["openapp_geo", "flex", "FlexDirection"];
/// The one umbrella-reachable flex cross-axis alignment (`Start` / `Center` / `End` / `Stretch`).
pub const CANONICAL_ALIGN_ITEMS: &[&str] = &["openapp_geo", "flex", "AlignItems"];
/// The one umbrella-reachable flex main-axis distribution (`Start` … `SpaceEvenly`).
pub const CANONICAL_JUSTIFY_CONTENT: &[&str] = &["openapp_geo", "flex", "JustifyContent"];

/// Every variant name a reading-direction enum may carry: `Auto`, the two
/// horizontal directions in either spelling, and the vertical ones (so a wire
/// vocabulary that grows `TopToBottom` is still read as a direction). An enum
/// with any other variant (`CollapsePriority::IconsFirst`) is a different
/// concept that happens to name an order.
pub const DIRECTION_VARIANTS: &[&str] = &[
    "Auto",
    "Ltr",
    "Rtl",
    "LeftToRight",
    "RightToLeft",
    "Ttb",
    "Btt",
    "TopToBottom",
    "BottomToTop",
];

/// The vocabulary a shape spells, if it is one of the three A36 concepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vocabulary {
    /// An enum with a left-to-right and a right-to-left variant (`Ltr` /
    /// `LeftToRight` and `Rtl` / `RightToLeft`) and only
    /// [`DIRECTION_VARIANTS`].
    ReadingDirection,
    /// An enum whose variants are exactly `Up`, `Down`, `Left`, `Right`.
    Navigation,
    /// A struct whose named fields are exactly `row` and `col` (a per-variant
    /// table such as `FlexDirectionTable { row, column }` is not an address).
    CellAddress,
    /// An enum whose variants are exactly `Row`, `Column` (the flex main axis).
    FlexDirection,
    /// An enum whose variants are exactly `Start`, `Center`, `End`, `Stretch`.
    AlignItems,
    /// An enum whose variants are exactly the six CSS main-axis distributions.
    JustifyContent,
}

/// Classify one shape (schema-generated shapes never match: their variants
/// and fields are a table, not a written vocabulary).
pub fn vocabulary_of(shape: &Shape) -> Option<Vocabulary> {
    if shape.generated {
        return None;
    }
    match shape.kind {
        Kind::Enum => {
            let names: BTreeSet<&str> = shape.variants.iter().map(|v| v.name.as_str()).collect();
            let ltr = names.contains("Ltr") || names.contains("LeftToRight");
            let rtl = names.contains("Rtl") || names.contains("RightToLeft");
            let directional = names.iter().all(|n| DIRECTION_VARIANTS.contains(n));
            if ltr && rtl && directional {
                return Some(Vocabulary::ReadingDirection);
            }
            if names == BTreeSet::from(["Up", "Down", "Left", "Right"]) {
                return Some(Vocabulary::Navigation);
            }
            if names == BTreeSet::from(["Row", "Column"]) {
                return Some(Vocabulary::FlexDirection);
            }
            if names == BTreeSet::from(["Start", "Center", "End", "Stretch"]) {
                return Some(Vocabulary::AlignItems);
            }
            (names
                == BTreeSet::from([
                    "Start",
                    "Center",
                    "End",
                    "SpaceBetween",
                    "SpaceAround",
                    "SpaceEvenly",
                ]))
            .then_some(Vocabulary::JustifyContent)
        }
        Kind::Struct => {
            let names: BTreeSet<&str> = shape.field_names.iter().map(String::as_str).collect();
            (names == BTreeSet::from(["row", "col"])).then_some(Vocabulary::CellAddress)
        }
        Kind::Trait => None,
    }
}

/// The A36 census, plus a finding per concept when the canonical type is not
/// reachable. The direction arm reads the umbrella surface (the a11y leaf's
/// wire vocabulary stays `pub` in its crate for the bridge, off the umbrella);
/// the navigation and cell arms read every workspace crate's public surface
/// as well, so an engine-only duplicate that a widget crate consumes
/// (`openapp_grid::NavDir`) is a second vocabulary too.
#[derive(Debug, Default)]
pub struct VocabularyCensus {
    /// Second reading-direction enums.
    pub directions: Vec<Finding>,
    /// Second navigation-direction enums.
    pub navigation: Vec<Finding>,
    /// Second cell-address structs.
    pub cells: Vec<Finding>,
    /// Second flex-vocabulary enums (main axis, cross alignment, distribution) — A27 stage b.
    pub flex: Vec<Finding>,
    /// Shapes of each concept inspected (non-vacuity).
    pub inspected: usize,
}

impl VocabularyCensus {
    /// Every finding of the three arms.
    pub fn findings(&self) -> usize {
        self.directions.len() + self.navigation.len() + self.cells.len() + self.flex.len()
    }
}

/// Run the A36 census over the umbrella `surface` and the workspace crates'
/// `public` surface ([`Index::crate_public`], or the graph's twin).
pub fn vocabulary_census(
    index: &Index,
    surface: &dyn Surface,
    public: &BTreeSet<Id>,
) -> VocabularyCensus {
    vocabulary_census_with(
        index,
        surface,
        public,
        CANONICAL_DIRECTION,
        CANONICAL_NAVIGATION,
        CANONICAL_CELL,
    )
}

/// [`vocabulary_census`] with explicit canonical ids (the discriminator
/// controls name their own).
pub fn vocabulary_census_with(
    index: &Index,
    surface: &dyn Surface,
    public: &BTreeSet<Id>,
    direction: &[&str],
    navigation: &[&str],
    cell: &[&str],
) -> VocabularyCensus {
    let mut census = VocabularyCensus::default();
    let mut found: BTreeMap<&'static str, bool> = BTreeMap::new();
    let mut done = BTreeSet::new();
    for s in &index.shapes {
        if surface.def_public(&s.id) == Some(false) {
            continue;
        }
        let on_umbrella = surface.reachable().contains(&s.id);
        if !on_umbrella && !public.contains(&s.id) {
            continue;
        }
        let Some(vocabulary) = vocabulary_of(s) else {
            continue;
        };
        if vocabulary == Vocabulary::ReadingDirection && !on_umbrella {
            continue;
        }
        if !done.insert(s.id.clone()) {
            continue;
        }
        census.inspected += 1;
        let (canonical, list, what, concept) = match vocabulary {
            Vocabulary::ReadingDirection => (direction, &mut census.directions, "reading-direction enum (a left-to-right and a right-to-left variant)", "direction"),
            Vocabulary::Navigation => (navigation, &mut census.navigation, "navigation-direction enum (Up, Down, Left, Right)", "navigation"),
            Vocabulary::CellAddress => (cell, &mut census.cells, "cell-address struct (row, col)", "cell"),
            Vocabulary::FlexDirection => (CANONICAL_FLEX_DIRECTION, &mut census.flex, "flex main-axis enum (Row, Column)", "flex direction"),
            Vocabulary::AlignItems => (CANONICAL_ALIGN_ITEMS, &mut census.flex, "flex cross-axis alignment enum (Start, Center, End, Stretch)", "flex alignment"),
            Vocabulary::JustifyContent => (CANONICAL_JUSTIFY_CONTENT, &mut census.flex, "flex main-axis distribution enum (Start, Center, End, SpaceBetween, SpaceAround, SpaceEvenly)", "flex distribution"),
        };
        if s.id
            .iter()
            .map(String::as_str)
            .eq(canonical.iter().copied())
        {
            found.insert(concept, true);
            continue;
        }
        list.push(Finding { file: s.file.clone(), line: s.line, item: name(&s.id),
            why: format!("a second reachable {what}: the one type is {} (audit A36; use it, or keep this one pub(crate) at home)", canonical.join("::")) });
    }
    for (concept, canonical, list) in [
        ("direction", direction, &mut census.directions),
        ("navigation", navigation, &mut census.navigation),
        ("cell", cell, &mut census.cells),
    ] {
        if !found.contains_key(concept) {
            list.push(Finding { file: "xtask/src/audit_api_shape.rs".into(), line: 0, item: canonical.join("::"),
                why: format!("the canonical {concept} type is not a reachable shape of its concept (audit A36)") });
        }
        list.sort();
    }
    for (concept, canonical) in [
        ("flex direction", CANONICAL_FLEX_DIRECTION),
        ("flex alignment", CANONICAL_ALIGN_ITEMS),
        ("flex distribution", CANONICAL_JUSTIFY_CONTENT),
    ] {
        if !found.contains_key(concept) {
            census.flex.push(Finding { file: "xtask/src/audit_api_shape.rs".into(), line: 0, item: canonical.join("::"),
                why: format!("the canonical {concept} type is not a reachable shape of its concept (audit A27 stage b: one flex vocabulary, in openapp-geo)") });
        }
    }
    census.flex.sort();
    census
}

// ── P2: the trait-marker census ───────────────────────────────────────────

/// The marker line prefix.
pub const MARKER: &str = "User-implementable:";

/// The backticked identifiers on the marker line, or `None` when unmarked.
pub fn marker_list(doc: &[String]) -> Option<BTreeSet<String>> {
    let line = doc.iter().find(|l| l.trim_start().starts_with(MARKER))?;
    Some(
        line.split('`')
            .skip(1)
            .step_by(2)
            .map(|w| w.trim().trim_end_matches("()").to_owned())
            .filter(|w| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_'))
            .collect(),
    )
}

/// How a reachable trait is classified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TraitClass {
    /// Sealed; the string names the sealing supertrait.
    Sealed(String),
    /// Marked user-implementable with a list matching the body.
    Marked,
    /// Neither.
    Open,
}

/// The P2 census.
#[derive(Debug, Default)]
pub struct TraitCensus {
    /// Every reachable trait with its class, file, line and required items.
    pub traits: Vec<(Shape, TraitClass)>,
    /// Neither sealed nor marked.
    pub unmarked: Vec<Finding>,
    /// Marked, but the list differs from the body, or also sealed.
    pub marker: Vec<Finding>,
}

/// Run P2 over `surface`.
pub fn trait_census(index: &Index, surface: &dyn Surface) -> TraitCensus {
    let reachable = surface.reachable();
    let traits: Vec<&Shape> = {
        let mut seen = BTreeSet::new();
        index
            .shapes
            .iter()
            .filter(|s| {
                s.kind == Kind::Trait
                    && reachable.contains(&s.id)
                    && surface.def_public(&s.id) != Some(false)
            })
            .filter(|s| seen.insert(s.id.clone()))
            .collect()
    };
    let by_id: BTreeMap<Id, &Shape> = index
        .shapes
        .iter()
        .filter(|s| s.kind == Kind::Trait)
        .map(|s| (s.id.clone(), s))
        .collect();
    // Sealing: a supertrait that resolves to a private or unreachable
    // definition. Not transitive: a sealed supertrait may carry a blanket
    // impl (`ModelChannels` is sealed and implemented for every
    // `ModelPublisher`), so `ListModel: ModelChannels` stays implementable.
    let mut sealed: BTreeMap<Id, String> = BTreeMap::new();
    for s in by_id.values() {
        for path in &s.supertraits {
            let Some(target) = surface.resolve(&s.context(), path) else {
                continue;
            };
            let Some(public) = surface.def_public(&target) else {
                continue;
            };
            if !public || !reachable.contains(&target) {
                let seal_module =
                    target.len() > 1 && surface.seal_module(&target[..target.len() - 1].to_vec());
                sealed.insert(
                    s.id.clone(),
                    format!(
                        "{} supertrait {}",
                        if seal_module {
                            "hidden seal module"
                        } else {
                            "private"
                        },
                        name(&target)
                    ),
                );
                break;
            }
        }
    }
    let mut census = TraitCensus::default();
    for s in traits {
        let item = name(&s.id);
        let marked = marker_list(&s.doc);
        let class = match (&marked, sealed.get(&s.id)) {
            (Some(_), Some(how)) => {
                census.marker.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                    why: format!("both sealed ({how}) and marked `{MARKER}`: a trait is exactly one of the two (P2)") });
                TraitClass::Sealed(how.clone())
            }
            (None, Some(how)) => TraitClass::Sealed(how.clone()),
            (Some(list), None) => {
                let body: BTreeSet<String> = s.required.iter().cloned().collect();
                if *list != body {
                    let fmt = |set: &BTreeSet<String>| {
                        if set.is_empty() {
                            "(none)".to_owned()
                        } else {
                            set.iter()
                                .map(|n| format!("`{n}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        }
                    };
                    census.marker.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                        why: format!("marker lists {} but the body requires {} (P2: the marker names exactly the required items)", fmt(list), fmt(&body)) });
                }
                TraitClass::Marked
            }
            (None, None) => {
                census.unmarked.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                    why: format!("open trait with {} required item(s), neither sealed nor marked `{MARKER}` (P2)", s.required.len()) });
                TraitClass::Open
            }
        };
        census.traits.push((s.clone(), class));
    }
    census.unmarked.sort();
    census.marker.sort();
    census
}

// ── P5: the error-convention census ─────────────────────────────────────

/// The name rule: a failure is `*Error`, a refusal by design `*Refused`.
pub fn error_named(name: &str) -> bool {
    name.ends_with("Error") || name.ends_with("Refused")
}

/// One inspected error type (the census inventory).
#[derive(Clone, Debug)]
pub struct ErrorRow {
    /// Definition path.
    pub item: String,
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line.
    pub line: usize,
    /// `impl Display for` it exists.
    pub display: bool,
    /// `impl std::error::Error for` it exists.
    pub error: bool,
    /// Why it is in the set: its name, or the first signature naming it.
    pub via: String,
}

/// The P5 census.
#[derive(Debug, Default)]
pub struct ErrorCensus {
    /// Every error type: a reachable `*Error` / `*Refused` enum or struct, or
    /// a workspace type in the error position of a reachable signature.
    pub types: Vec<ErrorRow>,
    /// Reachable signatures read (non-vacuity).
    pub signatures: usize,
    /// An error type without `Display` or without `std::error::Error`.
    pub impls: Vec<Finding>,
    /// An error type embedding a foreign type, or a foreign type in an
    /// error position.
    pub foreign: Vec<Finding>,
    /// A reachable signature with `Result<_, String>`, `Result<_, &str>` or
    /// `Result<_, Box<dyn Error>>` (or such an associated `Err` / `Error`).
    pub strings: Vec<Finding>,
    /// An error-position type not named `*Error` / `*Refused`.
    pub names: Vec<Finding>,
}

impl ErrorCensus {
    /// Every finding of the four arms.
    pub fn findings(&self) -> usize {
        self.impls.len() + self.foreign.len() + self.strings.len() + self.names.len()
    }
    /// The four arms, in report order.
    pub fn arms(&self) -> [(&'static str, &[Finding]); 4] {
        [
            ("impls", &self.impls),
            ("foreign", &self.foreign),
            ("strings", &self.strings),
            ("names", &self.names),
        ]
    }
}

fn is_std(first: &str) -> bool {
    matches!(first, "std" | "core" | "alloc")
}

/// Run P5 over `surface`.
pub fn error_census(index: &Index, surface: &dyn Surface) -> ErrorCensus {
    let reachable = surface.reachable();
    let workspace = |first: &str| index.modules.contains_key(&vec![first.to_owned()]);
    let foreign = |id: &Id| !workspace(&id[0]) && !is_std(&id[0]);
    let types_by_id: BTreeMap<&Id, &Shape> = {
        let mut m = BTreeMap::new();
        for s in index.shapes.iter().filter(|s| s.kind != Kind::Trait) {
            m.entry(&s.id).or_insert(s);
        }
        m
    };
    let mut census = ErrorCensus::default();
    // The error set: by name first, then by position.
    let mut set: BTreeMap<Id, String> = BTreeMap::new();
    for (id, s) in &types_by_id {
        if reachable.contains(*id) && surface.def_public(id) != Some(false) && error_named(s.name())
        {
            set.insert((*id).clone(), "its name".into());
        }
    }
    let mut seen = BTreeSet::new();
    for sig in &index.signatures {
        let item = match &sig.owner {
            Owner::Free(id) => {
                (reachable.contains(id) && surface.def_public(id) != Some(false)).then(|| name(id))
            }
            Owner::Inherent(written) => surface
                .resolve(&sig.context, written)
                .filter(|t| reachable.contains(t))
                .map(|t| format!("{}::{}", name(&t), sig.name)),
            Owner::TraitDef(id) => (reachable.contains(id)
                && surface.def_public(id) != Some(false))
            .then(|| format!("{}::{}", name(id), sig.name)),
            Owner::TraitImpl {
                self_path,
                trait_path,
            } => {
                let open = match surface.resolve(&sig.context, trait_path) {
                    Some(t) if workspace(&t[0]) => reachable.contains(&t),
                    _ => true,
                };
                surface
                    .resolve(&sig.context, self_path)
                    .filter(|t| open && reachable.contains(t))
                    .map(|t| format!("<{} as {}>::{}", name(&t), trait_path.join("::"), sig.name))
            }
        };
        let Some(item) = item else { continue };
        if !seen.insert((sig.file.clone(), sig.line, item.clone())) {
            continue;
        }
        census.signatures += 1;
        for slot in &sig.slots {
            let (context, slot) = match slot {
                ErrorSlot::Alias(written) => match surface
                    .resolve(&sig.context, written)
                    .and_then(|a| index.alias_slots.get(&a))
                {
                    Some((ctx, inner)) => (ctx, inner),
                    None => continue,
                },
                other => (&sig.context, other),
            };
            match slot {
                ErrorSlot::Text(kind) => census.strings.push(Finding { file: sig.file.clone(), line: sig.line, item: item.clone(),
                    why: format!("reachable signature carries Result<_, {kind}>: a failure is a typed `*Error` with Display + std::error::Error (P5 / strings)") }),
                ErrorSlot::Named(written) => {
                    let Some(target) = surface.resolve(context, written) else { continue };
                    if types_by_id.contains_key(&target) {
                        set.entry(target).or_insert_with(|| format!("the error position of {item}"));
                    } else if foreign(&target) {
                        census.foreign.push(Finding { file: sig.file.clone(), line: sig.line, item: item.clone(),
                            why: format!("foreign type {} in the error position (P5 / foreign; wrap it in a typed `*Error`)", name(&target)) });
                    }
                }
                ErrorSlot::Alias(_) => {}
            }
        }
    }
    // Display / Error impls, by resolved self type.
    let mut display = BTreeSet::new();
    let mut error = BTreeSet::new();
    for i in &index.impls {
        let Some(self_id) = surface.resolve(&i.context, &i.self_path) else {
            continue;
        };
        let resolved = surface
            .resolve(&i.context, &i.trait_path)
            .filter(|t| !workspace(&t[0]));
        let ends = |tail: [&str; 2]| match &resolved {
            Some(t) => t.len() >= 2 && t[t.len() - 2..] == tail,
            None => i.trait_path.last().is_some_and(|l| l == tail[1]) && i.trait_path.len() <= 2,
        };
        if ends(["fmt", "Display"]) {
            display.insert(self_id.clone());
        }
        if ends(["error", "Error"]) {
            error.insert(self_id);
        }
    }
    for (id, via) in &set {
        let s = types_by_id[id];
        let item = name(id);
        let (d, e) = (display.contains(id), error.contains(id));
        if !d || !e {
            let missing = match (d, e) {
                (false, false) => "neither Display nor std::error::Error",
                (false, true) => "no Display",
                _ => "no std::error::Error",
            };
            census.impls.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                why: format!("error type ({via}) implements {missing}: `?` into Box<dyn Error> and `{{e}}` need both (P5 / impls)") });
        }
        let mut leaks: Vec<String> = s
            .field_types
            .iter()
            .filter_map(|p| surface.resolve(&s.context(), p))
            .filter(|t| foreign(t))
            .map(|t| name(&t))
            .collect();
        leaks.sort();
        leaks.dedup();
        if !leaks.is_empty() {
            census.foreign.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                why: format!("error type embeds foreign type(s) {} (P5 / foreign; carry an owned message instead)", leaks.join(", ")) });
        }
        if !error_named(s.name()) {
            census.names.push(Finding { file: s.file.clone(), line: s.line, item: item.clone(),
                why: format!("type in {via} is not named `*Error` (a failure) or `*Refused` (a refusal by design) (P5 / names)") });
        }
        census.types.push(ErrorRow {
            item,
            file: s.file.clone(),
            line: s.line,
            display: d,
            error: e,
            via: via.clone(),
        });
    }
    for list in [
        &mut census.impls,
        &mut census.foreign,
        &mut census.strings,
        &mut census.names,
    ] {
        list.sort();
        list.dedup();
    }
    census
}

// ── A20b: the widget-author contract ──────────────────────────────────────

/// The reviewed widget-author contract: every item `Widget` may carry, one
/// `NAME  reason…` line each (relative to the workspace root).
pub const WIDGET_CONTRACT: &str = "tests/misc_13/widget_contract_items.txt";
/// The definition path of the trait the contract arm reads.
pub const WIDGET_TRAIT: &[&str] = &["openapp_widget", "widget", "Widget"];
/// The sealed trait that carries the framework probes.
pub const WIDGET_INTERNALS: &str = "WidgetInternals";
/// The one crate whose production source may implement it.
pub const WIDGET_INTERNALS_HOME: &str = "crates/openapp-widget/src/";
/// The erasure (`Box<dyn Widget>`, boxed exactly once): widget contract, not a
/// probe (API W2). A provided `Widget` method, on the contract list.
pub const WIDGET_ERASURE: &str = "into_boxed_widget";

/// One contract line: `NAME  reason…`.
#[derive(Clone, Debug)]
pub struct ContractEntry {
    /// The `Widget` item name.
    pub name: String,
    /// One-line reason it is part of the widget author's contract.
    pub reason: String,
    /// 1-based registry line.
    pub line: usize,
}

/// Parse the contract list; `#` and blank lines are skipped.
pub fn parse_contract(text: &str) -> Vec<ContractEntry> {
    text.lines()
        .enumerate()
        .filter_map(|(n, raw)| {
            let l = raw.trim();
            if l.is_empty() || l.starts_with('#') {
                return None;
            }
            let (name, reason) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            Some(ContractEntry {
                name: name.to_owned(),
                reason: reason.trim().to_owned(),
                line: n + 1,
            })
        })
        .collect()
}

/// One `impl … WidgetInternals for …` site anywhere in the workspace.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ImplSite {
    /// Workspace-relative file.
    pub file: String,
    /// 1-based line of the `impl`.
    pub line: usize,
    /// The implementing type, as written.
    pub self_ty: String,
}

/// Every `impl … <trait_name> for …` in the workspace's Rust sources
/// (`crates/`, `tests/`, `examples/`, `xtask/`; every cfg world, test
/// modules included), by the last segment of the trait path.
pub fn workspace_impls(root: &Path, trait_name: &str) -> Result<Vec<ImplSite>, String> {
    struct Impls<'a> {
        trait_name: &'a str,
        file: &'a str,
        out: &'a mut Vec<ImplSite>,
    }
    impl<'ast> syn::visit::Visit<'ast> for Impls<'_> {
        fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
            if let Some((_, path, _)) = &i.trait_ {
                if path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == self.trait_name)
                {
                    let ty = &i.self_ty;
                    self.out.push(ImplSite {
                        file: self.file.to_owned(),
                        line: i.impl_token.span.start().line,
                        self_ty: quote::quote!(#ty).to_string(),
                    });
                }
            }
            syn::visit::visit_item_impl(self, i);
        }
    }
    let mut files = Vec::new();
    for dir in ["crates", "tests", "examples", "xtask"] {
        let path = root.join(dir);
        if path.exists() {
            crate::walk::collect_rs_files(&path, &mut files).map_err(|e| format!("{dir}/: {e}"))?;
        }
    }
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.contains("/target/") {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
        if !text.contains(trait_name) {
            continue;
        }
        let parsed = syn::parse_file(&text).map_err(|e| format!("{rel}: {e}"))?;
        syn::visit::Visit::visit_file(
            &mut Impls {
                trait_name,
                file: &rel,
                out: &mut out,
            },
            &parsed,
        );
    }
    Ok(out)
}

/// The A20b census.
#[derive(Debug, Default)]
pub struct ContractCensus {
    /// Every item on `Widget`, in declaration order.
    pub items: Vec<String>,
    /// Items on `Widget` that are not on the contract list (the probes).
    pub probes: Vec<Finding>,
    /// Contract lines whose premise is false (not on the trait, listed
    /// twice, no reason), and the erasure missing from `Widget` (W2).
    pub registry: Vec<Finding>,
    /// `WidgetInternals` missing from openapp-widget, not sealed,
    /// umbrella-reachable (W2), or implemented outside openapp-widget's
    /// production source.
    pub internals: Vec<Finding>,
}

impl ContractCensus {
    /// Every finding of the three arms.
    pub fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.probes
            .iter()
            .chain(&self.registry)
            .chain(&self.internals)
    }
}

/// Run A20b: `Widget` carries exactly the contract list, and the probes live
/// on a sealed `WidgetInternals` that only openapp-widget implements.
pub fn contract_census(
    index: &Index,
    contract: &[ContractEntry],
    impls: &[ImplSite],
) -> ContractCensus {
    let mut census = ContractCensus::default();
    let widget_id: Id = WIDGET_TRAIT.iter().map(|s| (*s).to_owned()).collect();
    let Some(widget) = index.shapes_of(&widget_id).find(|s| s.kind == Kind::Trait) else {
        census.registry.push(Finding {
            file: WIDGET_CONTRACT.into(),
            line: 0,
            item: name(&widget_id),
            why: "the contract arm found no `Widget` trait to read".into(),
        });
        return census;
    };
    census.items = widget.items.clone();
    let listed: BTreeMap<&str, &ContractEntry> =
        contract.iter().map(|e| (e.name.as_str(), e)).collect();
    for item in &widget.items {
        if !listed.contains_key(item.as_str()) {
            census.probes.push(Finding { file: widget.file.clone(), line: widget.line, item: format!("{}::{item}", name(&widget_id)),
                why: format!("not on {WIDGET_CONTRACT}: a framework probe on the widget author's trait (A20b: move it to the sealed {WIDGET_INTERNALS}, or list it with the reason it is contract)") });
        }
    }
    let on_trait: BTreeSet<&str> = widget.items.iter().map(String::as_str).collect();
    let mut seen = BTreeSet::new();
    for e in contract {
        let finding = |why: String| Finding {
            file: WIDGET_CONTRACT.into(),
            line: e.line,
            item: e.name.clone(),
            why,
        };
        if !seen.insert(e.name.as_str()) {
            census
                .registry
                .push(finding("contract line is listed twice".into()));
            continue;
        }
        if e.reason.is_empty() {
            census.registry.push(finding(
                "contract line needs NAME and a one-line reason".into(),
            ));
            continue;
        }
        if !on_trait.contains(e.name.as_str()) {
            census.registry.push(finding(format!(
                "registered as contract but `{}` has no such item",
                name(&widget_id)
            )));
        }
    }
    // W2: the erasure is contract. On the trait but unlisted it is a probe
    // finding above; listed but off the trait a false premise above; absent
    // from both it is this one.
    if !on_trait.contains(WIDGET_ERASURE) && !listed.contains_key(WIDGET_ERASURE) {
        census.registry.push(Finding { file: WIDGET_CONTRACT.into(), line: 0, item: format!("{}::{WIDGET_ERASURE}", name(&widget_id)),
            why: format!("the erasure `{WIDGET_ERASURE}` is widget contract, not a probe (W2: a provided `Widget` method with the one-box body, listed as contract)") });
    }
    let home: Id = vec![WIDGET_TRAIT[0].to_owned()];
    let internals: Vec<&Shape> = index
        .shapes
        .iter()
        .filter(|s| {
            s.kind == Kind::Trait && s.name() == WIDGET_INTERNALS && s.id.starts_with(&home)
        })
        .collect();
    match internals.as_slice() {
        [] => census.internals.push(Finding { file: WIDGET_INTERNALS_HOME.into(), line: 0, item: format!("{}::{WIDGET_INTERNALS}", home[0]),
            why: format!("openapp-widget defines no `{WIDGET_INTERNALS}` trait for the framework probes (A20b)") }),
        [shape] => {
            let sealed = shape.supertraits.iter().any(|path| index.resolve(&shape.context(), path).is_some_and(|t| index.def_public(&t) == Some(false) || !index.reachable.contains(&t)));
            if !sealed {
                census.internals.push(Finding { file: shape.file.clone(), line: shape.line, item: name(&shape.id),
                    why: "not sealed: no supertrait resolves to a private or umbrella-unreachable trait".into() });
            }
            // W2: sealed stops implementing, not calling. The probes are
            // workspace plumbing; a framework crate imports the trait from
            // openapp-widget, the umbrella neither re-exports it nor puts it
            // in the prelude.
            if index.reachable.contains(&shape.id) {
                census.internals.push(Finding { file: shape.file.clone(), line: shape.line, item: name(&shape.id),
                    why: format!("umbrella-reachable: `openapp` re-exports {WIDGET_INTERNALS} (root or prelude), so every probe is callable from an app (W2: drop the re-export; a framework crate imports `openapp_widget::{WIDGET_INTERNALS}` directly)") });
            }
        }
        many => census.internals.push(Finding { file: many[0].file.clone(), line: many[0].line, item: format!("{}::{WIDGET_INTERNALS}", home[0]),
            why: format!("{} traits named `{WIDGET_INTERNALS}` in openapp-widget", many.len()) }),
    }
    for site in impls {
        if !site.file.starts_with(WIDGET_INTERNALS_HOME) {
            census.internals.push(Finding { file: site.file.clone(), line: site.line, item: format!("impl {WIDGET_INTERNALS} for {}", site.self_ty),
                why: format!("{WIDGET_INTERNALS} is implemented only by openapp-widget (its blanket impl); a widget supplies its probe answers through openapp-widget's workspace seam") });
        }
    }
    for list in [
        &mut census.probes,
        &mut census.registry,
        &mut census.internals,
    ] {
        list.sort();
    }
    census
}

// ── the audit's proposed trait split (planning input, not applied) ────────

/// Stay user-implementable (the audit's recommendation, REPORT.md §4 P2).
pub const PROPOSAL_KEEP_OPEN: &[&str] = &[
    "Widget",
    "Renderable",
    "Styleable",
    "SceneNode",
    "RowKeys",
    "GridAxis",
    "Sizable",
    "Accessible",
    "Lerp",
    "FileDropTarget",
    "TreeNode",
    "FormFields",
    "DocChromeLayer",
    "ListModel",
    "TableModel",
    "TreeModel",
    "TreeNavigation",
    "MovableTreeModel",
    "ModelPublisher",
    "Subscriber",
    "HttpClient",
    "Translator",
    "Spawner",
    "SpellCheckProvider",
    "MemoEq",
    "ReflexiveEq",
    "App",
];
/// Seal (the audit's recommendation); every openapp-platform-services trait too.
pub const PROPOSAL_SEAL: &[&str] = &[
    "Painter",
    "Number",
    "WindowSink",
    "AdapterBackend",
    "AxRaise",
    "AxForwardRaise",
    "FindBarOverlay",
    "TextModelRegistry",
    "MenuBackend",
    "StatusItemBackend",
    "HotkeyService",
    "SignalSetFallback",
    "KeyOrder",
    "Presence",
];

fn proposal(shape: &Shape) -> &'static str {
    if PROPOSAL_KEEP_OPEN.contains(&shape.name()) {
        "keep open: mark `User-implementable:`"
    } else if PROPOSAL_SEAL.contains(&shape.name())
        || shape.file.starts_with("crates/openapp-platform-services/")
    {
        "seal"
    } else {
        "not in the audit's split: owner ruling"
    }
}

// ── reports ───────────────────────────────────────────────────────────────

fn count_table(out: &mut String, columns: &[(&str, &[Finding])]) {
    let mut crates: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, (_, list)) in columns.iter().enumerate() {
        for f in list.iter() {
            crates
                .entry(f.krate())
                .or_insert_with(|| vec![0; columns.len()])[i] += 1;
        }
    }
    let _ = write!(out, "# {:<22}", "crate");
    for (title, _) in columns {
        let _ = write!(out, " {title:>8}");
    }
    let _ = writeln!(out, " {:>8}", "total");
    let mut totals = vec![0; columns.len()];
    for (krate, counts) in &crates {
        let _ = write!(out, "# {krate:<22}");
        for (i, c) in counts.iter().enumerate() {
            let _ = write!(out, " {c:>8}");
            totals[i] += c;
        }
        let _ = writeln!(out, " {:>8}", counts.iter().sum::<usize>());
    }
    let _ = write!(out, "# {:<22}", "TOTAL");
    for t in &totals {
        let _ = write!(out, " {t:>8}");
    }
    let _ = writeln!(out, " {:>8}", totals.iter().sum::<usize>());
}

fn section(out: &mut String, title: &str, list: &[Finding]) {
    let _ = writeln!(out, "\n## {title} ({})", list.len());
    for f in list {
        let _ = writeln!(out, "{}", f.render());
    }
}

/// `census-non-exhaustive.txt`.
pub fn render_shape_report(c: &ShapeCensus) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# API heat 2 census, policy P1 (enums EXHAUSTIVE by default; #[non_exhaustive] only on a registered growable");
    let _ = writeln!(out, "# enum; all-pub-field structs #[non_exhaustive]). Written by `API_CENSUS_OUT=1 cargo xtask audit-api-shape`;");
    let _ = writeln!(out, "# the rules are xtask/src/audit_api_shape.rs, and tests/misc_13/conf_api_non_exhaustive.rs pins the xtask");
    let _ = writeln!(out, "# surface to the w6-10 graph's. Registry: tests/misc_13/growable_enums.txt. Classification:");
    let _ = writeln!(
        out,
        "# docs/build/style-axes/reports/api-heat2/enum-classification.md."
    );
    let _ = writeln!(out, "# Surface: every item reachable from the `openapp` umbrella (w6-10 source graph, production cfg).");
    let growable = c.inventory.iter().filter(|r| r.growable).count();
    let _ = writeln!(out, "# Inspected: {} enums ({} registered growable), {} structs; {} uninhabited marker enums skipped.",
        c.inspected.get(&Kind::Enum).copied().unwrap_or(0), growable, c.inspected.get(&Kind::Struct).copied().unwrap_or(0), c.markers.len());
    let _ = writeln!(out, "#\n# Findings per crate (enum = (a) unregistered #[non_exhaustive] enum; pending = (c) growable enum still");
    let _ = writeln!(out, "# exhaustive; variant = (d) bare struct-like variant on a growable enum; home = (e) foreign match site of a");
    let _ = writeln!(
        out,
        "# growable enum, counted at the matching crate; struct = all-pub-field struct)."
    );
    count_table(
        &mut out,
        &[
            ("enum", &c.enums),
            ("pending", &c.pending),
            ("variant", &c.variants),
            ("home", &c.foreign_matches),
            ("struct", &c.structs),
        ],
    );
    let _ = writeln!(out, "#\n# Latent: {} struct-like variants sit on pending growable enums; they become variant findings when", c.latent_variants.len());
    let _ = writeln!(
        out,
        "# their enum flips. Registry premise findings: {}.",
        c.registry.len()
    );
    section(
        &mut out,
        "enum (a): #[non_exhaustive] enums outside the growable registry",
        &c.enums,
    );
    section(
        &mut out,
        "pending (c): registered growable enums still exhaustive",
        &c.pending,
    );
    section(
        &mut out,
        "variant (d): struct-like variants of growable enums without #[non_exhaustive]",
        &c.variants,
    );
    section(
        &mut out,
        "home (e): growable enums matched outside their defining crate",
        &c.foreign_matches,
    );
    section(
        &mut out,
        "struct: all-pub-field structs without #[non_exhaustive]",
        &c.structs,
    );
    section(
        &mut out,
        "latent variant: struct-like variants on pending growable enums (not counted)",
        &c.latent_variants,
    );
    section(
        &mut out,
        "registry (b): registry lines whose premise is false",
        &c.registry,
    );
    let _ = writeln!(out, "\n## inventory: every inspected enum ({}); attribute, registry, variants, foreign match sites", c.inventory.len());
    for r in &c.inventory {
        let _ = writeln!(
            out,
            "{}:{} {} — {}, {}, {} variant(s), foreign matches: {}",
            r.file,
            r.line,
            r.item,
            if r.non_exhaustive {
                "non_exhaustive"
            } else {
                "exhaustive"
            },
            if r.growable {
                "growable"
            } else {
                "not registered"
            },
            r.variants,
            if r.foreign_matches.is_empty() {
                "none".to_owned()
            } else {
                r.foreign_matches.join(", ")
            }
        );
    }
    out
}

/// `census-trait-markers.txt`.
pub fn render_trait_report(c: &TraitCensus) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# API heat 1 census, policy P2 (every trait is sealed or marked `{MARKER}`). RED until the shape heats.");
    let _ = writeln!(out, "# Written by `API_CENSUS_OUT=1 cargo xtask audit-api-shape`; the rules are xtask/src/audit_api_shape.rs, and");
    let _ = writeln!(
        out,
        "# tests/misc_13/conf_api_non_exhaustive.rs pins the xtask surface to the w6-10 graph's."
    );
    let sealed = c
        .traits
        .iter()
        .filter(|(_, k)| matches!(k, TraitClass::Sealed(_)))
        .count();
    let marked = c
        .traits
        .iter()
        .filter(|(_, k)| *k == TraitClass::Marked)
        .count();
    let _ = writeln!(out, "# Reachable pub traits: {}; sealed {sealed}; marked {marked}; open and unmarked {}; marker findings {}.",
        c.traits.len(), c.unmarked.len(), c.marker.len());
    let _ = writeln!(out, "#");
    count_table(
        &mut out,
        &[("unmarked", &c.unmarked), ("marker", &c.marker)],
    );
    section(
        &mut out,
        "unmarked: open traits, neither sealed nor marked",
        &c.unmarked,
    );
    section(
        &mut out,
        "marker: marked traits whose required list differs from the body",
        &c.marker,
    );
    let _ = writeln!(out, "\n## proposal: the audit's recommended split for the open traits (planning input; NOT applied)");
    let mut rows: Vec<(&'static str, String)> = c
        .traits
        .iter()
        .filter(|(_, k)| *k == TraitClass::Open)
        .map(|(s, _)| {
            (
                proposal(s),
                format!(
                    "{}:{} {} — required: {}",
                    s.file,
                    s.line,
                    name(&s.id),
                    if s.required.is_empty() {
                        "(none)".to_owned()
                    } else {
                        s.required.join(", ")
                    }
                ),
            )
        })
        .collect();
    rows.sort();
    let mut last = "";
    for (group, row) in rows {
        if group != last {
            let _ = writeln!(out, "### {group}");
            last = group;
        }
        let _ = writeln!(out, "{row}");
    }
    let _ = writeln!(out, "\n## sealed today ({sealed})");
    for (s, k) in &c.traits {
        if let TraitClass::Sealed(how) = k {
            let _ = writeln!(out, "{}:{} {} — {how}", s.file, s.line, name(&s.id));
        }
    }
    out
}

/// `census-errors.txt`.
pub fn render_error_report(c: &ErrorCensus) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# API heat 3 census, policy P5 (one error convention: every error type implements Display and");
    let _ = writeln!(out, "# std::error::Error, embeds no foreign type, is named `*Error` / `*Refused`; no reachable signature carries");
    let _ = writeln!(out, "# Result<_, String>, Result<_, &str> or Result<_, Box<dyn Error>>). Written by `API_CENSUS_OUT=1 cargo xtask");
    let _ = writeln!(out, "# audit-api-shape`; the rules are xtask/src/audit_api_shape.rs, and tests/misc_13/conf_api_errors.rs is the twin.");
    let _ = writeln!(
        out,
        "# Error types: {}; reachable signatures with an error slot: {}.",
        c.types.len(),
        c.signatures
    );
    let _ = writeln!(out, "#");
    count_table(&mut out, &c.arms());
    for (title, list) in c.arms() {
        section(&mut out, title, list);
    }
    let _ = writeln!(
        out,
        "\n## inventory: every error type ({}); Display, Error, why it is in the set",
        c.types.len()
    );
    for r in &c.types {
        let _ = writeln!(
            out,
            "{}:{} {} — Display {}, Error {}, via {}",
            r.file,
            r.line,
            r.item,
            if r.display { "yes" } else { "NO" },
            if r.error { "yes" } else { "NO" },
            r.via
        );
    }
    out
}

/// Write the P1 artefact under `root/ARTEFACT_DIR`, the P2 artefact under
/// `root/TRAIT_ARTEFACT_DIR` and the P5 artefact under `root/ERROR_ARTEFACT_DIR`.
pub fn write_artefacts(
    root: &Path,
    shape: &str,
    traits: &str,
    errors: &str,
) -> std::io::Result<()> {
    for dir in [ARTEFACT_DIR, TRAIT_ARTEFACT_DIR, ERROR_ARTEFACT_DIR] {
        std::fs::create_dir_all(root.join(dir))?;
    }
    std::fs::write(
        root.join(ARTEFACT_DIR).join("census-non-exhaustive.txt"),
        shape,
    )?;
    std::fs::write(
        root.join(TRAIT_ARTEFACT_DIR)
            .join("census-trait-markers.txt"),
        traits,
    )?;
    std::fs::write(
        root.join(ERROR_ARTEFACT_DIR).join("census-errors.txt"),
        errors,
    )
}

// ── the leg ───────────────────────────────────────────────────────────────

/// Binary entry point: trailing argv after the subcommand.
pub fn run() -> i32 {
    run_with_args(&std::env::args().skip(2).collect::<Vec<_>>())
}

/// Inner entry point; no flags. `API_CENSUS_OUT` (any non-empty value)
/// writes the two artefacts.
pub fn run_with_args(args: &[String]) -> i32 {
    if let Some(a) = args.first() {
        eprintln!("[audit-api-shape] error: unknown argument: {a}");
        eprintln!("usage: cargo xtask audit-api-shape");
        return 2;
    }
    let root = crate::walk::resolve_workspace_root();
    println!("[audit-api-shape] workspace root: {}", root.display());
    let index = Index::workspace(&root);
    if !index.errors.is_empty() {
        for e in &index.errors {
            eprintln!("[audit-api-shape] error: {e}");
        }
        return 2;
    }
    if index.reachable.len() < 500 {
        eprintln!(
            "[audit-api-shape] error: the umbrella surface is implausibly small ({})",
            index.reachable.len()
        );
        return 2;
    }
    let (enums, structs) = match (
        read_registry(&root, GROWABLE_ENUMS),
        read_registry(&root, CLOSED_STRUCTS),
    ) {
        (Ok(e), Ok(s)) => (e, s),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("[audit-api-shape] error: {e}");
            return 2;
        }
    };
    let contract = match std::fs::read_to_string(root.join(WIDGET_CONTRACT)) {
        Ok(t) => parse_contract(&t),
        Err(e) => {
            eprintln!("[audit-api-shape] error: {WIDGET_CONTRACT}: {e}");
            return 2;
        }
    };
    let impls = match workspace_impls(&root, WIDGET_INTERNALS) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("[audit-api-shape] error: {e}");
            return 2;
        }
    };
    let shapes = shape_census(&index, &index, &enums, &structs);
    let traits = trait_census(&index, &index);
    let errors = error_census(&index, &index);
    let widget = contract_census(&index, &contract, &impls);
    let vocabulary = vocabulary_census(&index, &index, &index.crate_public());
    let tree = match crate::audit_api_contracts::Tree::read(&root) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("[audit-api-shape] error: {e}");
            return 2;
        }
    };
    let contracts = crate::audit_api_contracts::contract_census(&index, &index, &tree);
    let residue = crate::audit_api_residue::residue_census(
        &index,
        &index,
        &index.crate_public(),
        &crate::audit_api_residue::arm_path_scan(&root),
    );
    let all: Vec<&Finding> = shapes
        .enums
        .iter()
        .chain(&shapes.pending)
        .chain(&shapes.variants)
        .chain(&shapes.foreign_matches)
        .chain(&shapes.structs)
        .chain(&shapes.registry)
        .chain(&traits.unmarked)
        .chain(&traits.marker)
        .chain(&errors.impls)
        .chain(&errors.foreign)
        .chain(&errors.strings)
        .chain(&errors.names)
        .chain(contracts.all())
        .chain(widget.findings())
        .chain(&vocabulary.directions)
        .chain(&vocabulary.navigation)
        .chain(&vocabulary.cells)
        .chain(&vocabulary.flex)
        .chain(residue.all())
        .collect();
    for f in &all {
        println!("[audit-api-shape] FINDING {}", f.render());
    }
    if std::env::var_os("API_CENSUS_OUT").is_some_and(|v| !v.is_empty()) {
        if let Err(e) = write_artefacts(
            &root,
            &render_shape_report(&shapes),
            &render_trait_report(&traits),
            &render_error_report(&errors),
        ) {
            eprintln!("[audit-api-shape] error: writing artefacts: {e}");
            return 2;
        }
        println!("[audit-api-shape] wrote {ARTEFACT_DIR}/census-non-exhaustive.txt, {TRAIT_ARTEFACT_DIR}/census-trait-markers.txt and {ERROR_ARTEFACT_DIR}/census-errors.txt");
        let dir = root.join(crate::audit_api_contracts::ARTEFACT_DIR);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| {
            std::fs::write(
                dir.join("census-contracts.txt"),
                crate::audit_api_contracts::render_report(&contracts),
            )
        }) {
            eprintln!("[audit-api-shape] error: writing artefacts: {e}");
            return 2;
        }
        println!(
            "[audit-api-shape] wrote {}/census-contracts.txt",
            crate::audit_api_contracts::ARTEFACT_DIR
        );
    }
    println!("[audit-api-shape] A31: {} false panic claims, {} undocumented panic paths, {} part-field rejections; A35: {} minting findings",
        contracts.false_claims.len(), contracts.undocumented.len(), contracts.rejections.len(), contracts.minting.len());
    println!("[audit-api-shape] P1: {} unregistered non_exhaustive enums, {} pending growable enums, {} struct variants, {} foreign match sites, {} all-pub structs, {} registry premises; P2: {} unmarked traits, {} marker mismatches; P5: {} error types without Display + Error, {} foreign, {} string results, {} names; A20b: {} Widget probes, {} contract premises, {} WidgetInternals",
        shapes.enums.len(), shapes.pending.len(), shapes.variants.len(), shapes.foreign_matches.len(), shapes.structs.len(), shapes.registry.len(), traits.unmarked.len(), traits.marker.len(),
        errors.impls.len(), errors.foreign.len(), errors.strings.len(), errors.names.len(), widget.probes.len(), widget.registry.len(), widget.internals.len());
    println!("[audit-api-shape] A36: {} second direction enums, {} second navigation enums, {} second cell addresses; A27b: {} second flex enums",
        vocabulary.directions.len(), vocabulary.navigation.len(), vocabulary.cells.len(), vocabulary.flex.len());
    println!(
        "[audit-api-shape] residue: {}",
        residue
            .arms()
            .iter()
            .map(|(n, l)| format!("{n} {}", l.len()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if all.is_empty() {
        println!("[audit-api-shape] PASS");
        0
    } else {
        println!("[audit-api-shape] FAIL ({} findings)", all.len());
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(sources: &[(&str, &str)]) -> Index {
        let mut index = Index::default();
        for (krate, source) in sources {
            index.synthetic(krate, &format!("crates/openapp-{krate}/src/lib.rs"), source);
        }
        index.finish(&vec!["umbrella".into()]);
        index
    }

    fn entries(text: &str) -> Vec<Entry> {
        parse_registry(text)
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the P1 shape rules name an unregistered non_exhaustive enum, a pending growable enum, a bare struct variant of a growable enum, a foreign match of a growable enum and an all-pub struct, skip markers, and make a false registry premise a finding
    #[test]
    fn shape_rules_discriminate() {
        let index = surface(&[
            ("leaf", "pub enum Open { A, B } #[non_exhaustive] pub enum Grows { A, B { x: u8 } } #[non_exhaustive] pub enum Answer { Yes, No } \
                pub enum Window {} pub enum Pending { A, B { x: u8 } } pub struct Lit { pub a: u8 } pub struct Size { pub w: f32 } \
                pub struct Opaque { a: u8 } #[non_exhaustive] pub struct Fine { pub a: u8 } pub enum Hidden { A } \
                pub fn home(p: Pending) -> u8 { match p { Pending::A => 0, Pending::B { .. } => 1 } }"),
            ("umbrella", "pub use leaf::{Open, Grows, Answer, Window, Pending, Lit, Size, Opaque, Fine}; \
                pub fn away(p: leaf::Pending, g: Grows) -> u8 { use leaf::Open::*; let _ = match g { Grows::A => 0, _ => 1 }; \
                    match (p, Open::A) { (leaf::Pending::A, A) => 0, _ => 1 } }"),
        ]);
        let growable = entries("Grows crates/openapp-leaf/src/lib.rs a style input\nPending crates/openapp-leaf/src/lib.rs a position input\n\
            Hidden crates/openapp-leaf/src/lib.rs not reachable\nWindow crates/openapp-leaf/src/lib.rs a marker");
        let census = shape_census(
            &index,
            &index,
            &growable,
            &entries("Size crates/openapp-leaf/src/lib.rs a closed geometric value"),
        );
        let items = |l: &[Finding]| l.iter().map(|f| f.item.clone()).collect::<Vec<_>>();
        assert_eq!(
            items(&census.enums),
            ["leaf::Answer"],
            "an exhaustive enum is the default; only an unregistered attribute is a finding"
        );
        assert_eq!(items(&census.pending), ["leaf::Pending"]);
        assert_eq!(items(&census.variants), ["leaf::Grows::B"]);
        assert_eq!(items(&census.latent_variants), ["leaf::Pending::B"]);
        assert_eq!(
            items(&census.foreign_matches),
            ["leaf::Grows", "leaf::Pending"],
            "the home match of Pending and the match on exhaustive Open are not findings"
        );
        assert_eq!(items(&census.structs), ["leaf::Lit"]);
        assert_eq!(census.markers, ["leaf::Window"]);
        let open = census
            .inventory
            .iter()
            .find(|r| r.item == "leaf::Open")
            .map(|r| r.foreign_matches.len());
        assert_eq!(
            open,
            Some(1),
            "a fn-local glob import of variants is read: {:?}",
            census.inventory
        );
        assert_eq!(census.registry.len(), 2, "{:?}", census.registry);
        assert!(census
            .registry
            .iter()
            .any(|f| f.why.contains("not umbrella-reachable")));
        assert!(census
            .registry
            .iter()
            .any(|f| f.why.contains("uninhabited marker")));
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the P2 rules accept a sealed trait and a marked trait whose list matches, and name an unmarked trait and a mismatched list
    #[test]
    fn trait_rules_discriminate() {
        let index = surface(&[
            ("leaf", "mod private { pub trait Sealed {} } pub trait Closed: private::Sealed { fn a(&self); } pub trait Via: Closed {} \
                /// User-implementable: required `a`.\npub trait Good { fn a(&self); fn b(&self) {} } \
                /// User-implementable: required `a`.\npub trait Bad { fn a(&self); fn c(&self); } pub trait Bare { fn a(&self); }"),
            ("umbrella", "pub use leaf::{Closed, Via, Good, Bad, Bare};"),
        ]);
        let census = trait_census(&index, &index);
        assert_eq!(
            census
                .unmarked
                .iter()
                .map(|f| f.item.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["leaf::Bare", "leaf::Via"])
        );
        assert_eq!(
            census
                .marker
                .iter()
                .map(|f| f.item.as_str())
                .collect::<Vec<_>>(),
            ["leaf::Bad"]
        );
        assert!(census
            .traits
            .iter()
            .any(|(s, k)| s.name() == "Closed" && matches!(k, TraitClass::Sealed(_))));
        assert!(
            census
                .traits
                .iter()
                .any(|(s, k)| s.name() == "Via" && *k == TraitClass::Open),
            "sealing is not transitive"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=a supertrait in a #[doc(hidden)] pub mod __sealed / __private seals exactly as a private one, and the same seal re-exported by the umbrella seals nothing
    #[test]
    fn a_hidden_seal_module_seals_and_an_umbrella_reachable_one_does_not() {
        let leaf = "#[doc(hidden)] pub mod __sealed { pub trait Seal {} } #[doc(hidden)] pub mod __private { pub trait Seal {} } \
            pub trait ViaSealed: __sealed::Seal { fn a(&self); } pub trait ViaPrivate: __private::Seal { fn a(&self); }";
        let index = surface(&[
            ("leaf", leaf),
            ("umbrella", "pub use leaf::{ViaSealed, ViaPrivate};"),
        ]);
        let census = trait_census(&index, &index);
        for item in ["ViaSealed", "ViaPrivate"] {
            assert!(
                census.traits.iter().any(|(s, k)| s.name() == item
                    && matches!(k, TraitClass::Sealed(how) if how.contains("hidden seal module"))),
                "{item} is sealed by its hidden seal module: {:?}",
                census
                    .traits
                    .iter()
                    .map(|(s, k)| (s.name(), k))
                    .collect::<Vec<_>>()
            );
        }
        let index = surface(&[
            ("leaf", leaf),
            (
                "umbrella",
                "pub use leaf::{ViaSealed, ViaPrivate}; pub use leaf::__sealed;",
            ),
        ]);
        let census = trait_census(&index, &index);
        assert!(
            census
                .traits
                .iter()
                .any(|(s, k)| s.name() == "ViaSealed" && *k == TraitClass::Open),
            "an umbrella-reachable seal module seals nothing"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the schema-macro templates are read for field visibility, so a pub(crate) field keeps a generated struct off the all-pub arm
    #[test]
    fn template_field_visibility() {
        let mut vis = Vec::new();
        template_fields("$( $(#[$d:meta])* pub $f: $t, )* pub(crate) roles: std::collections::BTreeMap<&'static str, Color>,".parse().unwrap(), &mut vis);
        assert_eq!(vis, [true, false]);
    }

    const ERRORS_LEAF: &str = "use std::fmt; use std::error::Error; \
        pub enum GoodError { A } impl fmt::Display for GoodError { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(\"a\") } } impl Error for GoodError {} \
        pub struct BareError; impl std::fmt::Display for BareError { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) } } \
        pub enum LeakError { Io(ureq::Error) } impl fmt::Display for LeakError { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) } } impl std::error::Error for LeakError {} \
        pub enum Outcome { No } impl fmt::Display for Outcome { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { Ok(()) } } impl Error for Outcome {} \
        pub struct MoveRefused; \
        pub mod outcome { pub type Result<T> = core::result::Result<T, super::Outcome>; } \
        pub struct Url; impl Url { pub fn parse(s: &str) -> Result<Self, String> { todo!() } pub fn ok(&self) -> Result<(), GoodError> { todo!() } pub fn take(self) -> Result<u8, Self> { todo!() } \
            fn private(&self) -> Result<(), String> { todo!() } pub fn boxed(&self) -> Option<Result<u8, Box<dyn std::error::Error + Send>>> { None } } \
        impl std::str::FromStr for Url { type Err = &'static str; fn from_str(s: &str) -> Result<Self, &'static str> { todo!() } } \
        pub fn aliased() -> outcome::Result<u8> { todo!() } pub fn callback(f: impl FnOnce(Result<u8, String>)) {} pub fn io() -> std::io::Result<()> { Ok(()) } \
        pub trait Loader { fn load(&self) -> Result<u8, &str>; } \
        pub struct HiddenError; pub fn hidden() -> Result<(), String> { todo!() }";

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the P5 rules name an error type without Display or Error, a foreign field, a String / &str / Box<dyn Error> error slot in a reachable signature (callbacks, aliases and trait-impl Err included) and a mis-named error-position type, and skip private and unreachable items
    #[test]
    fn error_rules_discriminate() {
        let mut index = Index::default();
        index.synthetic("leaf", "crates/openapp-leaf/src/lib.rs", ERRORS_LEAF);
        index.synthetic("umbrella", "crates/openapp/src/lib.rs", "pub use leaf::{GoodError, BareError, LeakError, Outcome, MoveRefused, Url, aliased, callback, io, Loader};");
        index.declare_extern("leaf", "ureq");
        index.finish(&vec!["umbrella".into()]);
        let c = error_census(&index, &index);
        let items = |l: &[Finding]| l.iter().map(|f| f.item.clone()).collect::<Vec<_>>();
        assert_eq!(
            items(&c.impls),
            ["leaf::BareError", "leaf::MoveRefused"],
            "{:?}",
            c.impls
        );
        assert!(c
            .impls
            .iter()
            .any(|f| f.item == "leaf::BareError" && f.why.contains("no std::error::Error")));
        assert_eq!(items(&c.foreign), ["leaf::LeakError"]);
        assert!(c.foreign[0].why.contains("ureq::Error"));
        assert_eq!(
            items(&c.strings),
            [
                "<leaf::Url as std::str::FromStr>::Err",
                "leaf::Loader::load",
                "leaf::Url::boxed",
                "leaf::Url::parse",
                "leaf::callback"
            ],
            "{:?}",
            c.strings
        );
        assert_eq!(
            items(&c.names),
            ["leaf::Outcome"],
            "the alias body puts Outcome in the error position"
        );
        assert!(
            c.types.iter().all(|r| r.item != "leaf::HiddenError"),
            "an unreachable error type is not censused"
        );
    }

    // API heat 3 census, P5: the live umbrella has no error-convention finding.
    // GREEN since API heat 3 lane E.
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=cargo xtask audit-api-shape's P5 census reports no finding on the live umbrella surface
    #[test]
    fn the_live_umbrella_has_no_error_findings() {
        let root = crate::walk::resolve_workspace_root();
        let index = Index::workspace(&root);
        assert!(index.errors.is_empty(), "{:?}", index.errors);
        let c = error_census(&index, &index);
        assert!(
            c.types.len() > 30 && c.signatures > 50,
            "non-vacuity: {} error types, {} signatures",
            c.types.len(),
            c.signatures
        );
        assert!(c.findings() == 0, "API heat 3 census, P5: {} error types without Display + Error, {} foreign, {} string results, {} names:\n{}",
            c.impls.len(), c.foreign.len(), c.strings.len(), c.names.len(),
            c.arms().iter().flat_map(|(_, l)| l.iter()).map(Finding::render).collect::<Vec<_>>().join("\n"));
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the A20b contract arm names a Widget item missing from the contract list, a registered name the trait lacks, an unsealed or missing WidgetInternals and an impl of it outside openapp-widget
    /// A synthetic openapp-widget under a synthetic `openapp` umbrella
    /// (`umbrella` is what the umbrella's lib.rs says; the default re-exports
    /// `Widget` alone).
    fn widget_world(widget_crate: &str, umbrella: &str) -> Index {
        let mut index = Index::default();
        index.synthetic(
            "openapp_widget",
            "crates/openapp-widget/src/lib.rs",
            widget_crate,
        );
        index.synthetic("openapp", "crates/openapp/src/lib.rs", umbrella);
        index.finish(&vec!["openapp".into()]);
        index
    }
    const UMBRELLA_WIDGET_ONLY: &str = "pub use openapp_widget::widget::Widget;";
    const SEALED_INTERNALS: &str =
        "mod sealed { pub trait Sealed {} } pub trait WidgetInternals: sealed::Sealed {}";

    #[test]
    fn contract_rules_discriminate() {
        let index = widget_world(&format!("pub mod widget {{ pub trait Widget {{ fn paint(&self); fn probe(&self) -> bool {{ false }} fn into_boxed_widget(self) {{}} }} }} {SEALED_INTERNALS}"), UMBRELLA_WIDGET_ONLY);
        let contract = parse_contract("# header\npaint  the widget draws itself\nghost  not on the trait\npaint  twice\nbare\ninto_boxed_widget  erasure");
        let impls = [
            ImplSite {
                file: "crates/openapp-widget/src/widget_internals.rs".into(),
                line: 1,
                self_ty: "T".into(),
            },
            ImplSite {
                file: "crates/openapp-widgets/src/button.rs".into(),
                line: 9,
                self_ty: "Button".into(),
            },
        ];
        let c = contract_census(&index, &contract, &impls);
        assert_eq!(c.items, ["paint", "probe", "into_boxed_widget"]);
        assert_eq!(
            c.probes.iter().map(|f| f.item.as_str()).collect::<Vec<_>>(),
            ["openapp_widget::widget::Widget::probe"]
        );
        let premises: Vec<(&str, usize)> = c
            .registry
            .iter()
            .map(|f| (f.item.as_str(), f.line))
            .collect();
        assert_eq!(
            premises,
            [("ghost", 3), ("paint", 4), ("bare", 5)],
            "{:?}",
            c.registry
        );
        assert_eq!(
            c.internals
                .iter()
                .map(|f| f.item.as_str())
                .collect::<Vec<_>>(),
            ["impl WidgetInternals for Button"],
            "the home impl is allowed: {:?}",
            c.internals
        );

        let open = widget_world(
            "pub mod widget { pub trait Widget { fn paint(&self); } } pub trait WidgetInternals {}",
            UMBRELLA_WIDGET_ONLY,
        );
        let c = contract_census(&open, &parse_contract("paint  draws"), &[]);
        assert!(
            c.internals.iter().any(|f| f.why.starts_with("not sealed")),
            "{:?}",
            c.internals
        );
        let none = widget_world(
            "pub mod widget { pub trait Widget { fn paint(&self); } }",
            UMBRELLA_WIDGET_ONLY,
        );
        let c = contract_census(&none, &parse_contract("paint  draws"), &[]);
        assert!(
            c.internals
                .iter()
                .any(|f| f.why.contains("defines no `WidgetInternals`")),
            "{:?}",
            c.internals
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the W2 rules of the A20b arm name an umbrella-reachable WidgetInternals (a root re-export or a prelude entry) and a Widget without the erasure, and are silent on a workspace-only WidgetInternals and a Widget that carries the listed erasure
    #[test]
    fn prelude_and_erasure_rules_discriminate() {
        let widget = format!("pub mod widget {{ pub trait Widget {{ fn paint(&self); fn into_boxed_widget(self) {{}} }} }} {SEALED_INTERNALS}");
        let contract =
            parse_contract("paint  draws\ninto_boxed_widget  erasure for containers; app-facing");
        let home = ImplSite {
            file: "crates/openapp-widget/src/widget_internals.rs".into(),
            line: 1,
            self_ty: "T".into(),
        };

        let quiet = contract_census(
            &widget_world(&widget, UMBRELLA_WIDGET_ONLY),
            &contract,
            std::slice::from_ref(&home),
        );
        assert_eq!(
            quiet.findings().count(),
            0,
            "{:?}",
            quiet.findings().collect::<Vec<_>>()
        );

        for umbrella in ["pub use openapp_widget::{widget::Widget, WidgetInternals};",
            "pub use openapp_widget::widget::Widget; pub mod prelude { pub use openapp_widget::WidgetInternals; }"] {
            let c = contract_census(&widget_world(&widget, umbrella), &contract, std::slice::from_ref(&home));
            let reachable: Vec<(&str, &str)> = c.internals.iter().map(|f| (f.item.as_str(), f.why.split(':').next().unwrap())).collect();
            assert_eq!(reachable, [("openapp_widget::WidgetInternals", "umbrella-reachable")], "{umbrella}: {:?}", c.internals);
            assert!(c.probes.is_empty() && c.registry.is_empty(), "{umbrella}: {:?} {:?}", c.probes, c.registry);
        }

        let bare = format!(
            "pub mod widget {{ pub trait Widget {{ fn paint(&self); }} }} {SEALED_INTERNALS}"
        );
        let c = contract_census(
            &widget_world(&bare, UMBRELLA_WIDGET_ONLY),
            &parse_contract("paint  draws"),
            std::slice::from_ref(&home),
        );
        let erasure: Vec<(&str, usize, &str)> = c
            .registry
            .iter()
            .map(|f| (f.item.as_str(), f.line, f.file.as_str()))
            .collect();
        assert_eq!(
            erasure,
            [(
                "openapp_widget::widget::Widget::into_boxed_widget",
                0,
                WIDGET_CONTRACT
            )],
            "{:?}",
            c.registry
        );
        assert!(
            c.probes.is_empty() && c.internals.is_empty(),
            "{:?} {:?}",
            c.probes,
            c.internals
        );
        // Listed but off the trait is the registry's own premise finding, once.
        let c = contract_census(
            &widget_world(&bare, UMBRELLA_WIDGET_ONLY),
            &contract,
            std::slice::from_ref(&home),
        );
        assert_eq!(
            c.registry
                .iter()
                .map(|f| (f.item.as_str(), f.line))
                .collect::<Vec<_>>(),
            [("into_boxed_widget", 2)],
            "{:?}",
            c.registry
        );
    }

    // A20b census: Widget carries only the contract list (the erasure
    // included), and WidgetInternals is sealed, off the umbrella, with no impl
    // outside openapp-widget. GREEN since API heat 3 lane W; API W2 added the
    // umbrella and erasure rules (registered RED in scripts/known_red_tests.txt
    // until W2 landed).
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=cargo xtask audit-api-shape's A20b arm reports no Widget probe, no false contract line, the erasure on Widget and a sealed, umbrella-unreachable, home-only WidgetInternals on the live workspace
    #[test]
    fn the_live_widget_trait_carries_only_its_contract() {
        let root = crate::walk::resolve_workspace_root();
        let index = Index::workspace(&root);
        assert!(index.errors.is_empty(), "{:?}", index.errors);
        let contract =
            parse_contract(&std::fs::read_to_string(root.join(WIDGET_CONTRACT)).unwrap());
        let c = contract_census(
            &index,
            &contract,
            &workspace_impls(&root, WIDGET_INTERNALS).unwrap(),
        );
        assert!(
            c.items.len() > 40,
            "non-vacuity: Widget has {} items",
            c.items.len()
        );
        let total = c.findings().count();
        assert!(
            total == 0,
            "A20b census: {} Widget probes, {} contract premises, {} WidgetInternals findings:\n{}",
            c.probes.len(),
            c.registry.len(),
            c.internals.len(),
            c.findings()
                .map(Finding::render)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=the A36 rules name a second reading-direction enum (either spelling), a second four-arrow enum and a second row/col struct, skip the canonical ones and unreachable ones, and name a missing canonical type
    #[test]
    fn vocabulary_rules_discriminate() {
        let index = surface(&[
            ("leaf", "pub enum Dir { Auto, Ltr, Rtl } pub enum Wire { LeftToRight, RightToLeft } pub enum Resolved { Ltr, Rtl } \
                pub enum Arrow { Up, Down, Left, Right } pub enum Nav { Right, Down, Left, Up } pub enum Key { Up, Down, Left, Right, Home } \
                pub struct Addr { pub row: u32, pub col: u32 } pub struct Cell { pub row: usize, pub col: usize } pub struct Pos { pub line: u32, pub column: u32 } \
                pub struct Hidden { pub row: u8, pub col: u8 } pub struct Table<T> { pub row: T, pub column: T } pub enum Private { Ltr, Rtl } \
                pub enum Order { RightToLeft, LeftToRight, IconsFirst } pub(crate) struct Internal { pub row: u8, pub col: u8 } \
                pub enum Axis { Row, Column } pub enum Turn { Row, Column, Both }"),
            ("umbrella", "pub use leaf::{Dir, Wire, Resolved, Arrow, Nav, Key, Addr, Cell, Pos, Order, Axis, Turn};"),
        ]);
        let public = index.crate_public();
        let census = vocabulary_census_with(
            &index,
            &index,
            &public,
            &["leaf", "Dir"],
            &["leaf", "Arrow"],
            &["leaf", "Addr"],
        );
        let items = |l: &[Finding]| l.iter().map(|f| f.item.clone()).collect::<Vec<_>>();
        assert_eq!(items(&census.directions), ["leaf::Resolved", "leaf::Wire"], "both spellings, Auto optional; Order names an order, not a direction; Private is crate-public only");
        assert_eq!(
            items(&census.navigation),
            ["leaf::Nav"],
            "variant order is irrelevant; a key enum with Home is not a navigation set"
        );
        assert_eq!(items(&census.cells), ["leaf::Cell", "leaf::Hidden"], "line/column is a text position, row/column a variant table; a crate-public row/col struct off the umbrella still counts");
        assert!(
            census.flex.iter().any(|f| f.item == "leaf::Axis")
                && census.flex.iter().all(|f| f.item != "leaf::Turn"),
            "a Row/Column enum is a second flex axis; Row/Column/Both is not: {:?}",
            census.flex
        );
        assert_eq!(census.inspected, 9);
        let missing = vocabulary_census_with(
            &index,
            &index,
            &public,
            &["leaf", "Gone"],
            &["leaf", "Key"],
            &["leaf", "Pos"],
        );
        assert!(missing
            .directions
            .iter()
            .any(|f| f.item == "leaf::Gone" && f.why.contains("not a reachable")));
        assert!(
            missing.navigation.iter().any(|f| f.item == "leaf::Key"),
            "a canonical id that is not of its concept is named"
        );
        assert!(missing.cells.iter().any(|f| f.item == "leaf::Pos"));
    }

    // API heat 3 lane D witness (audit A36): the live umbrella reaches one
    // reading direction, one navigation direction and one cell address. GREEN
    // since API heat 3 lane D.
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=cargo xtask audit-api-shape's A36 census reports no second direction, navigation or cell-address type on the live umbrella surface
    #[test]
    fn the_live_umbrella_has_one_vocabulary_per_concept() {
        let root = crate::walk::resolve_workspace_root();
        let index = Index::workspace(&root);
        assert!(index.errors.is_empty(), "{:?}", index.errors);
        let census = vocabulary_census(&index, &index, &index.crate_public());
        assert!(census.findings() == 0, "A36 / A27b census: {} second direction enums, {} second navigation enums, {} second cell addresses, {} second flex enums:\n{}",
            census.directions.len(), census.navigation.len(), census.cells.len(), census.flex.len(),
            census.directions.iter().chain(&census.navigation).chain(&census.cells).chain(&census.flex).map(Finding::render).collect::<Vec<_>>().join("\n"));
    }

    // API heat 1 / 2 / 3 census: the live umbrella has no P1 / P2 finding,
    // pending and foreign-match lists included. GREEN since API heat 3 lane T
    // .
    // SEAM-TEST-TAXONOMY: cell=D14 × L8; kind=mechanism-witness; mechanism=cargo xtask audit-api-shape's two censuses report no finding on the live umbrella surface
    #[test]
    fn the_live_umbrella_has_no_shape_findings() {
        let root = crate::walk::resolve_workspace_root();
        let index = Index::workspace(&root);
        assert!(index.errors.is_empty(), "{:?}", index.errors);
        let shapes = shape_census(
            &index,
            &index,
            &read_registry(&root, GROWABLE_ENUMS).unwrap(),
            &read_registry(&root, CLOSED_STRUCTS).unwrap(),
        );
        let traits = trait_census(&index, &index);
        let total = shapes.shape_findings()
            + shapes.pending.len()
            + shapes.foreign_matches.len()
            + shapes.registry.len()
            + traits.unmarked.len()
            + traits.marker.len();
        assert!(total == 0, "API heat 2 census: {} unregistered non_exhaustive enums, {} pending growable enums, {} struct variants, {} foreign match sites, {} all-pub structs, {} registry premises, {} unmarked traits, {} marker mismatches \
            (full lists: API_CENSUS_OUT=1 cargo xtask audit-api-shape)",
            shapes.enums.len(), shapes.pending.len(), shapes.variants.len(), shapes.foreign_matches.len(), shapes.structs.len(), shapes.registry.len(), traits.unmarked.len(), traits.marker.len());
    }
}
