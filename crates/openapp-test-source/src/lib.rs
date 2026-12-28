//! How OpenApp's source checks read the workspace.
//!
//! Tests in most crates check the source itself, and all of them read it
//! through [`walk`]. This crate is separate from `xtask`, which re-exports it,
//! so that a crate's tests do not wait for the audits, the window probes and
//! their dependencies to compile.

#![forbid(unsafe_code)]

/// The resource budgets of `docs/build/phase3.3/RESOURCE_BUDGETS.md` and how
/// far a measurement has drifted from them.
pub mod audit_resource_budgets;
/// One fail-closed source walk, workspace resolver and Rust lexer.
pub mod walk;
