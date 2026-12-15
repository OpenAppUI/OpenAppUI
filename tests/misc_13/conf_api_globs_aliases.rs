//! The umbrella names every export explicitly (card `api-globs-aliases`).
//!
//! `openapp` is the ONE semver boundary, and the export policy is that every
//! public item has exactly one documented umbrella path. Two re-export shapes
//! defeat that policy by construction, and both have reached the umbrella:
//!
//! 1. **A glob.** `pub use openapp_i18n::*;` (and the two narrow
//!    `pub use openapp_i18n::format::date::*;` / `pub use openapp_i18n::bidi::*;`
//!    inside `pub mod date` / `pub mod bidi`) republished whatever the
//!    sub-crate root happened to make `pub` — eight internal modules
//!    (`openapp::translator`, `openapp::locale_service`, …), the i18n error
//!    alias as a root `openapp::Result`, a crate-internal `ArgValue`, and a
//!    second path to `install_translator` — with no list anyone curated.
//! 2. **A crate alias.** `pub use openapp_net as net;` /
//!    `pub use openapp_icons as icons;` made the WHOLE sub-crate root an
//!    umbrella namespace, so a __test-support helper, a feature-gated reference
//!    client or an SSRF guard became `openapp::net::…` the moment the sub-crate
//!    made it `pub`.
//!
//! The replacement is an explicit, curated list in every case (`pub use
//! openapp_i18n::{tr, Locale, …};`, `pub mod net { pub use openapp_net::{…}; }`),
//! and this arm keeps it so, read from the committed source with `syn` (no build
//! in a test; doc comments and doctests are attributes to the parser, so prose
//! quoting a glob can never false-match):
//!
//! - a `pub use` whose tree ends in `*`, at ANY module depth of
//!   `crates/openapp/src/lib.rs`, is a finding;
//! - a `pub use <crate> as <name>;` (a single-segment source path renamed) is a
//!   finding anywhere;
//! - a bare `pub use <workspace crate>;` (an `openapp_*` crate root under its
//!   own name — the alias shape minus the rename) is a finding except inside a
//!   `#[doc(hidden)]` module — the `__macro_support` shape the `tr!` /
//!   `#[derive(ModelRow)]` proc-macros expand through
//!   (`::openapp::__macro_support::openapp_i18n::translate`) is macro plumbing
//!   with no documented path, not an app-facing namespace. A glob in a hidden
//!   module is still a finding (hidden or not, a glob is uncurated). A bare
//!   FOREIGN crate re-export (`pub use serde;` under `net-json`, the codec the
//!   `net_json` bounds are written in) is a dependency decision, not a
//!   sub-crate namespace: the foreign-crates arm beside this one owns it.
//!
//! There is no allow-list: a finding names the statement and its module, and
//! the fix is to write the list out. The discriminator test pins each
//! classifier on a synthetic offender AND a synthetic non-offender (a curated
//! `pub mod ns { pub use leaf::{A, B}; }`, a `pub use leaf::Item as Renamed;`
//! item rename — the api-compat-residue arm's business, not this one's — and a
//! private `use leaf::*;`), so a drift in the walk is itself RED.
//!
//! RED at authoring (watched before the lists were written): three globs
//! (`openapp_i18n::*`, `openapp_i18n::format::date::*` in `date`,
//! `openapp_i18n::bidi::*` in `bidi`) and two crate aliases (`openapp_net as
//! net`, `openapp_icons as icons`).

use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// `true` iff `attrs` carries `#[doc(hidden)]`.
fn is_doc_hidden(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| match &a.meta {
        syn::Meta::List(l) => l.path.is_ident("doc") && l.tokens.to_string() == "hidden",
        _ => false,
    })
}

