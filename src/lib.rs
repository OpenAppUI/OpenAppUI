//! Workspace-root host package for cross-crate ship-gate tests.
//!
//! This crate exists solely so Cargo discovers `tests/*.rs` integration
//! tests at the workspace root per `docs/build/README.md` §"Test
//! conventions" (cross-crate ship-gate tests live at `tests/{name}.rs`).
//! A virtual workspace cannot host integration tests; a hybrid
//! workspace+package can — and that's what the workspace-root
//! `Cargo.toml` declares.
//!
//! There is no public API: this `lib.rs` is a doc-only stub. The actual
//! contents are in `tests/p0_14_phase0_soak.rs` (the Phase-0 ship-gate
//! per PLAN.md §7.1). Future cross-crate ship-gates land here as well.

#![deny(missing_docs)]
#![deny(unsafe_code)]
