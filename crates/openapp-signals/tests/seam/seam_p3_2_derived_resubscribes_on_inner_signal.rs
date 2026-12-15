//! **P3.2.0 AP#15 diagnostic — Symptom D / app-side bug pattern at
//! the signal layer: `.peek()` does not subscribe.**
//!
//! # Closes
//!
//! - **Symptom carrier:** Symptom D — app-side, NOT a framework Class
//!   E. The `examples/todo` body at `examples/todo/src/main.rs:354,366`
//!   reads each per-item `done` signal inside a list-rendering
//!   `derived` via `it.done.peek()`. Per
//!   `crates/openapp-signals/src/signal.rs:220-239`, `peek()` reads the
//!   current value WITHOUT subscribing the active computation. So
//!   per-item `done` flips never re-fire the surrounding derived, and
//!   the list rendering stales.
//! - **Forensic evidence:** investigator agent `a709a967af6bb4285`
//!   identified that `examples/todo/src/main.rs` lines 354 and 366
//!   call `it.done.peek()` from inside a list-rendering `derived`
//!   closure. The framework's `Signal::peek` (`signal.rs:220-239`)
//!   bypasses dependency tracking; the surrounding `derived` records
//!   no edge to the per-item `done` signal; subsequent `done.set(...)`
//!   writes do not re-fire the derived. The framework API is correct
//!   (`peek` is documented as "non-subscribing"); the app is wrong
//!   (it should use `.get()` inside the derived).
//! - **Fix card that closes this symptom in the user-binary:**
//!   **P3.13-fix2** (per `docs/build/phase3.2/INDEX.md` Card list).
//!   The app-side fix is one line at `examples/todo/src/main.rs:354`
//!   + one line at `:366`: `it.done.peek()` → `it.done.get()`.
//!
//!   This diagnostic test STAYS LIVE as a permanent regression pin
//!   — the API-contract pin (sibling sub-test below) documents the
//!   buggy shape so a future user encountering the same anti-pattern
//!   sees the explicit witness.
//!
//! # Test shape
//!
//! Unlike the other three Phase 3.2 diagnostics (which fail today
//! because the framework's production code path is missing), THIS
//! test's framework-side contract is CORRECT today — what fails today
//! is the app-side caller in `examples/todo`. The diagnostic value of
//! this test is therefore the **API-contract pin** shape (per AP#15
//! §"Contract pin"): the test asserts both the correct shape (which
//! PASSES today) AND the buggy shape (a sibling sub-test that PASSES
//! today documenting that the buggy shape stays stale — i.e., the
//! framework's `peek` semantics).
//!
//! Both sub-tests are live (no `#[ignore]`); the test STAYS GREEN at
//! all times. The mutation-resistance witness is that breaking the
//! framework's `peek` contract (making it subscribe) would flip the
//! buggy-shape sibling test from "stale" to "fresh" → that sibling
//! FAILS RED, alerting reviewers that the `peek` contract changed.

#![forbid(unsafe_code)]

