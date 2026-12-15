//! Compat residue never reaches the umbrella (card `api-compat-residue`).
//!
//! The `openapp` umbrella is the ONE semver boundary. Two shapes of
//! compatibility residue have reached it before and are the ones this arm
//! keeps out, each read from the committed source (no build in a test):
//!
//! 1. **A second name for one type.** A `pub type Alias = Target;` anywhere
//!    under `crates/*/src` where BOTH `Alias` and `Target` are re-exported at
//!    the umbrella root or prelude. A `#[cfg(..)]`-selected alias is a
//!    per-target
//!    selector (`PlatformUrlService`), not a second name, and is not counted.
//! 2. **A rename at the re-export site.** A root or prelude `pub use` that
//!    renames an ITEM with `as`. The public name belongs on
//!    the definition. The module form `pub use openapp_net as net;` (a bare
//!    crate renamed to a module, no `::`) is not a rename of an item — it is
//!    a crate alias, which `conf_api_globs_aliases.rs` beside this arm keeps
//!    off the umbrella since card api-globs-aliases (the house shape is now a
//!    curated `pub mod net { pub use openapp_net::{…}; }`); the classifier
//!    still separates the two so a reintroduced alias is reported once, there.
//!
//! The source carries no comments that mark a retired name: that practice
//! ended before the first public tag, so no arm reads them.
//!
//! Scope is the umbrella root (depth-0 statements of `crates/openapp/src/lib.rs`)
//! and its `pub mod prelude` block; other `pub mod` blocks are qualified
//! namespaces, not the root. There is no allow-list: a finding names the
//! offending line and the fix is to retire the residue, never to list it.
//! The discriminator tests below pin each classifier on a synthetic offender
//! and a synthetic non-offender, so a silent regex drift is itself RED.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Every `.rs` file under `crates/*/src`, sorted.
fn crate_sources(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in
            fs::read_dir(dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    let crates = root.join("crates");
    for entry in fs::read_dir(&crates).expect("crates/") {
        let src = entry.expect("dir entry").path().join("src");
        if src.is_dir() {
            walk(&src, &mut out);
        }
    }
    out.sort();
    out
}

/// Drop `//` line comments so a doc comment can never produce a statement.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Where a line of the umbrella sits: the crate root, the `prelude` block, or
/// another top-level block (`pub mod widget { .. }`, an `impl`, a fn body).
/// Top-level blocks open on a column-0 line ending in `{` and close on the
/// next column-0 `}` — the umbrella's committed layout.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scope {
    Root,
    Prelude,
    Other,
}

/// `(scope, one-line statement text)` for every `pub use` in `src`, with
/// comments stripped and multi-line statements joined.
fn pub_use_statements(src: &str) -> Vec<(Scope, String)> {
    let stripped = strip_line_comments(src);
    let lines: Vec<&str> = stripped.lines().collect();
    let mut out = Vec::new();
    let mut scope = Scope::Root;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if scope == Scope::Root {
            if trimmed.starts_with("pub use ") {
                let mut stmt = String::new();
                while i < lines.len() {
                    stmt.push_str(lines[i].trim());
                    stmt.push(' ');
                    if lines[i].contains(';') {
                        break;
                    }
                    i += 1;
                }
                out.push((
                    Scope::Root,
                    stmt.split_whitespace().collect::<Vec<_>>().join(" "),
                ));
            } else if !line.starts_with(' ') && trimmed.ends_with('{') {
                scope = if trimmed.starts_with("pub mod prelude") {
                    Scope::Prelude
                } else {
                    Scope::Other
                };
            }
        } else if line == "}" {
            scope = Scope::Root;
        } else if scope == Scope::Prelude && trimmed.starts_with("pub use ") {
            let mut stmt = String::new();
            while i < lines.len() {
                stmt.push_str(lines[i].trim());
                stmt.push(' ');
                if lines[i].contains(';') {
                    break;
                }
                i += 1;
            }
            out.push((
                Scope::Prelude,
                stmt.split_whitespace().collect::<Vec<_>>().join(" "),
            ));
        }
        i += 1;
    }
    out
}

/// The items of one `pub use` statement as `(source path, visible name)`.
fn use_items(stmt: &str) -> Vec<(String, String)> {
    let body = stmt
        .trim_start_matches("pub use ")
        .trim_end_matches(';')
        .trim();
    let (prefix, list) = match body.find('{') {
        Some(i) => (
            body[..i].trim().to_string(),
            body[i + 1..body.rfind('}').unwrap_or(body.len())].to_string(),
        ),
        None => (String::new(), body.to_string()),
    };
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|item| {
            let (src, name) = match item.split_once(" as ") {
                Some((s, n)) => (s.trim().to_string(), n.trim().to_string()),
                None => (
                    item.to_string(),
                    item.rsplit("::").next().unwrap_or(item).to_string(),
                ),
            };
            (format!("{prefix}{src}"), name)
        })
        .collect()
}

