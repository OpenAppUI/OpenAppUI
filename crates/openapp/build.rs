//! Build script: points `tr!` at this crate's test catalog, always.
//!
//! `tr!` checks every call's key and arguments against the `en-US` catalog
//! while the crate compiles. This crate's own tests call `openapp::tr!` against
//! the committed catalog in `tests/fixtures/i18n`; the script prints
//! `cargo:rustc-env=OPENAPP_I18N_DIR=<that dir>`, which sets the variable for
//! this crate's compiles alone.
//!
//! The value is pinned unconditionally and never read from the build
//! environment: an app that sets `OPENAPP_I18N_DIR` for its whole build must not
//! redirect this crate's calls. The runtime lookup is separate: `tr!` expands to
//! `translate(key, &args)`, and the installed translator resolves it.

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=tests/fixtures/i18n");
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is always set by cargo");
    let fixtures = Path::new(&manifest_dir).join("tests/fixtures/i18n");
    println!("cargo:rustc-env=OPENAPP_I18N_DIR={}", fixtures.display());
}
