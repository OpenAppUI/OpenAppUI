//! `tr!` — the compile-time-validated translation macro for `openapp-i18n`.
//!
//! This proc-macro sub-crate (modeled on `openapp-model-derive`) provides the
//! function-like macro `tr!(key_literal [, name = expr]*)`, re-exported from
//! `openapp-i18n` as `openapp_i18n::tr`. At **macro-expansion time** it:
//!
//! 1. **discovers the i18n root** — `OPENAPP_I18N_DIR` when it is set;
//!    otherwise `i18n/` beside the *invoking* crate's `Cargo.toml` when that
//!    directory exists; otherwise `<workspace>/i18n/`, where the workspace is
//!    the nearest manifest above the crate whose parsed TOML has a `workspace`
//!    table. When none exists the call fails with an error naming every path
//!    it tried. The override is read per crate: a crate's build script that
//!    prints `cargo:rustc-env=OPENAPP_I18N_DIR=<dir>` sets it for that crate
//!    alone, and OpenApp's own crates pin their catalogs that way, so a value
//!    set for a whole build (shell, `.cargo/config.toml` `[env]`) reaches only
//!    the app's crates;
//! 2. **parses every `<root>/en-US/*.ftl`** in lexicographic filename order with
//!    `fluent_syntax::parser::parse`, collecting message ids + each message's
//!    `{ $var }` reference set — a **duplicate message id is a macro-time error**
//!    (stricter than fluent's runtime last-wins);
//! 3. **validates the call** — an unknown key, or a named-arg set that does not
//!    match the message's referenced-var set, becomes a span-pointed
//!    `syn::Error::new(..).to_compile_error()` at the call site;
//! 4. **emits `include_str!(<abs .ftl>)`** for every parsed bundle file into a
//!    hidden const so cargo's native source tracking re-expands the macro on a
//!    `.ftl` edit (the portable track-path floor;
//!    `proc_macro::tracked_path` is unstable on the 1.96-stable channel);
//! 5. **expands to the runtime seam** — a block building a
//!    `::openapp_i18n::TranslationArgs` from the named args and calling
//!    `::openapp_i18n::translate(key, &args)` (the canonical runtime
//!    entrypoint). The expansion names `::openapp_i18n::…` via the
//!    re-export, so this crate does NOT depend on `openapp-i18n` (no cycle — the
//!    same one-way arrangement `openapp-model-derive` uses with `openapp-model`).
//!
//! Arg-TYPE checking: macro-time validation is key existence
//! + named-arg SET match, AND a per-arg NUMERIC/STRING classification read from the
//! en-US `.ftl` AST the macro already walks. A `$var` is classified NUMERIC iff it
//! is used, anywhere in the message's value or attribute patterns, as EITHER (A) the
//! selector of a CLDR plural `Select` — `{ $count -> [one] … *[other] … }`, detected
//! by a `VariantKey::NumberLiteral` arm or a `VariantKey::Identifier` naming a CLDR
//! plural category OTHER than the universal `*[other]` default ({zero,one,two,few,many})
//! — OR (B) an argument (positional or
//! named) of the `NUMBER()` builtin, or the selector of a `Select` whose selector is
//! itself `NUMBER($var)`. Every other referenced var (plain `{ $var }` placeable, or
//! the selector of a NON-plural `Select` keyed on ordinary identifiers) classifies
//! STRING — the safe default that preserves today's behavior. For a NUMERIC var the
//! expansion emits `__args.set_number(name, value)` (bound: `impl ArgNumber`, sealed
//! to the primitive numbers); for a STRING var it emits the unchanged
//! `__args.set_str(name, value)` (bound: `impl Into<Cow<'static, str>>`). The type
//! mismatch (`&str` where numeric, or a bare int/float where string) is thus rustc's,
//! on the standard-library / sealed-trait bounds — band-aid-immune. Classification is
//! per-var across the WHOLE message (union of signals); the arg-SET validation is
//! unchanged (it now runs over the classification map's keyset).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use proc_macro::TokenStream;
use proc_macro2::Span;
use proc_macro_crate::{crate_name, FoundCrate};
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Expr, Ident, LitStr, Token};

