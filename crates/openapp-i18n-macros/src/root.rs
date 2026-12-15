//! Where `tr!` finds its catalogs: the i18n root discovery.
//!
//! Plain `std` over paths and strings (no `proc_macro` types), so the
//! discovery runs the same in the macro and in a test that includes this file.

use std::path::{Path, PathBuf};

/// The i18n root for a crate whose manifest lives in `manifest_dir`.
///
/// `override_dir` is the value of `OPENAPP_I18N_DIR` (an empty value counts as
/// unset). Without it the root is `<manifest_dir>/i18n/` when that directory
/// exists, else `<workspace>/i18n/`, where the workspace is the nearest
/// manifest at or above `manifest_dir` whose parsed TOML has a `workspace`
/// table. The error text is the macro's diagnostic and names every path tried.
pub(crate) fn discover(manifest_dir: &Path, override_dir: Option<&str>) -> Result<PathBuf, String> {
    if let Some(dir) = override_dir.filter(|d| !d.is_empty()) {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Ok(p);
        }
        return Err(format!(
            "i18n root not found at {} (OPENAPP_I18N_DIR is set but does not point at a \
             directory)",
            p.display()
        ));
    }

    let crate_local = manifest_dir.join("i18n");
    if crate_local.is_dir() {
        return Ok(crate_local);
    }
    let workspace = find_workspace_root(manifest_dir)
        .map(|ws| ws.join("i18n"))
        .filter(|candidate| *candidate != crate_local);
    if let Some(candidate) = &workspace {
        if candidate.is_dir() {
            return Ok(candidate.clone());
        }
    }
    let tried = std::iter::once(&crate_local)
        .chain(&workspace)
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(" or ");
    Err(format!(
        "i18n root not found at {tried} — create an i18n/ directory beside the crate's \
         Cargo.toml, or point OPENAPP_I18N_DIR at the catalog directory from the crate's \
         build script (`cargo:rustc-env=OPENAPP_I18N_DIR=…`)"
    ))
}

/// Walk parents of `start` to the nearest `Cargo.toml` whose parsed TOML has a
/// `workspace` table. A comment or a string that mentions `[workspace]` does
/// not count; a manifest that does not parse is not a workspace root.
fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    start.ancestors().find_map(|dir| {
        let text = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
        let table = text.parse::<toml::Table>().ok()?;
        table
            .get("workspace")
            .is_some_and(toml::Value::is_table)
            .then(|| dir.to_path_buf())
    })
}
