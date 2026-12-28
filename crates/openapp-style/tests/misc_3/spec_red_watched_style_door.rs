//! Hot-reloaded `Styleable` — `watched_style`: a style file whose slots feed
//! a widget's `Styleable` slots, live.
//!
//! RED until `openapp_style::watched_style(path) -> Result<WatchedStyle,
//! AssetError>` exists, `WatchedStyle::apply` writes a widget's slots through
//! the one write path, and both reach apps through the crate root and the
//! umbrella. Greens with the behavioural witness `seam_hot_reload_watched_style`.

#![forbid(unsafe_code)]

fn source(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let code = openapp_test_source::walk::lex(&text)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned();
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn watched_style_is_a_public_producer_with_an_apply_bridge() {
    let module = source("src/hot_reload/style_sheet.rs");
    assert!(
        module.contains("pub fn watched_style<P: AsRef<Path>>(path: P) -> Result<WatchedStyle, AssetError>"),
        "`watched_style(path) -> Result<WatchedStyle, AssetError>` must exist in src/hot_reload/style_sheet.rs"
    );
    assert!(
        module.contains("pub fn apply<W: Styleable>(&self, mut widget: W) -> W"),
        "`WatchedStyle::apply` writes a widget's slots"
    );
    assert!(
        module.contains("write_style_slot("),
        "the bridge writes through the one write path (support checks included)"
    );
    let lib = source("src/lib.rs");
    assert!(
        reexports(&lib, "hot_reload", "watched_style")
            && reexports(&lib, "hot_reload", "WatchedStyle"),
        "re-exported at the crate root"
    );
    let umbrella = source("../openapp/src/lib.rs");
    assert!(
        reexports(&umbrella, "openapp_style", "watched_style")
            && reexports(&umbrella, "openapp_style", "WatchedStyle"),
        "re-exported by the umbrella"
    );
}

/// Whether `code` re-exports `name` from `path`: an item of a
/// `pub use path::{..}` list (in any order — rustfmt sorts them) or a
/// `pub use path::name;`.
fn reexports(code: &str, path: &str, name: &str) -> bool {
    let list = format!("pub use {path}::{{");
    code.contains(&format!("pub use {path}::{name};"))
        || code.match_indices(&list).any(|(at, _)| {
            let rest = &code[at + list.len()..];
            rest[..rest.find('}').unwrap_or(rest.len())]
                .split(',')
                .any(|item| item.trim() == name)
        })
}
