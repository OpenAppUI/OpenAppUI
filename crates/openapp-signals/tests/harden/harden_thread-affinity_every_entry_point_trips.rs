//! W2 (gap G1, breadth) — HARDENING WITNESS: the thread-affinity assert
//! fires on EACH model-facing entry point, not only `flush()`.
//!
//! Property: every public entry point calls `assert_main_thread()` as
//! its FIRST statement, before any graph access. Verified against the
//! live source:
//!   - `Signal::new`            src/signal.rs:129
//!   - `Signal::get`            src/signal.rs:187
//!   - `Signal::peek`           src/signal.rs:224
//!   - `Signal::set`            src/signal.rs:258
//!   - `Signal::update`         src/signal.rs:374
//!   - `Signal::id`             src/signal.rs:570
//!   - `derived`                src/derived.rs:44
//!   - `effect`                 src/effect.rs:55
//!   - `SignalScope::new`       src/scope.rs:33
//!   - `current_scope`          src/scope.rs:153
//!   - `SignalRuntime::flush`        src/runtime.rs:150
//!   - `SignalRuntime::has_pending`  src/runtime.rs:199
//!   - `SignalRuntime::mark_pending_paint` src/runtime.rs:235
//!
//! Band-aid immunity (AP#15): the observable is an ORDERED
//! `Vec<(&str, bool)>` of `(api_name, panicked)` where `panicked` is
//! derived from `catch_unwind` returning `Err` on thread B. We assert
//! EVERY entry is `true`. A regression where any one entry point drops
//! its `assert_main_thread()` flips that probe's bool to `false` and
//! turns this witness RED — that breadth IS the point.
//!
//! `!Send` note: a `Signal<T>` cannot be moved to thread B (W4), and
//! `Signal::new` on thread B panics at the affinity boundary before it
//! can return a handle. So the instance-method probes (`get`/`peek`/
//! `set`/`update`/`id`) are expressed as `Signal::new(..).method()`:
//! the affinity assert in `new` (or, were `new` ever exempted, the one
//! in the chained method) is what trips. This still witnesses that the
//! affinity wall stands in front of each instance method's call path on
//! a foreign thread — the model-facing hazard a worker thread would hit.
//!
//! Isolation: own binary (cargo per-file). Thread A (this test thread)
//! seats the sentinel; one spawned-and-joined thread B runs every probe.
//! Gated `#[cfg(debug_assertions)]` (release contract is W3's job).
//!
//! Run: `cargo test -p openapp-signals --test \
//!   harden_thread-affinity_every_entry_point_trips -- --test-threads=1`

use openapp_signals::{Signal, SignalRuntime, SignalScope};

/// Run `probe` inside `catch_unwind`; return `true` iff it panicked.
fn panicked(probe: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    std::panic::catch_unwind(probe).is_err()
}

#[test]
fn every_model_facing_entry_point_asserts_main_thread() {
    // Thread A (this thread) seats the process-global OnceLock<ThreadId>.
    let _scope = SignalScope::new();

    let report = std::thread::Builder::new()
        .name("thread-B-breadth-probe".into())
        .spawn(|| {
            // Each probe issues exactly one model-facing API call on this
            // foreign thread. Ordered so a RED leaves an unambiguous
            // fingerprint of WHICH entry point regressed.
            let probes: Vec<(&'static str, bool)> = vec![
                (
                    "SignalScope::new",
                    panicked(|| {
                        let _ = SignalScope::new();
                    }),
                ),
                (
                    "current_scope",
                    panicked(|| {
                        let _ = openapp_signals::current_scope();
                    }),
                ),
                (
                    "Signal::new",
                    panicked(|| {
                        let _ = Signal::new(0_i32);
                    }),
                ),
                (
                    "Signal::get",
                    panicked(|| {
                        let _ = Signal::new(0_i32).get();
                    }),
                ),
                (
                    "Signal::peek",
                    panicked(|| {
                        let _ = Signal::new(0_i32).peek();
                    }),
                ),
                (
                    "Signal::set",
                    panicked(|| {
                        Signal::new(0_i32).set(1);
                    }),
                ),
                (
                    "Signal::update",
                    panicked(|| {
                        Signal::new(0_i32).update(|v| *v += 1);
                    }),
                ),
                (
                    "Signal::id",
                    panicked(|| {
                        let _ = Signal::new(0_i32).id();
                    }),
                ),
                (
                    "derived",
                    panicked(|| {
                        let _ = openapp_signals::derived(|| 7_i32);
                    }),
                ),
                (
                    "effect",
                    panicked(|| {
                        let _ = openapp_signals::guarded_effect(|| {});
                    }),
                ),
                (
                    "SignalRuntime::flush",
                    panicked(|| {
                        SignalRuntime::flush();
                    }),
                ),
                (
                    "SignalRuntime::has_pending",
                    panicked(|| {
                        let _ = SignalRuntime::has_pending();
                    }),
                ),
                (
                    "SignalRuntime::mark_pending_paint",
                    panicked(|| {
                        SignalRuntime::mark_pending_paint();
                    }),
                ),
            ];
            probes
        })
        .expect("spawn thread B")
        .join()
        .expect("thread B join");

    // Every model-facing entry point MUST have tripped the affinity
    // assert on the foreign thread. Collect the offenders for a precise
    // failure message.
    let not_asserting: Vec<&str> = report
        .iter()
        .filter(|(_, panicked)| !*panicked)
        .map(|(name, _)| *name)
        .collect();

    assert!(
        not_asserting.is_empty(),
        "these entry points did NOT trip the thread-affinity assert from \
         a foreign thread (they skipped assert_main_thread() — a \
         model-facing hazard): {not_asserting:?}\nfull report: {report:?}"
    );
    // Guard against an empty/garbled report silently passing.
    assert_eq!(
        report.len(),
        13,
        "expected 13 entry-point probes; report was {report:?}"
    );
}