/// Walk one `pub use` tree. `prefix` is the path walked so far (empty at the
/// statement start, so a `Name` / `Rename` leaf with an empty prefix is a bare
/// crate).
fn walk_tree(
    tree: &syn::UseTree,
    prefix: &mut Vec<String>,
    module: &str,
    hidden: bool,
    out: &mut Vec<String>,
) {
    match tree {
        syn::UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            walk_tree(&p.tree, prefix, module, hidden, out);
            prefix.pop();
        }
        syn::UseTree::Glob(_) => {
            out.push(format!(
                "{module}: glob `pub use {}::*;`",
                prefix.join("::")
            ));
        }
        syn::UseTree::Name(n)
            if prefix.is_empty() && !hidden && n.ident.to_string().starts_with("openapp_") =>
        {
            out.push(format!("{module}: crate re-export `pub use {};`", n.ident));
        }
        syn::UseTree::Rename(r) if prefix.is_empty() => {
            out.push(format!(
                "{module}: crate alias `pub use {} as {};`",
                r.ident, r.rename
            ));
        }
        syn::UseTree::Group(g) => {
            for item in &g.items {
                walk_tree(item, prefix, module, hidden, out);
            }
        }
        syn::UseTree::Name(_) | syn::UseTree::Rename(_) => {}
    }
}

/// Every glob / crate-alias / bare-crate `pub use` under `items`, recursing into
/// inline modules. `count` tallies the public `use` statements seen (the
/// non-vacuity witness for the real umbrella).
fn scan(items: &[syn::Item], module: &str, hidden: bool, out: &mut Vec<String>, count: &mut usize) {
    for item in items {
        match item {
            syn::Item::Use(u) if matches!(u.vis, syn::Visibility::Public(_)) => {
                *count += 1;
                walk_tree(&u.tree, &mut Vec::new(), module, hidden, out);
            }
            syn::Item::Mod(m) => {
                if let Some((_, content)) = &m.content {
                    let child = format!("{module}::{}", m.ident);
                    scan(
                        content,
                        &child,
                        hidden || is_doc_hidden(&m.attrs),
                        out,
                        count,
                    );
                }
            }
            _ => {}
        }
    }
}

/// Findings for one source file's text; `(findings, public use count)`.
fn findings(src: &str) -> (Vec<String>, usize) {
    let file = syn::parse_file(src).expect("source parses");
    let mut out = Vec::new();
    let mut count = 0;
    scan(&file.items, "crate", false, &mut out, &mut count);
    out.sort();
    (out, count)
}

#[test]
fn the_umbrella_has_no_glob_and_no_crate_alias() {
    let path = workspace_root().join("crates/openapp/src/lib.rs");
    let src = std::fs::read_to_string(&path).expect("read crates/openapp/src/lib.rs");
    let (found, count) = findings(&src);
    assert!(
        count > 100,
        "non-vacuity: only {count} public `use` statements parsed from the umbrella"
    );
    assert!(
        found.is_empty(),
        "{} uncurated re-exports in crates/openapp/src/lib.rs (write the list out):\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn control_globs_and_crate_aliases_are_findings_curated_lists_and_hidden_plumbing_are_not() {
    let src = r#"
        pub use leaf::*;
        pub use leaf as alias;
        pub use openapp_leaf;
        pub use serde;
        pub use leaf::Item as Renamed;
        pub use leaf::{A, B};
        pub(crate) use leaf::*;
        use leaf::*;
        pub mod ns { pub use leaf::{A, B}; pub use leaf::sub::C; }
        pub mod inner { pub use leaf::sub::*; pub use other as nested_alias; }
        pub mod grouped { pub use leaf::{a::*, B}; }
        #[doc(hidden)]
        pub mod __plumbing { pub use openapp_leaf; pub use other::*; }
        pub fn body() { use leaf::*; }
    "#;
    let (found, count) = findings(src);
    assert_eq!(
        count, 13,
        "public `use` statements counted (bodies and private uses excluded)"
    );
    assert_eq!(
        found,
        [
            "crate: crate alias `pub use leaf as alias;`",
            "crate: crate re-export `pub use openapp_leaf;`",
            "crate: glob `pub use leaf::*;`",
            "crate::__plumbing: glob `pub use other::*;`",
            "crate::grouped: glob `pub use leaf::a::*;`",
            "crate::inner: crate alias `pub use other as nested_alias;`",
            "crate::inner: glob `pub use leaf::sub::*;`",
        ]
    );
}
