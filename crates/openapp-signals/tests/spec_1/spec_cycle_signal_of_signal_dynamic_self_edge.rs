//! SPEC — §4.3 cycle detection — P4.14.1 Deliverable #4. **GREEN today
//! (intended-behavior pin).**
//!
//! # What this pins
//!
//! A **derived-only DYNAMIC cycle with NO in-closure write** must still
//! trip the iteration cap. The cycle is constructed *without* any effect
//! and *without* the derived closure ever calling `Signal::set` — the only
//! write is the framework's own memoizing write-back of the derived's
//! output (`derived.rs:79` → `write_derived_memoized`, `signal.rs:605`).
//! The self-edge is routed through a `Signal<Option<Signal<i64>>>`
//! indirection: the derived's OWN output signal is placed back into its own
//! read set, so each recompute reads its prior output and adds 1.
//!
//! This is the exact construction ARCH §4.3's cycle-detection paragraph
//! (`docs/ARCHITECTURE.md:1653`) enumerates verbatim: "...or `Signal`-of-
//! `Signal` indirection that dynamically routes a derived into reading its
//! own output." Dep sets are rebuilt per run (`graph.rs` `run_computation`,
//! `graph.rs:489`-on, clears + re-records the dep set each pass), so the
//! self-edge — invisible at construction time when `slot == None` — forms
//! only after `slot` is pointed at the derived's output. The supported
//! per-run-resubscribe mechanism is the same one
//! `seam_p3_2_derived_resubscribes_on_inner_signal.rs` pins for the
//! signal-of-signal pattern.
//!
//! # Construction (no effect, no in-closure write)
//!
//! ```text
//!   slot : Signal<Option<Signal<i64>>>   // initially None
//!   d = derived(|| match slot.get() {
//!           Some(inner) => inner.get() + 1,   // reads its OWN output once
//!           None        => 0,                 //   slot points at d
//!       });
//!   // first flush: slot is None → d == 0, subscribes only to `slot`.
//!   slot.set(Some(d));                    // route d's output into its read set
//!   // second flush: d now reads its own output; the value strictly grows
//!   //   (0 → 1 → 2 → …), so the §4.3 S4-G4 memo gate (signal.rs:620,
//!   //   `*old == new_value`) can NEVER compare-equal and stop it →
//!   //   genuine non-converging DYNAMIC self-cycle → cap trips.
//! ```
//!
//! The strictly-growing value is load-bearing: it defeats the S4-G4 memo
//! gate, so the only thing that can halt the loop is the per-computation
//! iteration cap (`FLUSH_ITER_CAP = 8`, `graph.rs:109`), checked on the
//! DERIVED arm at `graph.rs:396-397`.
//!
//! # Why GREEN today AND why it must STAY GREEN through P4.14.2
//!
//! Today the derived-arm cap (`graph.rs:396-397`) trips on the 9th re-run
//! and `SignalRuntime::flush` debug-`panic!`s with "cycle detected"
//! (`runtime.rs:160-166`). This is the *correct* behavior per ARCH §4.3:
//! a true dynamic cycle (NOT an acyclic graph misclassified — S4-G2's
//! corollary at `:1649` says a derived-only *acyclic* graph never reports a
//! cycle, but THIS graph is genuinely cyclic, with a real self-edge that
//! never quiesces). The P4.14.2 flush rewrite (Kahn-ordered rounds + the
//! `ComputationCell` output back-link) reorders *acyclic* convergence so it
//! consumes no re-run budget — but a genuine self-re-dirtying dynamic cycle
//! like this one MUST keep tripping the cap. This pin is the guardrail that
//! the rewrite does not "optimize away" cycle detection for the no-effect,
//! no-in-closure-write construction (the construction class the rewrite is
//! most likely to mishandle, since it has no effect arm and no literal
//! `.set()` in the closure to flag).
//!
//! # Band-aid-immunity (AP#15)
//!
//! The load-bearing observable is the GENUINE downstream spec effect: the
//! debug `flush()` panics, AND the body ran a BOUNDED, genuinely-multi-run
//! number of times. The run count is an ordered `Rc<RefCell<Vec<i64>>>`
//! the derived closure pushes into on each recompute, cloned OUT of the
//! `flush()` closure so it survives the panic-unwind. The caught-panic
//! "cycle detected" substring is corroborating, not load-bearing — a fake
//! that returned a sentinel instead of driving the real flush could not
//! produce a non-converging strictly-growing run sequence.
//!
//! # AP#9 — concrete mutation that flips this RED
//!
//! Delete (or neuter) the DERIVED-arm cap check at `graph.rs:396-397`:
//!
//! ```text
//!     cell.iter_count += 1;
//!     if cell.iter_count > FLUSH_ITER_CAP {           // ← remove this guard
//!         return FlushOutcome::CycleHit { node: comp };
//!     }
//! ```
//!
//! With the derived-arm guard gone, the strictly-growing self-cycle never
//! terminates — the inner fixed-point loop (`graph.rs:371-417`) re-marks
//! `d` dirty every pass forever and the flush HANGS. This witness is built
//! against that mutation with the bounded-runs harness shape from
//! `harden_flush-coalesce-cycles_cycle_cap_debug_bounded_reruns.rs`: the
//! `runs <= 2 * CAP_MIRROR` upper bound means a hang manifests (under
//! `--test-threads=1`) as the suite never returning rather than a clean RED
//! assertion — but the mutation IS detected (the GREEN pin can no longer be
//! satisfied). The lower bound `runs > 2` + the panic assertion guard the
//! complementary direction: a mutation that made the cap trip on the FIRST
//! re-run (too eager) would push `runs` to 1 and the `runs > 2` assertion
//! turns this RED, catching a false-cycle regression. Both directions are
//! pinned.
//!
//! # Profile split
//!
//! Debug: the cyclic flush `panic!`s with "cycle detected"; we catch it and
//! assert boundedness. Release: the flush returns (the runtime
//! `log::error!`s and breaks at the cap — `runtime.rs:171-177`) and we
//! assert the same boundedness. The two arms are cfg-mutually-exclusive,
//! mirroring W4/W5 and the W-A1 3-node-cycle witness.
//!
//! # Registry / doctrine
//!
//! Registry: `docs/build/phase4.14/INDEX.md` (P4.14.1 Deliverable #4).
//! This is a GREEN intended-behavior pin, NOT a RED witness: it carries no
//! `//! INTENTIONAL RED` banner because it is EXPECTED TO PASS today and to
//! KEEP passing through P4.14.2. It must NOT be `#[ignore]`'d or deleted —
//! it is the regression guard that P4.14.2's flush rewrite preserves cycle
//! detection for the dynamic-self-edge construction.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

