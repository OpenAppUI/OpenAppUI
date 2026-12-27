//! HARD-RED architecture-conformance guards for shard
//! `arch-s15-devtools-window-views#1`.
//!
//! Every finding in this chunk is `status: missing` — the documented
//! symbol is ABSENT from `crates/openapp-devtools/src/`. Per the
//! red-spec protocol, a missing symbol must NOT be referenced in
//! compiling code (that would fail to compile and break the crate's
//! whole test build). Instead each test is a SOURCE-PRESENCE guard:
//! it reads the crate's `src/` tree via `std::fs` and asserts the
//! documented symbol/signature substring is present.
//!
//! These tests COMPILE today (they touch no crate symbols, only the
//! filesystem) and FAIL today (the symbols are absent). They turn
//! GREEN when the feature is implemented per `docs/ARCHITECTURE.md`
//! / `docs/CRATES.md`.
//!
//! NOTE: deliberately NOT gated behind `#[cfg(feature = "devtools")]`.
//! A filesystem scan needs no crate symbols and no feature, so these
//! guards run under the default test build.
//!
//! Filename uses `_1` (not the shard's literal `#1`) because cargo
//! derives a test-target crate name from the file stem and `#` is not
//! a legal Rust identifier character.

use std::fs;
use std::path::Path;

/// Concatenate every `.rs` file under `crates/openapp-devtools/src/`
/// (recursively) so a source-presence assertion greens no matter which
/// module the implementer chooses for the new symbol. `CARGO_MANIFEST_DIR`
/// points at `crates/openapp-devtools/`.
fn devtools_src_concat() -> String {
    let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = String::new();
    let mut stack = vec![src_root];
    while let Some(dir) = stack.pop() {
        let entries =
            fs::read_dir(&dir).unwrap_or_else(|e| panic!("read_dir {} failed: {e}", dir.display()));
        for entry in entries {
            let entry = entry.expect("dir entry readable");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let body = fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("read {} failed: {e}", path.display()));
                out.push_str(&body);
                out.push('\n');
            }
        }
    }
    out
}

