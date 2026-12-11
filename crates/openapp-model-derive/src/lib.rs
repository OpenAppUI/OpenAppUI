//! `#[derive(ModelRow)]` — the zero-boilerplate table-row derive for `openapp-model`.
//!
//! This proc-macro sub-crate emits the glue that turns a plain struct into a
//! [`ModelRow`](https://docs.rs/openapp-model) — the runtime cell-access contract a
//! `RowsModel<R>` delegates to. It is re-exported from `openapp-model` as
//! `openapp_model::ModelRow` (the derive, beside the trait of the same name) and
//! from the umbrella as `openapp::ModelRow`, so an app writes
//! `use openapp::ModelRow;` and never names this crate directly. The prelude
//! does not carry it: `Row` there is the layout container.
//!
//! # What it emits
//!
//! For
//!
//! ```ignore
//! #[derive(ModelRow)]
//! struct Person { name: String, age: u32 }
//! ```
//!
//! the macro emits:
//!
//! 1. **A fieldwise column-id enum** — `pub enum PersonColumn { Name, Age }`
//!    (`#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]`, one PascalCased
//!    variant per named field). This is the `type ColumnId`: the app
//!    hand-writes no enum, and a column rename or reorder becomes a
//!    compiler-caught change.
//! 2. **`impl ModelRow for Person`** with `type ColumnId = PersonColumn;
//!    type Cell = CellValue;`, a `columns()` returning one `ColumnSpec` per
//!    field, and a `cell(&self, col)` whose body matches each variant to
//!    `Some(CellValue::from(self.field.clone()))`.
//!
//! # Column attributes
//!
//! Each column defaults exactly as `ColumnSpec::new` does: the label is the
//! field name, the width is `Auto`, and the column is neither sortable nor
//! resizable. A `#[column(..)]` attribute on the field changes that:
//!
//! ```ignore
//! #[derive(ModelRow)]
//! struct Person {
//!     #[column(sortable, resizable, label = "Name", width = Flex(2))]
//!     name: String,
//!     #[column(sortable, width = Fixed(64.0))]
//!     age: u32,
//! }
//! ```
//!
//! - `sortable` / `sortable = <bool>`: a header click sorts the table by it.
//! - `resizable` / `resizable = <bool>`: the column can be resized in the view.
//! - `label = "<text>"`: the header label.
//! - `width = Auto | Fixed(<px>) | Flex(<weight>)`: how the column sizes
//!   itself (a finite, non-negative pixel width; a `u16` flex weight).
//!
//! An unknown key, a repeated key or a malformed value is a compile error at
//! the offending tokens.
//!
//! # The typed-not-stringly compile gate
//!
//! The emitted `cell()` body converts each field via
//! `::openapp_model::CellValue::from(self.field.clone())`. `CellValue` has an
//! **explicit per-type `From` set** (no blanket impl). A field whose type has no
//! `From<…> for CellValue` — e.g. a bare struct, or a lossy `u64`/`i128`/`u128`
//! — is therefore a *structural compile error*, not a silent stringly/`Any`
//! fallback.
//!
//! # Input-shape guard
//!
//! `#[derive(ModelRow)]` on an enum, a union, a tuple-struct, or a unit struct (none
//! of which has named fields → no column labels) emits a `compile_error!`
//! naming the constraint (`"#[derive(ModelRow)] requires a struct with named
//! fields"`).

#![forbid(unsafe_code)]
use std::collections::HashMap;

use proc_macro::TokenStream;
use proc_macro2::Span;
use proc_macro_crate::{crate_name, FoundCrate};
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::{parse_macro_input, Data, DeriveInput, Fields, Ident};

