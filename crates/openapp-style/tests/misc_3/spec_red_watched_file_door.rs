//! Tier 1b — `watched_file`: the generic hot-reload producer for app data.
//!
//! `watched_font` / `watched_image` are two fixed decoders over one watch
//! pipeline; an app's own file (config, JSON, a palette) needs the same
//! pipeline with its own parser. RED until `openapp_style::watched_file`
//! exists with the producers' return shape and is re-exported at the crate
//! root next to them. Greens with the behavioural witness
//! `seam_hot_reload_watched_file`.

#![forbid(unsafe_code)]

fn source(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    // The one source view (`openapp_test_source::walk`): a doc mention never satisfies the door.
    openapp_test_source::walk::lex(&text)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn watched_file_is_a_public_producer_with_the_asset_return_shape() {
    let module = normalize(&source("src/hot_reload.rs"));
    let start = module
        .find("pub fn watched_file<")
        .expect("`pub fn watched_file<…>` must exist in src/hot_reload.rs");
    let header = &module[start..start + module[start..].find('{').expect("fn body")];
    assert!(
        header.contains("path: P") && header.contains("parse: F"),
        "watched_file takes the path and the caller's parser; header: {header}"
    );
    assert!(
        header.contains("-> Result<ReadSignal<T>, AssetError>"),
        "watched_file returns the producers' shape (a read-only signal or an AssetError); header: {header}"
    );
    let lib = normalize(&source("src/lib.rs"));
    assert!(
        lib.contains("watched_file, watched_font, watched_image"),
        "watched_file is re-exported at the crate root beside watched_font / watched_image"
    );
}
