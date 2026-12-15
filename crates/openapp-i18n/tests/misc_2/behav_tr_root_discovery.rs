//! Where `tr!` looks for its catalogs when no `OPENAPP_I18N_DIR` is set.
//!
//! The macro's root discovery lives in `openapp-i18n-macros/src/root.rs`, plain
//! `std` code; this module includes that same file and drives it over real
//! directory trees, so the witness exercises the code the macro runs.
//!
//! The contract:
//! - an app crate that keeps `i18n/` beside its own `Cargo.toml` finds it, even
//!   inside a workspace and without a build script;
//! - otherwise the root is `<workspace>/i18n/`, where the workspace is the
//!   nearest manifest that really has a `[workspace]` table (a comment or a
//!   string that mentions `[workspace]` does not make one);
//! - when neither exists, the error names both paths it tried and the
//!   `OPENAPP_I18N_DIR` override.

#[path = "../../../openapp-i18n-macros/src/root.rs"]
mod root;

use std::fs;
use std::path::Path;

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("fixture file has a parent")).expect("mkdir");
    fs::write(path, text).expect("write fixture file");
}

fn catalog(dir: &Path) {
    write(&dir.join("en-US/app.ftl"), "greeting = Hello\n");
}

const MEMBER: &str = "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

#[test]
fn a_member_crate_finds_the_catalog_beside_its_own_manifest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let ws = tmp.path();
    write(
        &ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"app\"]\nresolver = \"2\"\n",
    );
    write(&ws.join("app/Cargo.toml"), MEMBER);
    catalog(&ws.join("app/i18n"));

    let found = root::discover(&ws.join("app"), None);
    assert_eq!(
        found,
        Ok(ws.join("app/i18n")),
        "a member crate with its own i18n/ (and no build script) must resolve it"
    );
}

#[test]
fn a_comment_naming_workspace_does_not_make_a_workspace_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let ws = tmp.path();
    write(
        &ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"app\"]\nresolver = \"2\"\n",
    );
    catalog(&ws.join("i18n"));
    write(
        &ws.join("app/Cargo.toml"),
        &format!(
            "# This crate is a member; the [workspace] table lives in the parent.\n{MEMBER}\
             description = \"reads [workspace] settings\"\n"
        ),
    );

    let found = root::discover(&ws.join("app"), None);
    assert_eq!(
        found,
        Ok(ws.join("i18n")),
        "only a parsed `workspace` table marks the workspace root"
    );
}

#[test]
fn the_not_found_error_names_both_paths_and_the_override() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let ws = tmp.path();
    write(
        &ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"app\"]\nresolver = \"2\"\n",
    );
    write(&ws.join("app/Cargo.toml"), MEMBER);

    let err = root::discover(&ws.join("app"), None).expect_err("no catalog anywhere");
    let crate_local = ws.join("app").join("i18n").display().to_string();
    let workspace = ws.join("i18n").display().to_string();
    let mut missing = Vec::new();
    for needle in [crate_local.as_str(), workspace.as_str(), "OPENAPP_I18N_DIR"] {
        if !err.contains(needle) {
            missing.push(needle.to_owned());
        }
    }
    assert!(
        missing.is_empty(),
        "the not-found error must name {missing:?}; it reads: {err}"
    );
}