/// Strip `//`-style line comments so a symbol mentioned only in a doc
/// comment (e.g. the audit-trail note in `lib.rs`, or the §"Crate 0c"
/// reference in `openapp-trace`) does NOT false-green the guard. Only a
/// real code-level definition/re-export should count.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: dump_recent_traces — ARCH §15.8 "Dump
// Commands (bug-report aid) — DEFERRED (NOT YET BUILT)".
//
// Finding C21 (status: missing, kind: api-signature).
// §15.8 now reads "DEFERRED to v0.2+ / Phase 4 — not yet built": the
// `dump_recent_traces` decl is commented out as a FUTURE sketch (the
// canonical devtools surface is CRATES.md Crate 0c, which does not
// register it). CRATES.md (Crate 0c note) records that these red-spec
// guards "stay RED as the Phase-4 backlog". This guard stays RED and is
// retagged Phase 4 (v0.2+) per AP#10:
//   pub fn dump_recent_traces(n_frames: usize) -> String;
// No such function exists anywhere in the crate today.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c21_dump_recent_traces_fn_present() {
    let code = strip_line_comments(&devtools_src_concat());
    assert!(
        code.contains("fn dump_recent_traces"),
        "ARCH §15.8 L5842 mandates `pub fn dump_recent_traces(n_frames: usize) -> String;` \
         but no `dump_recent_traces` function is defined in crates/openapp-devtools/src/"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: dump_widget_tree — ARCH §15.8 "Dump
// Commands (bug-report aid) — DEFERRED (NOT YET BUILT)".
//
// Finding C22 (status: missing, kind: api-signature).
// §15.8 now reads "DEFERRED to v0.2+ / Phase 4 — not yet built": the
// `dump_widget_tree` decl is commented out as a FUTURE sketch (canonical
// surface is CRATES.md Crate 0c, which does not register it). Stays RED
// as the Phase-4 backlog; retagged Phase 4 (v0.2+) per AP#10:
//   pub fn dump_widget_tree(window: WindowId) -> String;  // replays widget spans
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c22_dump_widget_tree_fn_present() {
    let code = strip_line_comments(&devtools_src_concat());
    assert!(
        code.contains("fn dump_widget_tree"),
        "ARCH §15.8 L5843 mandates `pub fn dump_widget_tree(window: WindowId) -> String;` \
         (replays widget spans) but no `dump_widget_tree` function exists in \
         crates/openapp-devtools/src/"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: dump_signal_graph — ARCH §15.8 "Dump
// Commands (bug-report aid) — DEFERRED (NOT YET BUILT)".
//
// Finding C23 (status: missing, kind: api-signature).
// §15.8 now reads "DEFERRED to v0.2+ / Phase 4 — not yet built": the
// `dump_signal_graph` decl is commented out as a FUTURE sketch (canonical
// surface is CRATES.md Crate 0c, which does not register it). Stays RED
// as the Phase-4 backlog; retagged Phase 4 (v0.2+) per AP#10:
//   pub fn dump_signal_graph() -> String;  // replays signal::* events
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c23_dump_signal_graph_fn_present() {
    let code = strip_line_comments(&devtools_src_concat());
    assert!(
        code.contains("fn dump_signal_graph"),
        "ARCH §15.8 L5844 mandates `pub fn dump_signal_graph() -> String;` \
         (replays signal::* events) but no `dump_signal_graph` function exists in \
         crates/openapp-devtools/src/"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: dump_recent_traces text-format replay —
// ARCH §15.8 "Dump Commands (bug-report aid) — DEFERRED (NOT YET BUILT)".
//
// Finding C24 (status: missing, kind: behavior).
// §15.8 (now DEFERRED to v0.2+ / Phase 4): when built, dump_recent_traces
// "would be the primary one — a text-format trace replay (one line per
// span/event with field key=value pairs)". The decl is commented out as a
// FUTURE sketch, so the behavior cannot exist without the function; this
// guard pins the exact documented signature (usize arg, String return)
// so a wrong stub signature also fails. Stays RED as the Phase-4 backlog;
// retagged Phase 4 (v0.2+) per AP#10.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c24_dump_recent_traces_signature_shape() {
    let code = strip_line_comments(&devtools_src_concat());
    let has_fn = code.contains("fn dump_recent_traces");
    // Require the documented `usize` parameter and `-> String` return so
    // a degenerate `fn dump_recent_traces()` stub does not green this.
    let has_usize_param = code.contains("fn dump_recent_traces")
        && code[code.find("fn dump_recent_traces").unwrap()..]
            .lines()
            .next()
            .map(|sig| sig.contains("usize") && sig.contains("String"))
            .unwrap_or(false);
    assert!(
        has_fn && has_usize_param,
        "ARCH §15.8 L5842/L5847 mandates `pub fn dump_recent_traces(n_frames: usize) -> String;` \
         producing text-format trace replay (one line per span/event, key=value fields). \
         No function with that signature exists in crates/openapp-devtools/src/"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: dump_widget_tree / dump_signal_graph tree
// wrappers — ARCH §15.8 "Dump Commands (bug-report aid) — DEFERRED (NOT
// YET BUILT)".
//
// Finding C25 (status: missing, kind: behavior).
// §15.8 (now DEFERRED to v0.2+ / Phase 4): the other two "would be
// convenience wrappers that filter the trace and format as a tree". Both
// wrapper decls are commented out as a FUTURE sketch and are absent from
// any crate today. Stays RED as the Phase-4 backlog; retagged Phase 4
// (v0.2+) per AP#10.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c25_tree_wrapper_dumps_present() {
    let code = strip_line_comments(&devtools_src_concat());
    let has_widget_tree = code.contains("fn dump_widget_tree");
    let has_signal_graph = code.contains("fn dump_signal_graph");
    assert!(
        has_widget_tree && has_signal_graph,
        "ARCH §15.8 L5847 mandates dump_widget_tree + dump_signal_graph as convenience \
         wrappers that filter the trace and format as a tree. Present: \
         dump_widget_tree={has_widget_tree}, dump_signal_graph={has_signal_graph} \
         (both must exist in crates/openapp-devtools/src/)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: all three dump_* allocate full output —
// ARCH §15.8 "Dump Commands (bug-report aid) — DEFERRED (NOT YET BUILT)".
//
// Finding C26 (status: missing, kind: behavior).
// §15.8 (now DEFERRED to v0.2+ / Phase 4): when built, "all three would
// allocate the full output string — fine for one-shot bug reports, not
// used per-refresh". The whole trio's decls are commented out as a FUTURE
// sketch; CRATES.md (Crate 0c) records these red-spec guards "stay RED as
// the Phase-4 backlog". Guard asserts the full trio of one-shot dump
// functions exists; none do today. Stays RED; retagged Phase 4 (v0.2+)
// per AP#10.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c26_all_three_dump_functions_present() {
    let code = strip_line_comments(&devtools_src_concat());
    let n_present = [
        "fn dump_recent_traces",
        "fn dump_widget_tree",
        "fn dump_signal_graph",
    ]
    .iter()
    .filter(|needle| code.contains(*needle))
    .count();
    assert_eq!(
        n_present, 3,
        "ARCH §15.8 L5847 mandates all three one-shot dump functions \
         (dump_recent_traces / dump_widget_tree / dump_signal_graph) that allocate the \
         full output string. Only {n_present}/3 are defined in crates/openapp-devtools/src/"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: install_devtools_with(config) — CRATES.md Crate 0c L286-287
//
// Finding C29 (status: missing, kind: api-signature).
// CRATES.md Crate 0c (openapp-devtools) Public API:
//   pub fn install_devtools_with(config: DevToolsConfig);
// The crate exposes only `install_devtools`; the configure-then-open
// variant `install_devtools_with` does not exist.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c29_install_devtools_with_fn_present() {
    let code = strip_line_comments(&devtools_src_concat());
    assert!(
        code.contains("fn install_devtools_with"),
        "CRATES.md Crate 0c L286-287 mandates `pub fn install_devtools_with(config: DevToolsConfig);` \
         to configure DevTools before opening, but no `install_devtools_with` function exists in \
         crates/openapp-devtools/src/"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: install_chrome_json_file + ChromeJsonFileHandle — CRATES.md Crate 0c L296-299
//
// Finding C31 (status: missing, kind: api-signature). This guard stays RED and
// is retagged Phase 4 (v0.2+) per AP#10 — the ChromeJsonFile surface is Phase-4
// backlog (CRATES.md Crate 0c / PLAN §8.5), not Phase 0.
// CRATES.md Crate 0c Public API:
//   pub fn install_chrome_json_file<P: AsRef<Path>>(path: P) -> ChromeJsonFileHandle;
//   pub struct ChromeJsonFileHandle { ... }
// Neither the function nor the RAII handle type exists today.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c31_install_chrome_json_file_and_handle_present() {
    let code = strip_line_comments(&devtools_src_concat());
    let has_fn = code.contains("fn install_chrome_json_file");
    let has_handle = code.contains("ChromeJsonFileHandle");
    assert!(
        has_fn && has_handle,
        "CRATES.md Crate 0c L296-299 mandates \
         `pub fn install_chrome_json_file<P: AsRef<Path>>(path: P) -> ChromeJsonFileHandle;` \
         and the `ChromeJsonFileHandle` RAII type. Present: \
         install_chrome_json_file={has_fn}, ChromeJsonFileHandle={has_handle} \
         (both must exist in crates/openapp-devtools/src/)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: ChromeJsonFileSubscriber buffered writer — CRATES.md Crate 0c L297-298 / ARCH §15.4 "Built-in subscribers"
//
// Finding C32 (status: missing, kind: behavior). This guard stays RED and is
// retagged Phase 4 (v0.2+) per AP#10 (ChromeJsonFile = Phase-4 backlog, PLAN §8.5).
// ARCH §15.4 "Built-in subscribers" + CRATES.md Crate 0c: the ChromeJsonFileSubscriber
// "writes through a 64 KB buffer flushed every 100ms (or on Drop) by a
// background thread fed via channel-poll (§13.3)". The subscriber type
// itself is absent from the crate (only a doc-comment mention exists in
// openapp-trace), so no buffered/flush behavior can exist.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c32_chrome_json_file_subscriber_present() {
    let code = strip_line_comments(&devtools_src_concat());
    assert!(
        code.contains("ChromeJsonFileSubscriber"),
        "ARCH §15.4 (Built-in subscribers) / CRATES.md Crate 0c L297-298 mandate the `ChromeJsonFileSubscriber` \
         (64 KB buffer, 100ms/Drop flush, background channel-poll writer thread), but no \
         `ChromeJsonFileSubscriber` type is defined in crates/openapp-devtools/src/"
    );
}