// `slot` is `Signal<Option<Signal<i64>>>`. A signal handle is `Debug` (it
// prints its identity and reads nothing), so the write below is the
// value-carrying inherent `Signal::<T: Debug>::set`; its trace payload names
// the inner handle, which this test never reads.
use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `FLUSH_ITER_CAP` is `pub(crate)`; the test mirrors its value. The upper
/// bound `runs <= 2 * CAP_MIRROR` keeps the bounded-runs harness robust to
/// the exact off-by-one of the bump/check ordering while still proving the
/// cap halts the loop (not 1, not ∞).
const CAP_MIRROR: usize = 8;

/// Build the dynamic self-edge cycle and drive one cap-tripping flush.
///
/// Returns `(runs, panicked, msg)`:
/// - `runs`: how many times the derived closure recomputed under the
///   self-edge flush (registration + None-phase runs are cleared first).
/// - `panicked`: whether the debug `flush()` panicked (debug arm only).
/// - `msg`: the caught panic message (corroborating substring check).
///
/// In the release arm `panicked`/`msg` are unused (the flush returns).
fn drive_self_edge_cycle() -> (usize, bool, Option<String>) {
    on_main(|| {
        let scope = SignalScope::new();
        // The run-count spy is cloned OUT of the scope/flush closure so it
        // survives the debug panic-unwind (AP#15: the count is the
        // load-bearing observable).
        let runs: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        let (panicked, msg) = scope.run(|| {
            // The indirection cell. Initially `None`, so the derived's
            // first run has NO self-edge — it subscribes only to `slot`.
            let slot: Signal<Option<ReadSignal<i64>>> = Signal::new_shared_payload(None);

            let spy = Rc::clone(&runs);
            // Derived-only. NO effect. NO `.set()` inside the closure — the
            // ONLY write is the framework's memoizing write-back of the
            // returned value. Reads its OWN output via the `slot`
            // indirection once `slot` points at it.
            let d: ReadSignal<i64> = derived({
                let slot = slot.clone();
                move || {
                    let v = match slot.get() {
                        Some(inner) => inner.get() + 1,
                        None => 0,
                    };
                    spy.borrow_mut().push(v);
                    v
                }
            });

            // First flush: `slot == None`, so `d` converges to 0 and its
            // dep set is just `{slot}`. No self-edge yet.
            SignalRuntime::flush();
            debug_assert_eq!(
                d.peek(),
                0,
                "registration phase: with slot == None the derived is 0"
            );

            // Discard the registration / None-phase run markers so `runs`
            // counts ONLY the self-edge recomputes.
            runs.borrow_mut().clear();

            // Route the derived's OWN output back into its read set, a
            // `Signal<Option<Signal<i64>>>` write. On the next flush `d` re-runs
            // (slot changed), now reads `Some(d).get() + 1`, and the
            // strictly-growing value re-dirties `d` every pass → genuine
            // dynamic self-cycle.
            slot.set(Some(d));

            // Debug: the cyclic flush panics on the derived-arm cap
            // overflow (graph.rs:396-397). Catch it; the count survives the
            // unwind via `runs_out`.
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            let msg = caught.as_ref().err().map(|e| {
                e.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default()
            });
            (caught.is_err(), msg)
        });

        let len = runs_out.borrow().len();
        (len, panicked, msg)
    })
}

