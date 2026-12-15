//! Architecture-conformance source-presence guard for the
//! `arch-overview-scaffold#1` audit chunk — openapp-trace findings.
//!
//! The remaining test pins the `LogBridgeSubscriber` public symbol from
//! docs/SCAFFOLD.md / docs/ARCHITECTURE.md §15. Status: now GREEN. Authored RED
//! pre-P4.7.12 (when `LogBridgeSubscriber` was Q3-deferred and absent); P4.7.12
//! shipped the subscriber + its public re-export, so this guard now PASSES as a
//! standing source-presence conformance guard.
//!
//! Mechanism note: the conformance target is a public symbol
//! (`LogBridgeSubscriber`), so a behavioral call would not pin the public
//! re-export. This is a SOURCE-PRESENCE guard that reads the owning crate source
//! and asserts the spec'd public symbol declaration / re-export exists; it would
//! re-RED only if that public surface were removed.

use std::fs;

/// SPEC-CONFORMANCE [landed P4.7.12]: openapp-trace ships `LogBridgeSubscriber`
/// — ARCH §15 (SCAFFOLD.md L179 'openapp-trace ← Span/Event/Subscriber
/// primitive + LogBridge + TestSubscriber').
///
/// History: authored RED pre-P4.7.12, when `LogBridgeSubscriber` was
/// APPROVED-deferred (questions.md Q3; lib.rs deferred it in a doc-comment).
/// P4.7.12 shipped the subscriber + its public re-export, so this guard now
/// PASSES as a source-presence conformance guard.
///
/// Finding arch-overview-scaffold:C3. ARCHITECTURE.md §15 (L5778, L5824)
/// documents `LogBridgeSubscriber` as a real subscriber that converts each
/// `Trace` to a `log::Record`; lib.rs now provides the `pub` re-export that
/// P4.7.12 added. This guard would re-RED only if that public symbol were
/// removed.
#[test]
fn trace_ships_log_bridge_subscriber_symbol() {
    let src = read_crate_source();
    let has_pub_decl = src.contains("pub struct LogBridgeSubscriber")
        || src.contains("pub use crate::log_bridge::LogBridgeSubscriber")
        || pub_use_reexports(&src, "LogBridgeSubscriber");
    assert!(
        has_pub_decl,
        "SCAFFOLD.md L179 + ARCHITECTURE.md §15 require openapp-trace to \
         provide a `LogBridgeSubscriber` (Trace -> log::Record bridge). No \
         `pub` declaration / re-export of `LogBridgeSubscriber` was found in \
         the crate source — lib.rs only DEFERS it in a doc comment. \
         Implement the subscriber and re-export it publicly to green this \
         guard."
    );
}

// ---- helpers ------------------------------------------------------------

/// Concatenate the crate's lib.rs + every module source so a `pub use`
/// re-export OR an in-module `pub struct`/`pub enum`/`pub fn` declaration
/// in any file is observed by the substring guards above.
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
/// Scans only the token list of each `pub use` statement (up to its
/// terminating `;`), so doc-comment prose mentions of the symbol — which
/// would make a bare `contains` green-today — are ignored.
fn pub_use_reexports(src: &str, symbol: &str) -> bool {
    src.split("pub use").skip(1).any(|seg| {
        let stmt = seg.split(';').next().unwrap_or("");
        stmt.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|tok| tok == symbol)
    })
}
