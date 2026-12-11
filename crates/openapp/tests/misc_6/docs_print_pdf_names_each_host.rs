//! The print rustdoc says what each launch host does.
//!
//! `print_pdf` prints through `NSPrintOperation` on macOS and through the
//! desktop print portal / CUPS on Linux; on Windows it uses the system print
//! dialog, PDF decoder and GDI spooler.
//! The umbrella rustdoc used to say only macOS prints ("the honest no-op
//! fallback on every other target"), the variant and fallback docs said
//! "every non-macOS target", and the umbrella doc named an internal product and
//! an internal decisions file. Pinned: the published docs name each host's
//! behaviour and no internal names.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn source(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The rustdoc text of `attrs` (each `#[doc = ".."]`, which is what a `///`
/// line parses to), one line per attribute.
fn doc_text(attrs: &[syn::Attribute]) -> String {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("doc"))
        .filter_map(|attr| match &attr.meta {
            syn::Meta::NameValue(nv) => match &nv.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(text),
                    ..
                }) => Some(text.value()),
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parsed(src: &str) -> syn::File {
    syn::parse_file(src).expect("the source parses")
}

/// The rustdoc of the top-level fn `name`.
fn fn_doc(file: &syn::File, name: &str) -> String {
    file.items
        .iter()
        .find_map(|item| match item {
            syn::Item::Fn(f) if f.sig.ident == name => Some(doc_text(&f.attrs)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("fn `{name}` not found"))
}

/// The rustdoc of the top-level struct `name`.
fn struct_doc(file: &syn::File, name: &str) -> String {
    file.items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(s) if s.ident == name => Some(doc_text(&s.attrs)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("struct `{name}` not found"))
}

/// The rustdoc of variant `variant` of the top-level enum `name`.
fn variant_doc(file: &syn::File, name: &str, variant: &str) -> String {
    file.items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(e) if e.ident == name => e
                .variants
                .iter()
                .find(|v| v.ident == variant)
                .map(|v| doc_text(&v.attrs)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("variant `{name}::{variant}` not found"))
}

#[test]
fn print_docs_name_each_hosts_behaviour() {
    let umbrella = parsed(&source("src/lib.rs"));
    let print = parsed(&source("../openapp-platform-services/src/print.rs"));
    let docs = [
        ("openapp::print_pdf", fn_doc(&umbrella, "print_pdf")),
        (
            "PrintFailure::Unsupported",
            variant_doc(&print, "PrintFailure", "Unsupported"),
        ),
        ("NoopPrintService", struct_doc(&print, "NoopPrintService")),
    ];
    let mut findings = Vec::new();
    for (item, doc) in &docs {
        for stale in [
            "every other target",
            "non-macOS",
            "CoWriterOA",
            "DECISIONS.md",
        ] {
            if doc.contains(stale) {
                findings.push(format!("{item} rustdoc still says `{stale}`"));
            }
        }
    }
    let fn_doc = &docs[0].1;
    for host in ["macOS", "Linux", "Windows"] {
        if !fn_doc.contains(host) {
            findings.push(format!(
                "openapp::print_pdf rustdoc does not say what {host} does"
            ));
        }
    }
    if !fn_doc.contains("is_available") {
        findings.push("openapp::print_pdf rustdoc does not point at is_available()".into());
    }
    assert!(findings.is_empty(), "{findings:#?}");
}
