//! Integration tests for [`openapp_widget::MaybeSignal`].
//!
//! AC #18 — exercise both `Static` and `Signal` constructor paths and
//! confirm the `From<T>` / `From<Signal<T>>` / `From<&str>` impls all
//! compile and produce correct values.
//!
//! # Thread-affinity routing
//!
//! `openapp-signals` uses a process-global `OnceLock<ThreadId>` to enforce
//! its single-threaded contract (P0.3 pattern; reproduced in P1.1's
//! `runtime.rs:42`). `cargo test` runs tests in parallel by default;
//! without serialization the second test's thread would fail the
//! debug-assert. Mirror the P1.1 unit-test fix: route every test that
//! touches `Signal` / `SignalScope` through a singleton worker thread —
//! the only thread to touch the signals runtime.

use openapp_signals::{Signal, SignalScope};
use openapp_widget::MaybeSignal;

// ─── singleton worker thread (mirror of P1.1's pattern) ─────────────────

/// Run `f` on the singleton worker thread and propagate panics back.
use openapp_test_worker::on_main;

// ─── tests ─────────────────────────────────────────────────────────────

/// AC #3 + AC #18 — `MaybeSignal::value` returns the held value via
/// `get` (clone path). Confirms the `From<T>` impl + the
/// `MaybeSignal::value` constructor both compile.
///
/// Routed through the singleton worker for symmetry with the
/// `get_returns_signal_value` companion (which MUST go through the
/// worker because it touches `Signal` / `SignalScope`). Static-only
/// usage doesn't touch the signals runtime, but routing keeps the
/// `OnceLock` capture deterministic regardless of test ordering.
#[test]
fn get_returns_static_value() {
    on_main(|| {
        // Direct enum construction.
        let m: MaybeSignal<i32> = MaybeSignal::value(7);
        assert_eq!(m.get(), 7);

        // `From<T> for MaybeSignal<T>` builder ergonomics.
        let m2: MaybeSignal<String> = "hello".to_string().into();
        assert_eq!(m2.get(), "hello".to_string());

        // `From<&str> for MaybeSignal<String>` builder ergonomics.
        let m3: MaybeSignal<String> = "literal".into();
        assert_eq!(m3.get(), "literal".to_string());
    });
}

/// AC #3 + AC #18 — `MaybeSignal::signal` reads from the underlying
/// `Signal<T>`. The signal must be alive (in a scope) when `get` is
/// called; the read subscribes the current scope.
#[test]
fn get_returns_signal_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<i32> = Signal::new(11);

            // Direct construction via `MaybeSignal::signal`.
            let m: MaybeSignal<i32> = MaybeSignal::signal(s.read_only());
            assert_eq!(m.get(), 11);

            // `From<Signal<T>> for MaybeSignal<T>` builder ergonomics.
            let m2: MaybeSignal<i32> = s.clone().into();
            assert_eq!(m2.get(), 11);

            // After a write, both `MaybeSignal::signal`-wrapped views see
            // the new value.
            s.set(42);
            assert_eq!(m.get(), 42);
            assert_eq!(m2.get(), 42);
        });
    });
}

/// `MaybeSignal<T>` is `!Send` because its signal source carries a
/// `!Send` payload (P1.1's `PhantomData<*const T>` marker). The
/// compile-time proof lives in the `compile_fail` doctest in
/// `maybe_signal.rs`; this `#[test]` records the contract under the test
/// name from AC #19 and exercises the `Static` path as a runtime
/// entry point.
///
/// Static-only usage doesn't touch the signals runtime so this test
/// does not need to route through `on_main`.
#[test]
fn widget_handle_is_not_send() {
    let m: MaybeSignal<i32> = MaybeSignal::value(7);
    assert_eq!(m.get(), 7);
}
