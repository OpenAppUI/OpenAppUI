//! Auto-scope `Signal::new` integration tests (Phase 1.5 / P1.5.3).
//!
//! Verifies the lazy thread-local default-scope mechanism added by
//! P1.5.3:
//!
//! 1. `Signal::new(...)` works **without** an active
//!    [`SignalScope::run`] context — the thread-local default scope is
//!    lazily allocated and absorbs the signal. Subsequent `set` / `get`
//!    on the same handle work as expected.
//! 2. When an explicit [`SignalScope::run`] context IS active,
//!    `Signal::new(...)` uses **that** scope, not the default scope.
//!    Confirmed structurally: dropping the explicit scope causes a
//!    debug-mode `signal.get()` to panic on the
//!    "owning scope was already dropped" debug-assert in
//!    `Signal::get` — proving the signal lived in the explicit scope,
//!    not the indefinitely-lived default scope.
//!
//! Both tests share an integration-test binary, and `cargo test` spawns
//! a fresh OS thread per `#[test]`. The runtime's
//! `OnceLock<ThreadId>` thread-affinity sentinel (P0.3 pattern,
//! reproduced in `runtime.rs`) only tolerates ONE thread per binary,
//! so we route every test body through a singleton worker thread —
//! the canonical pattern from `runtime.rs`'s in-source tests.

use openapp_signals::{Signal, SignalRuntime};

// `SignalScope` is referenced by intra-doc links in the module
// docstring above (`[`SignalScope::run`]`) and used by the
// `signal_new_inside_explicit_scope_uses_explicit_scope` test, which
// is gated on `#[cfg(debug_assertions)]`. Under `--release` the gated
// test is compiled out and only the doc-link references remain, which
// the `unused_imports` lint cannot see — so the import looks dead
// even though removing it would break rustdoc link rendering AND the
// debug-build test.
#[allow(unused_imports)]
use openapp_signals::SignalScope;

use openapp_test_worker::on_main;

/// `Signal::new(...)` outside any active `SignalScope::run` context
/// succeeds — the thread-local default scope is lazily allocated to own
/// the new signal. Subsequent `set` / `get` round-trip the value, and
/// `SignalRuntime::flush` is well-defined.
#[test]
fn signal_new_works_without_an_active_scope() {
    on_main(|| {
        // No `SignalScope::new()` / `scope.run(...)` envelope. P1.5.3
        // makes this pattern work.
        let signal = Signal::new(42_i32);
        assert_eq!(
            signal.get(),
            42,
            "initial read should observe initial value"
        );

        signal.set(99);
        assert_eq!(
            signal.get(),
            99,
            "read after set should observe the new value"
        );

        signal.update(|v| *v += 1);
        assert_eq!(signal.get(), 100, "update should be applied");

        // Flush is a no-op (no derived/effects subscribed) and must not
        // panic — confirms the runtime stayed coherent throughout.
        SignalRuntime::flush();
        assert_eq!(signal.get(), 100, "value persists across a flush");
    });
}
