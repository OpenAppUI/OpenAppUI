//! Shared test helpers for workspace-root ship-gate tests.
//!
//! Card w5-69: the `run_app_dump` frame-dump harness (it ran `cargo build`
//! from inside a test) is gone; `scripts/example_smoke.py` builds, runs and
//! dumps the examples as a staff_test leg.
//!
//! `#[allow(dead_code, unused_imports)]` on the family `main.rs`'s `mod common;`
//! declaration prevents per-test-binary
//! "unused fn" warnings: cargo compiles `tests/common/mod.rs` as part
//! of every `tests/*.rs` binary, but only the ship-gate that

//! exercises the harness actually links it.

pub mod on_main;
