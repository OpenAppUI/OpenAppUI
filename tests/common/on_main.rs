//! Singleton-worker thread routing for workspace-root ship-gate tests
//! that touch the `openapp-signals` runtime.
//!
//! # Why this exists
//!
//! `openapp-signals` enforces single-threaded access via a process-wide
//! `static MAIN: OnceLock<ThreadId>` captured on the first runtime touch
//! (`crates/openapp-signals/src/runtime.rs:44`, asserted at lines 45-52;
//! per ARCH §4.3 "Thread affinity" line 1499). Cargo's libtest spawns
//! each `#[test]` on its own threadpool worker; in default-parallel mode
//! the first test to touch the runtime wins the `get_or_init` race and
//! every subsequent test on a different worker trips the `debug_assert`.
//! `--test-threads=1` does NOT help — each test still runs on a
//! distinct worker thread (with a distinct `ThreadId`).
//!
//! The fix is to route every test body through ONE shared worker thread
//! via [`on_main`]. The worker wins the `OnceLock` race once; every
//! subsequent test re-uses the same `ThreadId` and the assert holds.
//!
//! # Reference
//!
//! The implementation lives in `openapp-test-worker`, a std-only leaf shared
//! by every test package. This module provides the root fixtures' import;
//! widget fixtures use the testkit adapter when they need headless naming.
//!
//! # When to use
//!
//! Any test that constructs `Signal::*`, `SignalScope::*`, `derived`,
//! `effect`, `WidgetApp::*`, `text_field`, `text_area`, `Caret`,
//! `EditHistory`, or any umbrella type that transitively touches the
//! signal runtime. See `docs/build/test-template.md` for the full
//! recipe.

/// Run `f` on the singleton worker thread; return its result on the
/// caller's thread. Panics in `f` are caught + re-raised on the caller.
pub use openapp_test_worker::on_main;
