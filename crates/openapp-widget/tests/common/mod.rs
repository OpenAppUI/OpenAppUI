//! Shared __test-support helpers for the openapp-widget integration tests.
//!
//! Files under `tests/common/` are NOT compiled as standalone test binaries
//! (Cargo only treats top-level `tests/*.rs` as binaries); a witness pulls a
//! helper in via `#[path = "common/mod.rs"] mod common;` (or `mod common;`).

//! Some witnesses use only a subset, so `dead_code` is allowed here.

pub mod damage_assert;