/// Derive the `ModelRow` trait for a struct with named fields.
///
/// One column per field, defaulting as `ColumnSpec::new` does (label = the
/// field name, `width = Auto`, neither sortable nor resizable); a
/// `#[column(sortable, resizable, label = "..", width = Auto | Fixed(px) |
/// Flex(weight))]` field attribute overrides any of them. Rejects
/// non-struct / tuple-struct / unit-struct inputs and malformed `#[column]`
/// attributes with a `compile_error!`.
#[proc_macro_derive(ModelRow, attributes(column))]
pub fn derive_row(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Build the emitted token stream, or a `syn::Error` (which becomes a
/// `compile_error!`) for an unsupported input shape (DD-F).
fn expand(input: DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let struct_ident = &input.ident;
    let vis = &input.vis;

    // The path to `openapp-model`, resolved so the emitted `impl` compiles both
    // from a DIRECT dependent (`::openapp_model`) and from an UMBRELLA-ONLY one
    // (`::openapp::__macro_support::openapp_model`) — audit 2026-09 A5-09.
    let model = openapp_model_path();

    // DD-F — only a struct with NAMED fields has column labels. An enum, a
    // union, a tuple-struct, or a unit struct is rejected with a clear error at
    // the input's own span (so the diagnostic points at the offending item).
    let named = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(named) => &named.named,
            Fields::Unnamed(_) | Fields::Unit => {
                return Err(syn::Error::new_spanned(
                    struct_ident,
                    "#[derive(ModelRow)] requires a struct with named fields",
                ));
            }
        },
        Data::Enum(_) | Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                struct_ident,
                "#[derive(ModelRow)] requires a struct with named fields",
            ));
        }
    };

    // The fieldwise column-id enum is named `{StructName}Column` (DD-A).
    let column_enum = format_ident!("{}Column", struct_ident);

    // Per field: the field ident, its PascalCased enum variant, and its name as
    // a string literal (the `ColumnSpec::label`, DD-C).
    //
    // BOTH the label and the variant derive from ONE normalization of the ident
    // (`normalize`): a single `unraw()` at the root, so the two sites cannot
    // drift. A raw-identifier field (`r#type`) therefore renders its label as the
    // field NAME (`type`), never its escaped spelling (`r#type`).
    let mut variants = Vec::new();
    let mut field_idents = Vec::new();
    let mut labels = Vec::new();
    let mut options = Vec::new();
    // Detect POST-normalization collisions: two legal-but-distinct field names
    // (`hidden` and `_hidden`) can normalize to the same variant (`Hidden`).
    // Emitting the enum anyway yields a raw `E0428` + `E0004` cascade anchored on
    // the derive attribute and naming a variant the user never wrote; instead we
    // reject the SECOND colliding field at its own span with a targeted error.
    let mut seen_variants: HashMap<String, String> = HashMap::new();
    for field in named {
        let ident = field
            .ident
            .clone()
            .expect("Fields::Named always carries an ident");
        let (label, variant) = normalize(&ident);
        let variant_name = variant.to_string();
        if let Some(first_label) = seen_variants.get(&variant_name) {
            return Err(syn::Error::new_spanned(
                &ident,
                format!(
                    "`#[derive(ModelRow)]` field names `{first_label}` and `{label}` \
                     both normalize to the column-id variant `{variant_name}`; \
                     rename one of them"
                ),
            ));
        }
        seen_variants.insert(variant_name, label.clone());
        options.push(ColumnOptions::parse(&field.attrs)?);
        labels.push(label);
        variants.push(variant);
        field_idents.push(ident);
    }

    // Generics: a derived row may itself be generic (`struct Pair<T> { ... }`);
    // thread its generics through the `impl` and the enum so the emission is not
    // limited to concrete structs. The enum carries no field types, so it gets
    // no generics — only the `impl ModelRow for` does.
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let column_spec_arms = variants.iter().zip(labels.iter()).zip(options.iter()).map(
        |((variant, field_label), options)| {
            let label = options.label.clone().unwrap_or_else(|| field_label.clone());
            let width = match options.width {
                Width::Auto => quote!(#model::ColumnWidth::Auto),
                Width::Fixed(px) => {
                    let px = proc_macro2::Literal::f32_suffixed(px);
                    quote!(#model::ColumnWidth::Fixed(#px))
                }
                Width::Flex(weight) => {
                    let weight = proc_macro2::Literal::u16_suffixed(weight);
                    quote!(#model::ColumnWidth::Flex(#weight))
                }
            };
            let sortable = options.sortable.then(|| quote!(.with_sortable(true)));
            let resizable = options.resizable.then(|| quote!(.with_resizable(true)));
            quote! {
                #model::ColumnSpec::new(
                    #column_enum::#variant,
                    ::std::string::String::from(#label),
                    #width,
                )
                #sortable
                #resizable
            }
        },
    );

    let cell_arms = variants
        .iter()
        .zip(field_idents.iter())
        .map(|(variant, ident)| {
            // `CellValue::from(self.field.clone())` — the typed conversion. A field
            // type with no `From<…> for CellValue` makes THIS line a compile error
            // (DD-B / W-21.2): the explicit per-type `From` set has no blanket impl,
            // so an unsupported type is structurally rejected, not stringly-coerced.
            quote! {
                #column_enum::#variant => ::core::option::Option::Some(
                    #model::CellValue::from(::core::clone::Clone::clone(&self.#ident))
                ),
            }
        });

    Ok(quote! {
        // The fieldwise column-id enum (DD-A). `pub` (well, the struct's own
        // visibility) so cell-template `match` arms can name it. Derives the
        // full `Copy + Eq + Hash` bound the `ModelRow::ColumnId` / `TableModel::
        // ColumnId` associated type requires, plus `Debug` for diagnostics.
        #[derive(::core::marker::Copy, ::core::clone::Clone, ::core::cmp::Eq, ::core::cmp::PartialEq, ::core::hash::Hash, ::core::fmt::Debug)]
        #vis enum #column_enum {
            #( #variants ),*
        }

        impl #impl_generics #model::ModelRow for #struct_ident #ty_generics #where_clause {
            type ColumnId = #column_enum;
            type Cell = #model::CellValue;

            fn columns() -> ::std::vec::Vec<#model::ColumnSpec<Self::ColumnId>> {
                ::std::vec![ #( #column_spec_arms ),* ]
            }

            fn cell(&self, col: Self::ColumnId) -> ::core::option::Option<Self::Cell> {
                match col {
                    #( #cell_arms )*
                }
            }
        }
    })
}

