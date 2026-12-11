//! HARD-RED architecture-conformance guards for the
//! `arch-overview-scaffold#1` audit chunk — openapp-devtools findings.
//!
//! Pins a DOCUMENTED-BUT-MISSING Phase 4 DevTools deliverable against
//! docs/SCAFFOLD.md. COMPILES today and FAILS today; turns GREEN when the
//! feature is implemented.
//!
//! Mechanism note: the missing item is an ABSENT public subscriber
//! (`ChromeJsonFileSubscriber`), so a behavioral call cannot be written in
//! compiling code. This is a SOURCE-PRESENCE guard reading the crate source
//! for the spec'd public symbol declaration.

use std::fs;

/// SPEC-RED: openapp-devtools must ship the `ChromeJsonFile` subscriber —
/// ARCH (SCAFFOLD.md L204 'openapp-devtools ← DevTools window + 5 panes +
/// ChromeJsonFile/DevTools subscribers').
///
/// Finding arch-overview-scaffold:C16. The `DevToolsSubscriber` exists, but
/// the `ChromeJsonFile` subscriber is NOT present in devtools
/// (`chrome_fallback.rs` is an unrelated theme fallback); openapp-trace
/// lib.rs:40 confirms `ChromeJsonFileSubscriber` was deferred to the
/// `openapp-devtools` card. The scaffold line names BOTH the
/// `ChromeJsonFile` and `DevTools` subscribers as Phase 4 deliverables.
/// Greens when a public `ChromeJsonFileSubscriber` is declared/re-exported.
#[test]
fn devtools_ships_chrome_json_file_subscriber() {
    let src = read_crate_source();
    let has_decl = src.contains("pub struct ChromeJsonFileSubscriber")
        || pub_use_reexports(&src, "ChromeJsonFileSubscriber");
    assert!(
        has_decl,
        "SCAFFOLD.md L204 requires openapp-devtools to provide a \
         `ChromeJsonFile` subscriber (Chrome tracing JSON output) alongside \
         the `DevTools` subscriber, but no `pub` `ChromeJsonFileSubscriber` \
         declaration / re-export exists. Implement and export it to green \
         this guard."
    );
}

// ---- helpers ------------------------------------------------------------

fn read_crate_source() -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut joined = String::new();
    collect_rs(std::path::Path::new(root), &mut joined);
    joined
}

fn collect_rs(dir: &std::path::Path, out: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            if let Ok(text) = fs::read_to_string(&path) {
                out.push_str(&text);
                out.push('\n');
            }
        }
    }
}

/// True iff `src` re-exports `symbol` through a `pub use ...;` statement.
/// Scans only the token list of each `pub use` statement so doc-comment
/// prose mentions are ignored.
fn pub_use_reexports(src: &str, symbol: &str) -> bool {
    src.split("pub use").skip(1).any(|seg| {
        let stmt = seg.split(';').next().unwrap_or("");
        stmt.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|tok| tok == symbol)
    })
}
