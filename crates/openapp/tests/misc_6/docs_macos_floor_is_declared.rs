//! The macOS floor is a property an app built against `openapp` can see, not
//! only a line in this repository's `.cargo/config.toml`.
//!
//! The repository builds everything with `MACOSX_DEPLOYMENT_TARGET = "14.0"`,
//! but an app outside the repository builds with rustc's default (11.0) and
//! nothing told it about the floor. Pinned:
//!
//! - the umbrella crate doc states the macOS 14 floor and how an app declares
//!   it (`MACOSX_DEPLOYMENT_TARGET`);
//! - the service install every `WidgetApp` runs checks the running macOS
//!   version against that floor at startup.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn source(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn the_umbrella_crate_doc_states_the_macos_floor() {
    // The crate doc is the file's inner `#![doc = ".."]` attributes (what the
    // `//!` lines parse to).
    let lib = syn::parse_file(&source("src/lib.rs")).expect("the umbrella lib.rs parses");
    let crate_doc: String = lib
        .attrs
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
        .join("\n");
    assert!(
        crate_doc.contains("macOS 14"),
        "the crate doc does not state the macOS 14 floor"
    );
    assert!(
        crate_doc.contains("MACOSX_DEPLOYMENT_TARGET"),
        "the crate doc does not say how an app declares the floor for its own build"
    );
}

#[test]
fn the_service_install_checks_the_running_macos_version() {
    let src = source("../openapp-platform-services/src/platform_defaults.rs");
    let body = &src[src
        .find("pub fn install_platform_defaults()")
        .expect("install fn")..];
    let body = &body[..body.find("\n}\n").expect("fn end")];
    assert!(
        body.contains("os_floor::check_running_host()"),
        "install_platform_defaults does not check the running host against the floor:\n{body}"
    );
}