/// DEBUG — the no-effect, no-in-closure-write dynamic self-edge cycle
/// panics with "cycle detected" AND the derived body ran a bounded
/// (`> 2`, `<= 2*CAP`) number of times.
#[cfg(debug_assertions)]
#[test]
fn signal_of_signal_dynamic_self_edge_debug_panics_bounded() {
    let (runs, panicked, msg) = drive_self_edge_cycle();

    // The dynamic self-cycle was detected (debug panic fired).
    assert!(
        panicked,
        "DEBUG: the no-effect dynamic self-edge cycle MUST panic on cap \
         overflow — cycle detection must survive the P4.14.2 rewrite for \
         the no-in-closure-write construction (ARCH §4.3:1653)."
    );
    // Corroborating (NOT load-bearing): the panic names the cycle.
    assert!(
        msg.as_deref().unwrap_or("").contains("cycle detected"),
        "DEBUG: the cycle panic SHOULD carry the \"cycle detected\" \
         diagnostic; got {:?}.",
        msg
    );

    // LOAD-BEARING (lower bound): the derived body ran MORE than twice — a
    // real multi-round strictly-growing self-cycle, not a single no-op
    // recompute. A mutation that made the cap fire too eagerly (false
    // cycle) would push this to ~1 and turn the test RED.
    assert!(
        runs > 2,
        "DEBUG (LOAD-BEARING): the self-edge derived MUST recompute more \
         than twice — a genuine non-converging dynamic cycle. Observed \
         {runs} recomputes."
    );
    // LOAD-BEARING (upper bound): the body ran a BOUNDED number of times
    // (~FLUSH_ITER_CAP), proving the cap halted the loop. The AP#9
    // mutation (deleting the derived-arm cap, graph.rs:396-397) makes this
    // loop never terminate; under --test-threads=1 the hang is the
    // detection.
    assert!(
        runs <= 2 * CAP_MIRROR,
        "DEBUG (LOAD-BEARING): the self-edge derived MUST recompute a \
         BOUNDED number of times (~FLUSH_ITER_CAP = {CAP_MIRROR}), proving \
         the cap halts the dynamic cycle. Observed {runs} recomputes. \
         Deleting the derived-arm cap (graph.rs:396-397) makes this hang."
    );
}

/// RELEASE — the same dynamic self-edge cycle TERMINATES (no panic; the
/// runtime logs + breaks at the cap) and the derived body ran a bounded
/// (`> 2`, `<= 2*CAP`) number of times.
#[cfg(not(debug_assertions))]
#[test]
fn signal_of_signal_dynamic_self_edge_release_terminates_bounded() {
    let (runs, _panicked, _msg) = drive_self_edge_cycle();

    assert!(
        runs > 2,
        "RELEASE (LOAD-BEARING): the self-edge derived MUST recompute more \
         than twice — a genuine non-converging dynamic cycle. Observed \
         {runs}."
    );
    assert!(
        runs <= 2 * CAP_MIRROR,
        "RELEASE (LOAD-BEARING): the self-edge derived MUST terminate \
         bounded (~FLUSH_ITER_CAP = {CAP_MIRROR}) — the runtime breaks at \
         the cap and logs. Observed {runs}."
    );
}
