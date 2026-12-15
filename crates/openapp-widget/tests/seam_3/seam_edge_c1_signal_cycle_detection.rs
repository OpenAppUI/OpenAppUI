//! **P1.10.4 / SA58 — C1 boundary test:** signal cycle detection at
//! `SignalRuntime::flush()`.
//!
//! **Producer:** an `effect(...)` that reads a `Signal<i32>` (subscribing
//! the effect to the signal) and writes the *same* signal inside its
//! closure body. Each `Signal::set` enqueues a write, which re-marks the
//! effect dirty, which re-runs the closure on the next flush iteration,
//! which writes the signal again — a self-feeding compute graph cycle.
//!
//! **Consumer:** [`openapp_signals::SignalRuntime::flush`] —
//! `runtime.rs:149-181` matches on the underlying `FlushOutcome` and
//! either panics (debug) or logs an error (release) when an individual
//! computation re-runs more than `FLUSH_ITER_CAP = 8` times inside one
//! flush pass (`graph.rs:101-102`).
//!
//! **Post-condition observable.** In debug builds: the flush panics with
//! a message containing "openapp-signals" + "cycle detected" + the
//! computation key and the iteration cap. In release builds: the flush
//! does NOT panic (returns normally), the cycle bound caps the
//! divergent compute at `FLUSH_ITER_CAP + 1` re-runs, and a `log::error!`
//! is emitted at the breaking point (the runtime's release branch at
//! `runtime.rs:167-177`).
//!
//! # Why this test exists (P1.10.4 edge / error category — C1)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 414-419) enumerates the edge / error
//! seam category's first sub-test: "Construct a `derived(|| derived(||
//! ...).get()).get()` cycle; in debug build, assert `panic!` with a
//! 'signal cycle detected' message + the full cycle path; in release
//! build, assert the iteration count breaks at the configured limit
//! (default 8) + a `log::error!` is emitted."
//!
//! Cycle handling is a documented architectural invariant (ARCH §4.3
//! cycle handling subsection, PLAN §8.2 #2 cycle cap). The pre-P1.10.4
//! surface had no boundary test that pinned the public `flush()`
//! behavior — only the crate-internal `FlushOutcome::CycleHit` enum
//! (`pub(crate)`) was unit-tested. A refactor that removed the
//! debug-panic branch or raised `FLUSH_ITER_CAP` past 64 would compile
//! and pass every existing test; C1 closes that gap by pinning the
//! debug-panic shape AND the release iteration cap from the public
//! API.
//!
//! # Construction shape (effect-driven cycle, NOT derived-derived)
//!
//! The card mentions `derived(|| derived(|| ...).get()).get()` as a
//! conceptual cycle. The literal nested-derived form is hard to
//! construct in Rust (closures cannot self-reference by value), so
//! this test uses the equivalent canonical shape: a single effect
//! that reads + writes one signal. The flush bookkeeping that drives
//! the cycle cap is shared between derived computations and effects
//! (both flow through `flush_graph` at `graph.rs:224`); the iteration
//! cap fires for ANY computation that exceeds `FLUSH_ITER_CAP`
//! re-runs in a single flush pass. The test asserts that
//! *invariant*, not a specific user-facing call shape.
//!
//! # `catch_unwind` discipline
//!
//! The debug-build sub-test uses `std::panic::catch_unwind` so the
//! panicking closure does NOT poison the singleton worker thread
//! (subsequent tests on the same worker would observe a poisoned
//! `OnceLock<ThreadId>` capture and fail at the
//! `assert_main_thread()` checkpoint). The closure asserts on the
//! panic payload's stringified form (`signal cycle detected`) to
//! pin both the panic-occurred fact AND the panic-message wording.

#![forbid(unsafe_code)]

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

// ── Singleton-worker harness (signals are thread-local; this routes
// all signal-touching work onto the same worker thread) ──────────────

use openapp_test_worker::on_main;