/// How a `#[column(width = ..)]` column sizes itself.
#[derive(Clone, Copy)]
enum Width {
    Auto,
    Fixed(f32),
    Flex(u16),
}

/// One field's `#[column(..)]` options; the defaults are `ColumnSpec::new`'s.
struct ColumnOptions {
    sortable: bool,
    resizable: bool,
    label: Option<String>,
    width: Width,
}

const COLUMN_KEYS: &str = "expected `sortable`, `resizable`, `label` or `width`";

impl ColumnOptions {
    /// Read every `#[column(..)]` attribute of a field. An unknown key, a key
    /// given twice or a malformed value is an error at its own tokens.
    fn parse(attrs: &[syn::Attribute]) -> syn::Result<Self> {
        let mut options = ColumnOptions {
            sortable: false,
            resizable: false,
            label: None,
            width: Width::Auto,
        };
        let mut seen: Vec<String> = Vec::new();
        for attr in attrs.iter().filter(|a| a.path().is_ident("column")) {
            attr.parse_nested_meta(|meta| {
                let Some(key) = meta.path.get_ident().map(Ident::to_string) else {
                    return Err(meta.error(format!("unknown `#[column]` key; {COLUMN_KEYS}")));
                };
                if !["sortable", "resizable", "label", "width"].contains(&key.as_str()) {
                    return Err(
                        meta.error(format!("unknown `#[column]` key `{key}`; {COLUMN_KEYS}"))
                    );
                }
                if seen.contains(&key) {
                    return Err(meta.error(format!("`#[column]` key `{key}` given twice")));
                }
                seen.push(key.clone());
                match key.as_str() {
                    "sortable" => options.sortable = flag(&meta)?,
                    "resizable" => options.resizable = flag(&meta)?,
                    "label" => {
                        let label: syn::LitStr = meta.value()?.parse()?;
                        options.label = Some(label.value());
                    }
                    _ => options.width = width(meta.value()?.parse()?)?,
                }
                Ok(())
            })?;
        }
        Ok(options)
    }
}

