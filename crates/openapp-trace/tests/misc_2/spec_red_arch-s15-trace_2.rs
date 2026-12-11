//! Architecture-conformance source-presence guards for `openapp-trace`.
//!
//! Each test pins a documented surface of the trace primitive
//! (ARCHITECTURE.md §15.2 / CRATES.md §"Module Layout"). Status: now GREEN.
//! Both guards were authored RED pre-P4.7.3 / pre-P4.7.12 (when `wall_time_ns`
//! and `log_bridge.rs` had not yet landed); the `wall_time_ns` monotonic helper
//! landed in P4.7.3 and the `log_bridge.rs` module in P4.7.12, so each guard now
//! PASSES as a standing source-presence conformance guard.
//!
//! These are source-presence guards: the contracts in this chunk are at the
//! signature / file-layout level (helper name, module file), where the *runtime
//! behavior* of the existing code is already correct — so a behavioral assertion
//! would not pin the documented name/layout. Reading the target source and
//! asserting the spec'd symbol/file substring is the honest mechanism: it passes
//! while the code matches the documented contract and would re-RED only if the
//! helper/module were renamed or removed contrary to the spec.
//!
//! Paths are resolved against `CARGO_MANIFEST_DIR` so they are crate-root
//! relative (`src/...`).
//!
//! NB: this file is the `arch-s15-trace#2` audit chunk. A literal `#` is not
//! a legal character in a cargo test-target / crate name, so the file is
//! named with `_2` in place of `#2` to keep the integration-test crate
//! compilable; the chunk identity is preserved in this header and in the
//! per-test `// SPEC-RED:` tags.

#![deny(unsafe_code)]

use std::fs;
use std::path::Path;

/// Read a crate-relative source file as a string, panicking with a clear
/// message if it is absent (an absent target file is itself a red signal
/// for the file-presence guards below).
fn read_crate_file(rel: &str) -> Option<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(path).ok()
}

// SPEC-CONFORMANCE [landed P4.7.3]: clock.rs exposes the documented `wall_time_ns` monotonic helper — CRATES.md §Module Layout L166
//
// CRATES.md §"Module Layout" documents clock.rs as:
//     clock.rs   // monotonic wall_time_ns helper
// P4.7.3 added the documented `wall_time_ns` helper to src/clock.rs (alongside
// the original `now_ns`), so this guard now PASSES. It asserts the documented
// helper name is present in clock.rs.
// Authored RED pre-P4.7.3 (when the helper was named only `now_ns`); now GREEN,
// and would re-RED only if `wall_time_ns` were removed contrary to the
// module-layout spec.
#[test]
fn clock_exposes_wall_time_ns_helper_per_crates_layout() {
    let src = read_crate_file("src/clock.rs").expect("src/clock.rs must exist");

    assert!(
        src.contains("fn wall_time_ns"),
        "CRATES.md §Module Layout documents clock.rs as the `monotonic wall_time_ns helper`, \
         but src/clock.rs exposes no `wall_time_ns` fn (it is named `now_ns`). \
         The monotonic helper must be named `wall_time_ns` per the documented module layout."
    );
}

// SPEC-CONFORMANCE [landed P4.7.12]: log_bridge.rs module is present in the openapp-trace source tree — CRATES.md §Module Layout L167
//
// CRATES.md §"Module Layout" lists `log_bridge.rs` as a module of
// openapp-trace ("LogBridgeSubscriber — converts Trace into log::Record!").
// P4.7.12 added src/log_bridge.rs (it was previously referenced only in comments
// at lib.rs and Cargo.toml), so this guard now PASSES. It asserts the documented
// module file exists.
// Authored RED pre-P4.7.12 (when src/log_bridge.rs was Q3-deferred and absent);
// now GREEN, and would re-RED only if the documented module file were removed
// contrary to the module-layout spec.
#[test]
fn log_bridge_module_exists_per_crates_layout() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/log_bridge.rs");
    assert!(
        path.exists(),
        "CRATES.md §Module Layout lists `log_bridge.rs` (LogBridgeSubscriber) as a module of \
         openapp-trace, but {} does not exist. The documented module file must be present.",
        path.display()
    );
}