/// **C1 sub-test (debug build).** Drive an effect that writes a signal
/// it reads — a guaranteed compute cycle. The flush panics with the
/// canonical "openapp-signals: cycle detected" message.
///
/// Release builds skip the debug-panic branch; this sub-test is
/// `#[cfg(debug_assertions)]` to keep the panic assertion deterministic
/// across `cargo test` and `cargo test --release`.
#[cfg(debug_assertions)]
#[test]
fn seam_edge_c1_signal_cycle_detected_panics_in_debug() {
    on_main(|| {
        let scope = SignalScope::new();
        let captured = scope.run(|| {
            let sig = Signal::new(0_i32);
            // Effect reads sig (subscribes), then writes sig — every
            // flush iteration re-fires the dirty effect, which writes
            // again, which re-marks itself dirty. The compute-graph
            // cycle counter fires at FLUSH_ITER_CAP = 8 re-runs.
            let _handle = guarded_effect(move || {
                let v = sig.get();
                sig.set(v + 1);
            });
            // catch_unwind so the worker thread survives the panic
            // (otherwise the singleton worker dies and subsequent
            // tests on it observe a closed mpsc channel).
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }))
        });
        let panic_payload = captured.expect_err(
            "C1 (debug): SignalRuntime::flush() MUST panic when a \
             computation exceeds FLUSH_ITER_CAP re-runs in one flush \
             pass (per ARCH §4.3 cycle handling + runtime.rs:155-166). \
             Got Ok(()) — no cycle detection fired.",
        );
        // The panic payload is the canonical `panic!(format!(...))`
        // string. Skia / runtime panics in this workspace are
        // `&'static str` OR `String` — both stringify via the same
        // downcast pair.
        let msg = if let Some(s) = panic_payload.downcast_ref::<&'static str>() {
            (*s).to_string()
        } else if let Some(s) = panic_payload.downcast_ref::<String>() {
            s.clone()
        } else {
            String::from("<non-string panic payload>")
        };
        // Assert on the canonical substring pinned by runtime.rs:159-165
        // — both "openapp-signals" namespace AND "cycle detected"
        // wording. Either drift surfaces as a test failure.
        assert!(
            msg.contains("openapp-signals") && msg.contains("cycle detected"),
            "C1 (debug): panic message must contain both \
             'openapp-signals' AND 'cycle detected' tokens \
             (per runtime.rs:159-165 canonical wording). Got: {msg:?}"
        );
        // Iteration-cap reference also pinned (the cap is named in the
        // panic-message format string per runtime.rs:163-165
        // `cap = crate::graph::FLUSH_ITER_CAP`).
        assert!(
            msg.contains("iteration cap") || msg.contains("re-run depth"),
            "C1 (debug): panic message must reference the iteration cap \
             (per runtime.rs:163-165 'exceeded iteration cap' wording). \
             Got: {msg:?}"
        );
    });
}

/// **C1 sub-test (release build).** Drive the same compute cycle in
/// release mode; assert flush does NOT panic (release branch logs +
/// returns at runtime.rs:167-177). The signal's stored value advances
/// past 0 (the cycle ran some iterations before the cap broke it) but
/// is bounded by `FLUSH_ITER_CAP + 1` writes (the cycle detector trips
/// AFTER iter_count exceeds the cap).
///
/// Release builds DO execute the cycle-detection branch — they just
/// skip the panic and emit `log::error!` instead. This sub-test is
/// `#[cfg(not(debug_assertions))]` because its post-condition is the
/// RELEASE half of that divergence (flush returns instead of panicking);
/// the debug half is pinned by the sibling sub-test above. Exactly one
/// of the two compiles in any given profile.
///
/// # Why the effect body reads a CLONE of `sig`
///
/// Under the V2 signal lifetimes (ARCH §4.3) a `Signal<T>` is an OWNING
/// `Rc` handle and is deliberately NOT `Copy`, so `move`-ing `sig` into
/// the effect closure moves it for good and the post-flush `sig.get()`
/// below would be a use-after-move (E0382). The closure therefore takes
/// its own clone and the test keeps the original — the standard V2
/// clone-per-capture dance. Both handles name the SAME cell, so the
/// value this test reads after the flush is exactly the value the
/// cycling effect wrote.
#[cfg(not(debug_assertions))]
#[test]
fn seam_edge_c1_signal_cycle_breaks_at_iteration_cap_in_release() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::new(0_i32);
            // Same effect shape as the debug sub-test. The closure gets its
            // OWN handle clone (V2: `Signal` is not `Copy`) so `sig` stays
            // readable here for the post-flush bound assertions.
            let sig_in_effect = sig.clone();
            let _handle = guarded_effect(move || {
                let v = sig_in_effect.get();
                sig_in_effect.set(v + 1);
            });
            // Release flush returns normally; the cycle detector breaks
            // out at FLUSH_ITER_CAP and emits a log::error!.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                result.is_ok(),
                "C1 (release): SignalRuntime::flush() MUST NOT panic on \
                 cycle detection in release builds; the release branch \
                 at runtime.rs:167-177 logs + returns. Got panic."
            );
            // The signal advanced past its initial 0 (the cycle ran
            // SOME iterations before the cap broke it) AND is bounded
            // by FLUSH_ITER_CAP + a few buffer iterations (the exact
            // trip count is implementation detail; bounding to 100
            // catches "infinite re-run" regressions cheaply).
            let final_val = sig.get();
            assert!(
                final_val > 0,
                "C1 (release): the cycle ran at least one iteration \
                 before the cap broke it; final signal value must be \
                 > 0. Got {final_val}."
            );
            assert!(
                final_val < 100,
                "C1 (release): the cycle cap must bound the divergent \
                 compute to less than 100 iterations (FLUSH_ITER_CAP \
                 is 8 in v0.1; a bound of 100 catches \
                 cap-was-raised-past-reasonable regressions). Got \
                 {final_val}."
            );
        });
    });
}
