//! Build script: points `tr!` at this crate's own catalog.
//!
//! `tr!` checks every call's key and arguments against the `en-US` catalog
//! while the crate compiles. This crate's catalog is `i18n/` beside its
//! manifest; the script prints `cargo:rustc-env=OPENAPP_I18N_DIR=<that dir>`,
//! which sets the variable for this crate's compiles alone.
//!
//! The value is pinned unconditionally and never read from the build
//! environment: an app that sets `OPENAPP_I18N_DIR` for its whole build (shell
//! or `.cargo/config.toml` `[env]`) must not redirect this crate's calls to the
//! app's catalog. The runtime lookup is separate: the installed translator
//! reads the same files through the bundled catalogs.

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=i18n");
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is always set by cargo");
    let i18n_dir = Path::new(&manifest_dir).join("i18n");
    println!("cargo:rustc-env=OPENAPP_I18N_DIR={}", i18n_dir.display());
}
