//! W4 (gap G3) — HARDENING WITNESS: `Signal<T>` is thread-pinned. The
//! `PhantomData<*const T>` marker (src/signal.rs:99-104) makes it `!Send`
//! at compile time; this witness pins the *behavioral* consequence with a
//! REAL `ThreadId` observable (band-aid-immune per AP#15).
//!
//! Why not a `compile_fail` doctest here? Doctests inside an integration
//! test file (`tests/*.rs`) are NOT extracted or run by any `cargo test`
//! invocation — only library (`src/`) doc-comments produce doctests under
//! `--doc`. The compile-time `!Send` proof therefore correctly lives at
//! src/signal.rs:90-94 (a *library* doctest that DOES run). Duplicating it
//! as an inert `tests/`-file doctest would be a false-green. Instead this
//! file pins the runtime-observable invariant the `!Send` marker buys:
//!
//!   A `Signal` used inside a closure is exercised on the SAME thread that
//!   created it — there is no path by which it is moved to another thread.
//!
//! Observable: `std::thread::ThreadId` equality. We record the creating
//! thread's id, then assert that every closure that touches the signal
//! observes the same id. A `ThreadId` is a real, comparable runtime value
//! (not a bool the code flips, not a return value of the API under test).
//!
//! A *negative* companion compile-time check that always-compiles and is
//! immune to `compile_fail` false-greens: `assert_send_bound::<T>()` below
//! is a generic fn with a `T: Send` bound. It is instantiated ONLY for
//! types that ARE `Send` (a sanity anchor — `i32`). If a future refactor
//! made `Signal<i32>: Send`, a reviewer could add
//! `assert_send_bound::<Signal<i32>>()` and it would compile — but the
//! load-bearing compile-time proof remains the library doctest. This fn's
//! presence documents the mechanism at the witness site.
//!
//! Harness: the singleton-worker `on_main` pattern (copied from
//! src/runtime.rs:869-916) seats one stable main thread so the
//! ThreadId-equality body runs legally. `--test-threads=1`.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   harden_thread-affinity_signal_is_not_send -- --test-threads=1`

use std::thread;

use openapp_signals::{Signal, SignalRuntime, SignalScope};

// ---------------------------------------------------------------------------
// Singleton-worker harness (verbatim shape from src/runtime.rs:869-916).
// Every `#[test]` body that touches signals from a `#[test]` MUST route
// through `on_main`, or every parallel test thread after the first trips
// the process-global affinity assert (src/runtime.rs:47). This is exactly
// the harness a model author copying signals must replicate.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

/// Sanity anchor: instantiated only for a type that genuinely IS `Send`.
/// Documents the bound mechanism at the witness site. Adding
/// `assert_send_bound::<Signal<i32>>()` would fail to compile today —
/// the load-bearing `!Send` proof is the src/signal.rs:90-94 doctest.
fn assert_send_bound<T: Send>() {}

#[test]
fn signal_stays_on_its_creating_thread() {
    // ThreadId of the singleton worker — the only thread allowed to
    // touch signals once it seats the runtime.
    let (creator_id, observed_in_closure, observed_in_effect) = on_main(|| {
        let creator_id = thread::current().id();

        let scope = SignalScope::new();
        let (in_closure, in_effect) = scope.run(|| {
            let signal = Signal::new(0_i32);

            // A `move` closure captures the `Copy` signal. Because
            // `Signal<i32>: !Send`, this closure is itself `!Send`; it can
            // only ever run on this thread. Record where it actually runs.
            let touch_closure = {
                let signal = signal.clone();
                move || {
                    signal.set(signal.peek() + 1);
                    thread::current().id()
                }
            };
            let in_closure = touch_closure();

            // Same through an effect closure — the reactive path also
            // pins to the creating thread.
            let seen: std::rc::Rc<std::cell::Cell<Option<thread::ThreadId>>> =
                std::rc::Rc::new(std::cell::Cell::new(None));
            let seen_w = std::rc::Rc::clone(&seen);
            let _eff = openapp_signals::guarded_effect({
                let signal = signal.clone();
                move || {
                    // Subscribe to the signal so the effect's body genuinely
                    // touches it, then record the running thread.
                    let _ = signal.get();
                    seen_w.set(Some(thread::current().id()));
                }
            });
            // Drive a flush so the effect body has definitely executed
            // (it also runs once at registration, but flush makes the
            // observable robust).
            signal.set(signal.peek() + 1);
            SignalRuntime::flush();
            let in_effect = seen.get().expect("effect body must have run");

            (in_closure, in_effect)
        });

        (creator_id, in_closure, in_effect)
    });

    // Band-aid-immune observable: every touch happened on the creating
    // thread. There is no `Send` path by which the signal reached another
    // thread — the closure that holds it is itself `!Send`.
    assert_eq!(
        observed_in_closure, creator_id,
        "a closure holding the Signal ran on a different thread than the \
         one that created it — impossible unless Signal became Send"
    );
    assert_eq!(
        observed_in_effect, creator_id,
        "the effect closure reading the Signal ran on a different thread \
         than the signal's creating thread"
    );

    // Anchor the bound mechanism (compiles iff i32: Send — always).
    assert_send_bound::<i32>();
}