mod root;

/// One named argument in a `tr!` call: `name = expr`.
struct NamedArg {
    name: Ident,
    _eq: Token![=],
    value: Expr,
}

impl Parse for NamedArg {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(NamedArg {
            name: input.parse()?,
            _eq: input.parse()?,
            value: input.parse()?,
        })
    }
}

/// The parsed `tr!` invocation: a key string literal followed by zero or more
/// `, name = expr` named arguments.
struct TrInput {
    key: LitStr,
    args: Vec<NamedArg>,
}

impl Parse for TrInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let key: LitStr = input.parse()?;
        let mut args = Vec::new();
        if input.parse::<Option<Token![,]>>()?.is_some() {
            let parsed: Punctuated<NamedArg, Token![,]> = Punctuated::parse_terminated(input)?;
            args.extend(parsed);
        }
        Ok(TrInput { key, args })
    }
}

/// Compile-time-validated translation. `tr!("welcome", name = expr)` parses the
/// en-US bundle at macro-expansion time, checks the key exists and the named-arg
/// set matches the message's `{ $var }` references, and expands to
/// `::openapp_i18n::translate("welcome", &args)`.
///
/// The catalog it checks against is found per crate: `OPENAPP_I18N_DIR` when
/// the compiling crate sees it, else `i18n/` beside that crate's `Cargo.toml`,
/// else `<workspace>/i18n/`. Set the variable from a crate's own build script
/// (`println!("cargo:rustc-env=OPENAPP_I18N_DIR={dir}")`) to point that crate
/// alone somewhere else. OpenApp's crates pin their own catalogs, so a value
/// set for a whole build never redirects the framework's own calls.
///
/// See the crate-level docs for the expansion-time flow and the span-pointed
/// diagnostics an unknown key / arg-set mismatch / missing root produce.
#[proc_macro]
pub fn tr(input: TokenStream) -> TokenStream {
    let parsed = syn::parse_macro_input!(input as TrInput);
    match expand(parsed) {
        Ok(ts) => ts.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

fn expand(input: TrInput) -> syn::Result<proc_macro2::TokenStream> {
    // (a) discover the i18n root.
    let root = discover_i18n_root(input.key.span())?;

    // (b) parse every `<root>/en-US/*.ftl` and collect message ids + ref sets.
    let bundle = parse_en_us_bundle(&root, input.key.span())?;

    // (c) validate the call against the bundle.
    let key = input.key.value();
    let classes = match bundle.messages.get(&key) {
        Some(classes) => classes,
        None => {
            return Err(syn::Error::new(
                input.key.span(),
                format!(
                    "unknown i18n message id `{key}` — no such message in the en-US bundle \
                     (i18n root: {})",
                    root.display()
                ),
            ));
        }
    };
    // Card w5-120b: NUMBER() takes no options. The runtime's NUMBER returns an
    // error value for one, which Fluent prints as the literal "NUMBER()" with no
    // resolver error — a silent failure — so the call site refuses it here.
    if let Some(options) = bundle.number_options.get(&key) {
        return Err(syn::Error::new(
            input.key.span(),
            format!(
                "tr!(`{key}`): the message gives NUMBER() the option(s) {options:?} — NUMBER takes \
                 no options (the runtime would print \"NUMBER()\" and log nothing); drop the \
                 option, or format the value in code and pass it as text"
            ),
        ));
    }
    // The named-arg SET the call supplies. Each named arg's identifier is the
    // placeable `$var` name. The set-match validation is unchanged; it now runs over
    // the classification map's KEYSET (the referenced-var set).
    let refs: BTreeSet<String> = classes.keys().cloned().collect();
    let supplied: BTreeSet<String> = input.args.iter().map(|a| a.name.to_string()).collect();
    if supplied != refs {
        // Point at the first offending arg ident if there is one (an arg supplied
        // that the message does not reference); else at the key (the message
        // references vars the call omits).
        let (span, detail) = arg_mismatch_diagnostic(&input.args, &refs, input.key.span());
        return Err(syn::Error::new(
            span,
            format!(
                "tr!(`{key}`): argument mismatch — message references {} , call supplies {}{detail}",
                fmt_set(&refs),
                fmt_set(&supplied),
            ),
        ));
    }

    // (d) emit `include_str!(<abs .ftl>)` for every parsed file into a hidden const
    // so cargo's native source tracking re-expands on a `.ftl` edit.
    let track_consts: Vec<proc_macro2::TokenStream> = bundle
        .files
        .iter()
        .map(|abs| {
            let path = abs.to_string_lossy();
            quote! { const _: &str = include_str!(#path); }
        })
        .collect();

    // (e) expand to the runtime seam: build `TranslationArgs` from the named args
    // and call `::openapp_i18n::translate(key, &args)`.
    let key_lit = &input.key;
    let arg_setters: Vec<proc_macro2::TokenStream> = input
        .args
        .iter()
        .map(|a| {
            let name = a.name.to_string();
            let value = &a.value;
            // Pick the typed setter per the `.ftl`-derived classification: a NUMERIC
            // var (plural selector or NUMBER()-wrapped) routes through `set_number`
            // (bound `impl ArgNumber`, sealed to the primitive numbers — so a `&str` is
            // a compile error AND the value crosses as `FluentValue::Number`, firing
            // fluent's CLDR plural selector); every other var keeps the unchanged
            // `set_str` (bound `impl Into<Cow<'static, str>>`). The type-check is
            // rustc's on those bounds (DD-C3-2 lifted). The arg-SET validation above
            // guarantees `name` is in `classes`, so `Numeric` is the only branch that
            // can flip the setter; an absent name (impossible post-validation)
            // defaults to `set_str`.
            match classes.get(&name) {
                Some(ArgClass::Numeric) => quote! { __args.set_number(#name, #value); },
                _ => quote! { __args.set_str(#name, #value); },
            }
        })
        .collect();

    // The path to `openapp-i18n`, resolved so the expansion compiles both from a
    // DIRECT dependent (`::openapp_i18n`) and from an UMBRELLA-ONLY one
    // (`::openapp::__macro_support::openapp_i18n`) — audit 2026-09 A5-09.
    let i18n = openapp_i18n_path();
    Ok(quote! {
        {
            #(#track_consts)*
            let mut __args = #i18n::TranslationArgs::new();
            #(#arg_setters)*
            #i18n::translate(#key_lit, &__args)
        }
    })
}

/// Resolve a `::`-rooted path to the `openapp-i18n` crate that compiles whether
/// the consuming crate depends on `openapp-i18n` DIRECTLY or only through the
/// `openapp` umbrella.
///
/// A leading `::openapp_i18n` resolves only against the extern prelude (direct
/// deps), so an umbrella-only crate cannot resolve it. `proc-macro-crate`
/// inspects the CONSUMING crate's manifest: a direct dependent yields the bare
/// crate path (unchanged, honoring a rename), and any other crate falls back to
/// the umbrella's `__macro_support` re-export.
fn openapp_i18n_path() -> proc_macro2::TokenStream {
    match crate_name("openapp-i18n") {
        Ok(FoundCrate::Itself) => {
            let id = Ident::new("openapp_i18n", Span::call_site());
            quote!(::#id)
        }
        Ok(FoundCrate::Name(name)) => {
            let id = Ident::new(&name.replace('-', "_"), Span::call_site());
            quote!(::#id)
        }
        Err(_) => {
            let sub = Ident::new("openapp_i18n", Span::call_site());
            match crate_name("openapp") {
                Ok(FoundCrate::Name(name)) => {
                    let u = Ident::new(&name.replace('-', "_"), Span::call_site());
                    quote!(::#u::__macro_support::#sub)
                }
                Ok(FoundCrate::Itself) => quote!(crate::__macro_support::#sub),
                // Last resort: emit the conventional umbrella path; the resulting
                // resolution error names `openapp`, which is the actionable fix.
                Err(_) => quote!(::openapp::__macro_support::#sub),
            }
        }
    }
}

/// The runtime setter a referenced `$var` routes through, inferred from how the
/// en-US `.ftl` uses it (see the crate-level docs). `Numeric` ⇒ `set_number`
/// (sealed `ArgNumber` bound + `FluentValue::Number`); `String` ⇒ `set_str`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ArgClass {
    /// Plural-select selector, or `NUMBER()`-wrapped: emit `set_number`.
    Numeric,
    /// Plain placeable, or non-plural select selector: emit `set_str` (the safe,
    /// backward-compatible default).
    String,
}

impl ArgClass {
    /// Union of two observations of the SAME var across the message: a var seen
    /// numeric ANYWHERE is numeric (R3 — mixed use resolves to Numeric).
    fn union(self, other: ArgClass) -> ArgClass {
        match (self, other) {
            (ArgClass::Numeric, _) | (_, ArgClass::Numeric) => ArgClass::Numeric,
            _ => ArgClass::String,
        }
    }
}

/// The parsed en-US bundle: every message id mapped to its referenced `{ $var }`
/// names each classified NUMERIC/STRING, plus the absolute paths of the `.ftl`
/// files parsed (for `include_str!`).
struct Bundle {
    messages: BTreeMap<String, BTreeMap<String, ArgClass>>,
    /// The messages that give `NUMBER()` an option, with the option names:
    /// refused where a `tr!` names them — and only there, so one bad message
    /// does not break every call of the crate.
    number_options: BTreeMap<String, Vec<String>>,
    files: Vec<PathBuf>,
}

/// (a) Discover the i18n root (see `root::discover`). A missing root is a
/// span-pointed error, never a silent empty key set.
fn discover_i18n_root(span: proc_macro2::Span) -> syn::Result<PathBuf> {
    let override_dir = openapp_env::var("OPENAPP_I18N_DIR").ok();
    let manifest_dir = match override_dir.as_deref() {
        Some(dir) if !dir.is_empty() => PathBuf::new(),
        _ => std::env::var("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .map_err(|_| {
                syn::Error::new(
                span,
                "i18n root discovery failed — CARGO_MANIFEST_DIR is unset (set OPENAPP_I18N_DIR \
                 to point the `tr!` macro at the i18n catalog directory)",
            )
            })?,
    };
    root::discover(&manifest_dir, override_dir.as_deref())
        .map_err(|message| syn::Error::new(span, message))
}

/// (b) Parse every `<root>/en-US/*.ftl` in lexicographic filename order, collecting
/// message ids → `{ $var }` reference sets. A duplicate message id across the merged
/// files is a macro-time error (DD-C3-5).
fn parse_en_us_bundle(root: &Path, span: proc_macro2::Span) -> syn::Result<Bundle> {
    let en_us = root.join("en-US");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&en_us)
        .map_err(|e| {
            syn::Error::new(
                span,
                format!(
                    "i18n source-language bundle directory {} could not be read ({e}) — \
                     the `tr!` macro needs an `en-US/` subdirectory under the i18n root",
                    en_us.display()
                ),
            )
        })?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("ftl"))
        .collect();
    paths.sort();

    let mut messages: BTreeMap<String, BTreeMap<String, ArgClass>> = BTreeMap::new();
    let mut number_options: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in &paths {
        let src = std::fs::read_to_string(path).map_err(|e| {
            syn::Error::new(
                span,
                format!("failed to read i18n bundle file {} ({e})", path.display()),
            )
        })?;
        // `parse` returns the recovered Resource even on partial-parse errors; treat
        // any parse error as a macro-time error so author mistakes surface early.
        let resource = match fluent_syntax::parser::parse(src.as_str()) {
            Ok(r) => r,
            Err((_, errors)) => {
                let first = errors
                    .first()
                    .map(|e| format!("{e:?}"))
                    .unwrap_or_else(|| "unknown parse error".to_string());
                return Err(syn::Error::new(
                    span,
                    format!(
                        "i18n bundle file {} failed to parse as Fluent (.ftl): {first}",
                        path.display()
                    ),
                ));
            }
        };
        for entry in &resource.body {
            if let fluent_syntax::ast::Entry::Message(message) = entry {
                let id = message.id.name.to_string();
                let mut refs: BTreeMap<String, ArgClass> = BTreeMap::new();
                if let Some(pattern) = &message.value {
                    collect_pattern_vars(pattern, &mut refs);
                }
                for attr in &message.attributes {
                    collect_pattern_vars(&attr.value, &mut refs);
                }
                // Card w5-120b: the options given to NUMBER() anywhere in it.
                let mut options = Vec::new();
                if let Some(pattern) = &message.value {
                    collect_number_options(pattern, &mut options);
                }
                for attr in &message.attributes {
                    collect_number_options(&attr.value, &mut options);
                }
                if !options.is_empty() {
                    number_options.insert(id.clone(), options);
                }
                if messages.insert(id.clone(), refs).is_some() {
                    return Err(syn::Error::new(
                        span,
                        format!(
                            "duplicate i18n message id `{id}` across the en-US bundle files under \
                             {} — each message id must be unique (the `tr!` macro rejects \
                             duplicates at expansion time, stricter than Fluent's runtime \
                             last-wins)",
                            en_us.display()
                        ),
                    ));
                }
            }
        }
    }

    Ok(Bundle {
        messages,
        number_options,
        files: paths,
    })
}

/// The CLDR plural categories that SIGNAL a plural select. NOTE: bare `other` is
/// EXCLUDED — `*[other]` is the universal DEFAULT arm present in EVERY Fluent
/// select (a plural `{ $count -> [one] … *[other] … }` AND a gender/enum
/// `{ $g -> [male] … *[other] … }`), so `other` on its own is not a reliable
/// plural signal. A real plural select always carries at least one of these five
/// (or a `NumberLiteral` arm) BESIDE its `*[other]` default; a gender/enum select
/// carries none of them → its selector correctly stays STRING.
const PLURAL_SIGNAL_CATEGORIES: [&str; 5] = ["zero", "one", "two", "few", "many"];

/// Record `name` classified `class`, UNIONing with any prior observation (a var seen
/// numeric anywhere in the message is numeric; R3).
fn record(out: &mut BTreeMap<String, ArgClass>, name: &str, class: ArgClass) {
    out.entry(name.to_string())
        .and_modify(|c| *c = c.union(class))
        .or_insert(class);
}

/// The option names given to `NUMBER()` anywhere in `pattern`:
/// placeables, select selectors and variants, nested call arguments.
fn collect_number_options(pattern: &fluent_syntax::ast::Pattern<&str>, out: &mut Vec<String>) {
    use fluent_syntax::ast::{Expression, InlineExpression, PatternElement};
    fn inline(expr: &InlineExpression<&str>, out: &mut Vec<String>) {
        match expr {
            InlineExpression::FunctionReference { id, arguments } => {
                if id.name == "NUMBER" {
                    out.extend(arguments.named.iter().map(|a| a.name.name.to_string()));
                }
                for pos in &arguments.positional {
                    inline(pos, out);
                }
                for named in &arguments.named {
                    inline(&named.value, out);
                }
            }
            InlineExpression::Placeable { expression } => expression_of(expression, out),
            _ => {}
        }
    }
    fn expression_of(expr: &Expression<&str>, out: &mut Vec<String>) {
        match expr {
            Expression::Inline(i) => inline(i, out),
            Expression::Select { selector, variants } => {
                inline(selector, out);
                for variant in variants {
                    collect_number_options(&variant.value, out);
                }
            }
        }
    }
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            expression_of(expression, out);
        }
    }
}

/// Recursively collect every `{ $var }` reference name in a Fluent pattern (text +
/// placeables, including select-expression selectors/variants and nested call args),
/// classifying each as NUMERIC or STRING (see the crate-level docs).
fn collect_pattern_vars(
    pattern: &fluent_syntax::ast::Pattern<&str>,
    out: &mut BTreeMap<String, ArgClass>,
) {
    use fluent_syntax::ast::PatternElement;
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            collect_expr_vars(expression, out);
        }
    }
}

fn collect_expr_vars(
    expr: &fluent_syntax::ast::Expression<&str>,
    out: &mut BTreeMap<String, ArgClass>,
) {
    use fluent_syntax::ast::{Expression, InlineExpression};
    match expr {
        Expression::Inline(inline) => collect_inline_vars(inline, out),
        Expression::Select { selector, variants } => {
            // Signal A: a PLURAL-shaped select (a NumberLiteral arm or a CLDR-category
            // identifier arm) makes its selector var NUMERIC. Signal B tail: a select
            // whose selector is itself `NUMBER($var)` is handled by classifying the
            // selector inline below (the FunctionReference arm marks its args Numeric).
            let selector_var: Option<String> = match selector {
                InlineExpression::VariableReference { id } => Some(id.name.to_string()),
                _ => None,
            };
            if let Some(var) = &selector_var {
                if select_is_plural(variants) {
                    record(out, var, ArgClass::Numeric);
                } else {
                    // Non-plural select (e.g. `[male]`/`[female]`): the selector is a
                    // STRING key comparison — classify STRING (safe default).
                    record(out, var, ArgClass::String);
                }
            } else {
                // Non-variable selector (e.g. `NUMBER($var)`): classify it via the
                // inline walk so a `NUMBER(...)` selector still marks its args Numeric.
                collect_inline_vars(selector, out);
            }
            for variant in variants {
                collect_pattern_vars(&variant.value, out);
            }
        }
    }
}

/// A select is PLURAL-shaped iff at least one variant key is a numeric literal
/// (`[0]`/`[1]`) or a CLDR plural-category identifier OTHER than the universal
/// `*[other]` default (`[zero]`/`[one]`/`[two]`/`[few]`/`[many]`). A gender/enum
/// select keyed `[male]/[female]/*[other]` matches none of these → NOT plural,
/// so its selector correctly stays STRING (avoids the `*[other]` over-trigger).
fn select_is_plural(variants: &[fluent_syntax::ast::Variant<&str>]) -> bool {
    use fluent_syntax::ast::VariantKey;
    variants.iter().any(|v| match &v.key {
        VariantKey::NumberLiteral { .. } => true,
        VariantKey::Identifier { name } => PLURAL_SIGNAL_CATEGORIES.contains(name),
    })
}

fn collect_inline_vars(
    inline: &fluent_syntax::ast::InlineExpression<&str>,
    out: &mut BTreeMap<String, ArgClass>,
) {
    use fluent_syntax::ast::InlineExpression;
    match inline {
        InlineExpression::VariableReference { id } => {
            // A plain `{ $var }` placeable: STRING (the safe default). Numeric
            // classification only comes from a plural-select selector or a NUMBER()
            // wrapper (handled in the Select / FunctionReference arms); the union in
            // `record` upgrades a var to Numeric if it is ALSO seen in one of those.
            record(out, id.name, ArgClass::String);
        }
        InlineExpression::FunctionReference { id, arguments } => {
            // Signal B: NUMBER($var) — a var appearing (positionally or named) inside
            // the `NUMBER` builtin is NUMERIC. Other functions leave their var args at
            // their default (STRING) classification.
            let numeric_fn = id.name == "NUMBER";
            for pos in &arguments.positional {
                if numeric_fn {
                    mark_direct_var_numeric(pos, out);
                }
                collect_inline_vars(pos, out);
            }
            for named in &arguments.named {
                if numeric_fn {
                    mark_direct_var_numeric(&named.value, out);
                }
                collect_inline_vars(&named.value, out);
            }
        }
        InlineExpression::TermReference { arguments, .. } => {
            if let Some(args) = arguments {
                for pos in &args.positional {
                    collect_inline_vars(pos, out);
                }
                for named in &args.named {
                    collect_inline_vars(&named.value, out);
                }
            }
        }
        InlineExpression::Placeable { expression } => collect_expr_vars(expression, out),
        InlineExpression::StringLiteral { .. }
        | InlineExpression::NumberLiteral { .. }
        | InlineExpression::MessageReference { .. } => {}
    }
}

/// If `inline` is a direct `$var` reference, record it NUMERIC (used for the args of
/// the `NUMBER()` builtin — signal B). Non-variable args are left to the ordinary
/// inline walk.
fn mark_direct_var_numeric(
    inline: &fluent_syntax::ast::InlineExpression<&str>,
    out: &mut BTreeMap<String, ArgClass>,
) {
    use fluent_syntax::ast::InlineExpression;
    if let InlineExpression::VariableReference { id } = inline {
        record(out, id.name, ArgClass::Numeric);
    }
}

/// Pick the span + detail for an arg-set mismatch. Prefer pointing at the first
/// supplied arg the message does NOT reference (the common author error); otherwise
/// point at the key (the call omits a referenced var).
fn arg_mismatch_diagnostic(
    args: &[NamedArg],
    refs: &BTreeSet<String>,
    key_span: proc_macro2::Span,
) -> (proc_macro2::Span, String) {
    for arg in args {
        let name = arg.name.to_string();
        if !refs.contains(&name) {
            return (
                arg.name.span(),
                format!(" — argument `{name}` is not referenced by the message"),
            );
        }
    }
    (key_span, String::new())
}

/// Render a name set as `{ a, b }` in sorted order for stable diagnostics.
fn fmt_set(set: &BTreeSet<String>) -> String {
    let inner = set.iter().cloned().collect::<Vec<_>>().join(", ");
    format!("{{ {inner} }}")
}

#[cfg(test)]
mod tests {
    //! Unit tests for the per-var NUMERIC/STRING classifier — the `.ftl`-type-aware
    //! slice's inference rule, pinned directly (not just through the trybuild legs).
    //! Proc-macro crates cannot invoke their `#[proc_macro]` from unit tests, but the
    //! classifier helpers are ordinary functions over the `fluent-syntax` AST, so
    //! these exercise the exact walk `parse_en_us_bundle` runs at expansion time.
    use super::*;

    /// Classify every referenced var in the first message of a one-message `.ftl`.
    fn classify(ftl: &str) -> BTreeMap<String, ArgClass> {
        let resource = fluent_syntax::parser::parse(ftl).expect("test .ftl parses");
        let mut out = BTreeMap::new();
        for entry in &resource.body {
            if let fluent_syntax::ast::Entry::Message(message) = entry {
                if let Some(pattern) = &message.value {
                    collect_pattern_vars(pattern, &mut out);
                }
                for attr in &message.attributes {
                    collect_pattern_vars(&attr.value, &mut out);
                }
            }
        }
        out
    }

    #[test]
    fn plain_placeable_var_is_string() {
        // `welcome = Welcome, { $name }!` — `{ $name }` is a plain placeable → STRING
        // (the safe default that keeps today's string callers compiling via set_str).
        let c = classify("welcome = Welcome, { $name }!\n");
        assert_eq!(c.get("name"), Some(&ArgClass::String));
    }

    #[test]
    fn plural_select_selector_is_numeric() {
        // `{ $count -> [one] … *[other] … }` — the CLDR-plural-select selector is
        // NUMERIC (signal A), so the macro emits set_number and the count crosses as
        // FluentValue::Number → the CLDR plural matcher fires.
        let c = classify(
            "items-count = { $count ->\n    [one] one item\n   *[other] { $count } items\n}\n",
        );
        assert_eq!(
            c.get("count"),
            Some(&ArgClass::Numeric),
            "the plural-select selector `$count` must classify Numeric"
        );
    }

    #[test]
    fn number_literal_arm_select_selector_is_numeric() {
        // A select with an explicit `[0]`/`[1]` NumberLiteral arm is plural-shaped too
        // (signal A via VariantKey::NumberLiteral), even without a CLDR-category key.
        let c = classify("n = { $x ->\n    [0] zero\n   *[other] many\n}\n");
        assert_eq!(c.get("x"), Some(&ArgClass::Numeric));
    }

    #[test]
    fn non_plural_select_selector_is_string() {
        // A select whose keys are ordinary identifiers (NOT CLDR plural categories)
        // keeps its selector STRING — signal A does not fire.
        let c = classify("g = { $kind ->\n    [a] A\n   *[b] B\n}\n");
        assert_eq!(
            c.get("kind"),
            Some(&ArgClass::String),
            "a select with only non-CLDR identifier keys keeps its selector STRING"
        );

        // The `*[other]` over-trigger fix: `*[other]` is the universal DEFAULT arm
        // in EVERY Fluent select, so it is NOT a plural signal on its own — only
        // [zero]/[one]/[two]/[few]/[many] or a NumberLiteral arm are. A gender/enum
        // select using the conventional `*[other]` default must therefore classify
        // its selector STRING. (Under the pre-fix rule — which counted bare `other`
        // — this was misclassified Numeric, forcing a baffling `&str: ArgNumber`
        // error on a gender-string caller. This assertion pins the fix.)
        let g =
            classify("greet = { $gender ->\n    [male] Mr\n    [female] Ms\n   *[other] Mx\n}\n");
        assert_eq!(
            g.get("gender"),
            Some(&ArgClass::String),
            "a gender/enum select with a *[other] default keeps its selector STRING (no over-trigger)"
        );
    }

    #[test]
    fn number_wrapped_var_is_numeric() {
        // `{ NUMBER($count) }` — signal B: a var inside the NUMBER() builtin is
        // NUMERIC even without a plural select.
        let c = classify("price = { NUMBER($amount) }\n");
        assert_eq!(c.get("amount"), Some(&ArgClass::Numeric));
    }

    #[test]
    fn number_wrapped_var_with_named_opts_is_numeric() {
        // `{ NUMBER($count, minimumFractionDigits: 2) }` — the positional var is
        // NUMERIC; the named option is not a var reference.
        let c = classify("p = { NUMBER($n, minimumFractionDigits: 2) }\n");
        assert_eq!(c.get("n"), Some(&ArgClass::Numeric));
    }

    #[test]
    fn non_number_function_var_stays_string() {
        // A var inside a NON-`NUMBER` function keeps its default STRING classification.
        let c = classify("d = { DATETIME($when) }\n");
        assert_eq!(c.get("when"), Some(&ArgClass::String));
    }

    #[test]
    fn mixed_use_unions_to_numeric() {
        // R3: the SAME var used as a plural selector AND a plain placeable elsewhere
        // unions to Numeric (numeric-anywhere wins).
        let c = classify("m = { $count ->\n    [one] one\n   *[other] { $count } items\n}\n");
        assert_eq!(c.get("count"), Some(&ArgClass::Numeric));
    }
}
