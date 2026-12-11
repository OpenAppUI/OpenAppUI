//! Architecture-conformance source-presence guard for `openapp-trace` (chunk
//! `arch-s15-trace#1`). The remaining test pins the `LogBridgeSubscriber`
//! built-in subscriber from `docs/ARCHITECTURE.md` §15.4.
//!
//! Status: now GREEN. Authored RED pre-P4.7.12 (when `LogBridgeSubscriber` had
//! not yet landed); P4.7.12 shipped the subscriber + the
//! `pub use log_bridge::LogBridgeSubscriber;` re-export, so this guard now
//! PASSES as a standing source-presence conformance guard.
//!
//! Mechanism note: the conformance target is a public symbol — the
//! `LogBridgeSubscriber` built-in subscriber and its
//! `pub use log_bridge::LogBridgeSubscriber;` re-export. A behavioral call would
//! not pin the re-export PATH, so it is expressed as a SOURCE-PRESENCE guard:
//! read the owning source file via `CARGO_MANIFEST_DIR` and assert the spec'd
//! re-export substring is present. The guard COMPILES and PASSES today, and
//! would re-RED only if the re-export were removed contrary to the cited
//! ARCHITECTURE section.
//!
//! NB: this file is the `arch-s15-trace#1` audit chunk. A literal `#` is not
//! a legal character in a cargo test-target / crate name, so the file is
//! named with `_1` in place of `#1` to keep the integration-test crate
//! compilable (same workaround as the sibling `spec_red_arch-s15-trace_2.rs`);
//! the chunk identity is preserved in this header and in the per-test
//! `// SPEC-RED:` tags.

#![deny(unsafe_code)]

use std::fs;

/// Read a source file relative to this crate's manifest dir.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

// SPEC-CONFORMANCE [landed P4.7.12]: LogBridgeSubscriber built-in subscriber — ARCH §15.4 L5778; CRATES.md L167,178
// Docs: §15.4 lists `LogBridgeSubscriber` (converts each `Trace` into a
// `log::Record`) as a built-in subscriber; CRATES.md exports it via
// `pub use log_bridge::LogBridgeSubscriber`. P4.7.12 shipped the `log_bridge`
// module, the `LogBridgeSubscriber` type, and the re-export — so the substring
// is now PRESENT and this guard PASSES. (arch-s15-trace:C60, status=shipped)
//
// History: authored RED pre-P4.7.12 (when the subscriber was Q3-deferred). This
// is the SECOND log-bridge symbol guard (sibling of the overview-scaffold guard
// `trace_ships_log_bridge_subscriber_symbol`); both now stand as GREEN
// source-presence conformance guards for the shipped re-export.
#[test]
fn log_bridge_subscriber_is_exported() {
    let lib = read_src("src/lib.rs");
    // CRATES.md L178 documents the exact re-export `pub use
    // log_bridge::LogBridgeSubscriber;`, which P4.7.12 shipped — so this guard
    // now PASSES. We assert the `log_bridge::LogBridgeSubscriber` re-export path
    // specifically (not the bare type name), so the guard pins the SHIPPED
    // re-export and is not false-greened by a mere doc-comment mention of the
    // type. (The assertion's panic message preserves the pre-P4.7.12 phrasing as
    // a historical artifact; it only fires if the re-export is later removed.)
    assert!(
        lib.contains("log_bridge::LogBridgeSubscriber"),
        "ARCH §15.4 L5778 / CRATES.md L167,178: lib.rs must export the built-in \
         `LogBridgeSubscriber` via `pub use log_bridge::LogBridgeSubscriber;`, but no such \
         re-export exists (only a 'deferred' doc-comment mention) in crates/openapp-trace/src/lib.rs"
    );
}
