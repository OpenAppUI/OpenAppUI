//! Build script: points `tr!` at this crate's own catalog (`i18n/`), always.
//!
//! The value is pinned unconditionally and never read from the build
//! environment, so an app-wide `OPENAPP_I18N_DIR` reaches only the app's own
//! crates and never redirects this crate's calls.
fn main() {
    println!("cargo:rerun-if-changed=i18n");
    println!("cargo:rerun-if-changed=build.rs");
    let root = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    println!(
        "cargo:rustc-env=OPENAPP_I18N_DIR={}",
        root.join("i18n").display()
    );
}