use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `SignalRuntime` is thread-affine to the OS main thread (an
// `OnceLock<ThreadId>` sentinel in `runtime.rs` pins all access to
// whichever thread first touched it). Cargo's test harness spawns a
// fresh worker thread per `#[test]`; both sub-tests must therefore
// route through one shared worker thread to avoid the second test's
// first runtime touch tripping the affinity assertion. See
// `crates/openapp-signals/tests/auto_scope.rs` for the canonical
// shape this mirrors.

use openapp_test_worker::on_main;

/// Inner item used in the test's `Vec<Item>` — a stable id + a
/// per-item `Signal<bool>` for the `done` toggle. Mirrors the shape of
/// `examples/todo`'s `TodoItem` minus the title/important fields the
/// diagnostic does not exercise.
#[derive(Clone)]
struct Item {
    #[allow(dead_code)]
    id: u64,
    done: Signal<bool>,
}

/// **Symptom D — CORRECT SHAPE (`get` resubscribes):** when a
/// list-rendering `derived` reads per-item state via `.get()`, a
/// per-item write triggers the derived to re-fire on the next
/// `SignalRuntime::flush()`. This sub-test PASSES today and is the
/// **post-P3.13-fix2 app-side regression pin** — the contract the
/// `examples/todo` body needs to satisfy.
#[test]
fn seam_p3_2_derived_resubscribes_on_inner_signal_get() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Build `Signal<Vec<Item>>` with two items, both `done == false`.
            let items: Signal<Vec<Item>> = Signal::new_shared_payload(vec![
                Item {
                    id: 1,
                    done: Signal::new(false),
                },
                Item {
                    id: 2,
                    done: Signal::new(false),
                },
            ]);

            // Derived that captures `items` + reads each item's `done` via
            // `.get()`. `Signal<T>` is now unconditionally `Copy` (B5 —
            // hand-written impl in signal.rs), so `Signal<Vec<Item>>` is
            // `Copy` even though `Vec<Item>: !Copy`; the `.clone()` for the
            // closure capture is now a trivial copy retained only for
            // clarity. The `.get()` calls record per-item-`done`
            // subscriptions on the derived's computation cell, so a per-item
            // write triggers a re-fire of this derived.
            let items_for_derived = items.clone();
            let dones: ReadSignal<Vec<bool>> = derived(move || {
                items_for_derived
                    .get()
                    .iter()
                    .map(|i| i.done.get())
                    .collect::<Vec<_>>()
            });

            // Registration-time value: both items are not done.
            SignalRuntime::flush();
            assert_eq!(
                dones.peek(),
                vec![false, false],
                "registration-time: both items false"
            );

            // Flip the first item's `done`. The framework's
            // `Signal::set` enqueues the write; `flush` re-runs the
            // derived because `done.get()` is on its dependency edge
            // set; the recomputed value `[true, false]` is written back
            // through the memoizing path.
            let first_done = items.peek()[0].done.clone();
            first_done.set(true);
            SignalRuntime::flush();
            assert_eq!(
                dones.peek(),
                vec![true, false],
                "post-flip: first item flipped via `.get()` inside derived → \
             derived re-fired → memoized value updated."
            );
        });
    });
}

/// **Symptom D — BUGGY SHAPE (`peek` does NOT resubscribe):** when a
/// list-rendering `derived` reads per-item state via `.peek()`, a
/// per-item write does NOT re-fire the derived. This sub-test PASSES
/// today and is the **API-contract pin** documenting the framework's
/// `peek` semantics — `examples/todo/src/main.rs:354,366` is the
/// shipped-but-incorrect caller pattern that P3.13-fix2 fixes by
/// flipping to `.get()`. Permanent regression pin.
#[test]
fn seam_p3_2_derived_does_not_resubscribe_on_inner_signal_peek() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<Item>> = Signal::new_shared_payload(vec![
                Item {
                    id: 1,
                    done: Signal::new(false),
                },
                Item {
                    id: 2,
                    done: Signal::new(false),
                },
            ]);

            // Derived that captures a `.clone()` of `items` + reads each
            // item's `done` via `.peek()`. The `.peek()` calls do NOT
            // subscribe the computation cell, so a per-item write does
            // NOT trigger a re-fire. The derived's recorded edge set
            // tracks only `items` (via the outer `items.get()`); per-item
            // `done` writes are invisible.
            let items_for_derived = items.clone();
            let dones: ReadSignal<Vec<bool>> = derived(move || {
                items_for_derived
                    .get()
                    .iter()
                    // PEEK-IN-SCOPE-OK: P3.3.5a — this is the AP#15 BINDING diagnostic mechanism witness for D5; the missing-subscription is INTENTIONAL here to prove the bug class
                    .map(|i| i.done.peek())
                    .collect::<Vec<_>>()
            });

            SignalRuntime::flush();
            assert_eq!(
                dones.peek(),
                vec![false, false],
                "registration-time: both items false"
            );

            let first_done = items.peek()[0].done.clone();
            first_done.set(true);
            SignalRuntime::flush();
            assert_eq!(
                dones.peek(),
                vec![false, false],
                "post-flip BUGGY SHAPE: `.peek()` inside the derived does NOT \
             subscribe → derived never re-fires → the memoized value stays \
             stale at the registration-time snapshot. This is the \
             examples/todo/src/main.rs:354,366 anti-pattern P3.13-fix2 \
             corrects by replacing `it.done.peek()` with `it.done.get()`. \
             Investigator agent a709a967af6bb4285."
            );

            // Bonus check: confirming the inner signal HAS been written.
            // The signal cell now holds `true`; the derived's stale value
            // is purely a function of subscribe-on-peek being a no-op.
            assert!(
                first_done.peek(),
                "sanity: the inner signal HAS been written — \
             this test isn't a write-side bug; it's a subscription-side \
             bug. The derived stays stale because `.peek()` does not \
             record a dependency edge, NOT because the write was lost."
            );
        });
    });
}