/// A boolean key: bare (`sortable`) is `true`, or `sortable = <bool>`.
fn flag(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<bool> {
    if meta.input.peek(syn::Token![=]) {
        let value: syn::LitBool = meta.value()?.parse()?;
        Ok(value.value)
    } else {
        Ok(true)
    }
}

/// `Auto`, `Fixed(<finite, non-negative px>)` or `Flex(<u16 weight>)`.
fn width(expr: syn::Expr) -> syn::Result<Width> {
    const EXPECTED: &str =
        "expected `width = Auto`, `width = Fixed(<px>)` or `width = Flex(<weight>)`";
    match &expr {
        syn::Expr::Path(path) if path.path.is_ident("Auto") => Ok(Width::Auto),
        syn::Expr::Call(call) if call.args.len() == 1 => {
            let syn::Expr::Path(func) = &*call.func else {
                return Err(syn::Error::new_spanned(&expr, EXPECTED));
            };
            let syn::Expr::Lit(syn::ExprLit { lit, .. }) = &call.args[0] else {
                return Err(syn::Error::new_spanned(&call.args[0], EXPECTED));
            };
            if func.path.is_ident("Fixed") {
                let px: f32 = match lit {
                    syn::Lit::Float(f) => f.base10_parse()?,
                    syn::Lit::Int(i) => i.base10_parse()?,
                    _ => return Err(syn::Error::new_spanned(lit, EXPECTED)),
                };
                if !px.is_finite() || px < 0.0 {
                    return Err(syn::Error::new_spanned(
                        lit,
                        "a `Fixed` column width must be a finite, non-negative pixel count",
                    ));
                }
                Ok(Width::Fixed(px))
            } else if func.path.is_ident("Flex") {
                match lit {
                    syn::Lit::Int(i) => Ok(Width::Flex(i.base10_parse()?)),
                    _ => Err(syn::Error::new_spanned(lit, EXPECTED)),
                }
            } else {
                Err(syn::Error::new_spanned(&expr, EXPECTED))
            }
        }
        _ => Err(syn::Error::new_spanned(&expr, EXPECTED)),
    }
}

/// Resolve a `::`-rooted path to the `openapp-model` crate that compiles whether
/// the consuming crate depends on `openapp-model` DIRECTLY or only through the
/// `openapp` umbrella.
///
/// A leading `::openapp_model` resolves only against the extern prelude (the
/// consuming crate's direct dependencies), so an umbrella-only crate — whose
/// sole dependency is `openapp` — cannot resolve it. `proc-macro-crate` inspects
/// the CONSUMING crate's manifest: a direct dependent yields the bare crate path
/// (unchanged behavior, honoring a rename), and any other crate falls back to the
/// umbrella's `__macro_support` re-export.
fn openapp_model_path() -> proc_macro2::TokenStream {
    match crate_name("openapp-model") {
        Ok(FoundCrate::Itself) => {
            let id = Ident::new("openapp_model", Span::call_site());
            quote!(::#id)
        }
        Ok(FoundCrate::Name(name)) => {
            let id = Ident::new(&name.replace('-', "_"), Span::call_site());
            quote!(::#id)
        }
        // Not a direct dependency — reach it through the umbrella's hidden
        // macro-support module.
        Err(_) => umbrella_macro_support("openapp_model"),
    }
}

/// The `openapp::__macro_support::<sub>` fallback path, resolving `openapp` itself
/// via `proc-macro-crate` (so an umbrella rename is honored).
fn umbrella_macro_support(sub: &str) -> proc_macro2::TokenStream {
    let sub = Ident::new(sub, Span::call_site());
    match crate_name("openapp") {
        Ok(FoundCrate::Name(name)) => {
            let u = Ident::new(&name.replace('-', "_"), Span::call_site());
            quote!(::#u::__macro_support::#sub)
        }
        Ok(FoundCrate::Itself) => quote!(crate::__macro_support::#sub),
        // Last resort: neither `openapp-model` nor `openapp` is a named
        // dependency. Emit the conventional umbrella path; the resulting
        // resolution error names `openapp`, which is the actionable fix.
        Err(_) => quote!(::openapp::__macro_support::#sub),
    }
}

/// The single normalization of a field ident used by BOTH emitted sites.
///
/// Returns `(label, variant)`: the `ColumnSpec::label` string and the
/// PascalCase enum-variant ident, both derived from ONE `unraw()` of the ident
/// so they can never disagree. A raw identifier (`r#type`) yields label `type`
/// and variant `Type` — the field's NAME, never its escaped spelling.
fn normalize(field: &Ident) -> (String, Ident) {
    // `unraw()` strips a leading `r#` ONCE, at the root; both outputs flow from
    // the same unescaped name.
    let name = field.unraw().to_string();
    let variant = pascal_variant(&name);
    (name, variant)
}

/// Map an already-unraw'd snake_case field name to its PascalCase enum-variant
/// ident.
///
/// `name -> Name`, `last_seen -> LastSeen`, `age -> Age`. Splits on `_`,
/// uppercases each segment's first char, drops the underscores. Callers pass the
/// unescaped name (see [`normalize`]).
fn pascal_variant(name: &str) -> Ident {
    let mut out = String::with_capacity(name.len());
    for segment in name.split('_') {
        let mut chars = segment.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    // An all-underscore field name (degenerate) would yield an empty variant;
    // fall back to a stable placeholder so emission never produces invalid Rust.
    if out.is_empty() {
        out.push_str("Field");
    }
    format_ident!("{}", out)
}