/// Shape 2 — an item renamed at the re-export site. `None` when the statement
/// is clean; the module form (`pub use crate_name as module;`, no `::`) is not
/// an item rename.
fn renamed_items(stmt: &str) -> Vec<String> {
    use_items(stmt)
        .into_iter()
        .filter(|(src, name)| {
            let last = src.rsplit("::").next().unwrap_or(src);
            last != name && (src.contains("::") || stmt.contains('{'))
        })
        .map(|(src, name)| format!("{src} as {name}"))
        .collect()
}

/// Every name the umbrella root or prelude makes visible.
fn umbrella_names(umbrella: &str) -> BTreeSet<String> {
    pub_use_statements(umbrella)
        .iter()
        .flat_map(|(_, stmt)| use_items(stmt))
        .map(|(_, name)| name)
        .collect()
}

/// Shape 1 — `pub type Alias = Target;` lines of `src` (comment-stripped) that
/// are NOT `#[cfg(..)]`-selected: `(alias, target last segment)`.
fn unconditional_type_aliases(src: &str) -> Vec<(String, String)> {
    let stripped = strip_line_comments(src);
    let lines: Vec<&str> = stripped.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("pub type ") else {
            continue;
        };
        let Some((lhs, rhs)) = rest.split_once('=') else {
            continue;
        };
        let alias = lhs
            .trim()
            .split('<')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let target = rhs.trim().trim_end_matches(';').trim();
        if !target
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == ':')
        {
            continue; // a fn pointer / dyn / tuple alias is a shape, not a second name
        }
        let target = target.rsplit("::").next().unwrap_or(target).to_string();
        let cfg_selected = (0..i)
            .rev()
            .map(|j| lines[j].trim())
            .take_while(|l| l.starts_with("#[") || l.is_empty())
            .any(|l| l.starts_with("#[cfg("));
        if !cfg_selected {
            out.push((alias, target));
        }
    }
    out
}

fn umbrella_src(root: &Path) -> String {
    read(&root.join("crates/openapp/src/lib.rs"))
}

#[test]
fn no_umbrella_re_export_renames_an_item() {
    let umbrella = umbrella_src(&workspace_root());
    let offenders: Vec<String> = pub_use_statements(&umbrella)
        .iter()
        .flat_map(|(scope, stmt)| {
            renamed_items(stmt)
                .into_iter()
                .map(move |item| format!("{scope:?}: `{item}` in `{stmt}`"))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "a root or prelude `pub use` renames an item with `as` — the public name \
         belongs on the definition (rename it there) or the re-export goes:\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn no_umbrella_type_alias_doubles_an_exported_name() {
    let root = workspace_root();
    let names = umbrella_names(&umbrella_src(&root));
    let mut offenders = Vec::new();
    for path in crate_sources(&root) {
        for (alias, target) in unconditional_type_aliases(&read(&path)) {
            if names.contains(&alias) && names.contains(&target) {
                offenders.push(format!(
                    "{}: `pub type {alias} = {target};` — both names reach the umbrella",
                    path.strip_prefix(&root).unwrap_or(&path).display()
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a `pub type` alias is a second umbrella name for one type — retire the \
         alias and migrate its callers:\n  {}",
        offenders.join("\n  ")
    );
}

// ── Discriminator controls: each classifier on a synthetic offender and a
// synthetic non-offender, so a drifted parser cannot pass by matching nothing.

#[test]
fn control_rename_classifier_separates_item_renames_from_module_form() {
    assert_eq!(
        renamed_items("pub use openapp_x::Foo as Bar;"),
        vec!["openapp_x::Foo as Bar".to_string()]
    );
    assert_eq!(
        renamed_items("pub use openapp_x::{a, Foo as Bar, Baz};"),
        vec!["openapp_x::Foo as Bar".to_string()]
    );
    assert!(
        renamed_items("pub use openapp_x as x;").is_empty(),
        "module form is the house precedent"
    );
    assert!(renamed_items("pub use openapp_x::{a, Foo, Baz};").is_empty());
}

#[test]
fn control_scope_walk_sees_root_and_prelude_but_not_qualified_modules() {
    let src = "\
pub use a::Root;
pub mod other {
    pub use a::Qualified;
}
pub mod prelude {
    pub use crate::{Root,
        Second};
}
fn body() {
    let x = { 1 };
}
";
    let stmts = pub_use_statements(src);
    assert_eq!(
        stmts,
        vec![
            (Scope::Root, "pub use a::Root;".to_string()),
            (Scope::Prelude, "pub use crate::{Root, Second};".to_string()),
        ]
    );
    let names = umbrella_names(src);
    assert!(names.contains("Root") && names.contains("Second") && !names.contains("Qualified"));
}

#[test]
fn control_alias_classifier_counts_unconditional_aliases_only() {
    let src = "\
/// Pre-rename name for [`Level`].
pub type Kind = Level;
#[cfg(target_os = \"linux\")]
pub type Platform = LinuxImpl;
pub type Factory = fn() -> Box<dyn Trait>;
pub(crate) type Shared = Rc<Cell>;
";
    assert_eq!(
        unconditional_type_aliases(src),
        vec![("Kind".to_string(), "Level".to_string())]
    );
}
