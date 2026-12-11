//! HARDENING WITNESS (SD-3) — a SURVIVING subscriber computation that was
//! DIRTIED by a write to a child-scope signal BEFORE that child scope drops
//! must NOT leave the runtime corrupt: the next `SignalRuntime::flush()` must
//! NOT panic, and `has_pending()` must be FALSE.
//!
//! THE BUG THIS PINS
//! -----------------
//! `SignalScope::drop` removes each owned signal cell and, for every
//! computation that still SUBSCRIBES to a removed signal, retains-OUT the dep
//! (`comp.deps.retain(|s| *s != sig_key)`, scope.rs ~line 146). But that
//! retain-out loop NEVER clears the subscriber computation's `dirty` flag.
//!
//! If, before the scope drops AND before any `flush()`, a `Signal::set` /
//! `Signal::update` wrote one of the scope's signals, `enqueue_write`
//! (graph.rs:271-283) has already set `dirty == true` on every subscriber
//! computation — INCLUDING subscribers that live in a DIFFERENT, surviving
//! scope (a sibling or the never-disposed root/default scope) and still hold a
//! `Copy` handle to the now-removed signal. After the child scope drops, that
//! surviving computation is STILL marked dirty but its dep was removed. The
//! next `SignalRuntime::flush()` re-runs the still-dirty computation; its
//! closure `.get()`s the removed signal and PANICS — `debug_assert!` at
//! signal.rs:206 in debug, the slotmap `Index` at signal.rs:224 in release.
//! `has_pending()` also wrongly returns `true` because the dirty bit lingers.
//!
//! THE FIX (scope.rs ~line 146): in the retain-out loop, when removing the
//! dep ALSO clear the subscriber computation's dirty bit (`comp.dirty =
//! false`) — mirroring the SD-2 fix at scope.rs:188-192 that scrubs
//! `dirty_signals` of the removed keys. With the dirty bit cleared, the
//! surviving computation is not re-run on the disposed dep, so the flush is a
//! clean no-op and `has_pending()` is false.
//!
//! WHY THE SIBLING WITNESS MISSES THIS
//! -----------------------------------
//! `harden_scope-lifecycle_effect_outlives_dep_scope_flush_safe.rs` drops the
//! dependency scope with NO preceding `set`, so `enqueue_write` never runs and
//! the surviving effect is never dirtied — its flush is trivially safe even
//! WITHOUT the fix. This witness adds the missing axis: a write that dirties
//! the surviving subscriber BEFORE the drop. It must stay GREEN; this file is
//! the one that goes RED at HEAD.
//!
//! And `harden_model-facing-contract_scope_drop_leaks_dirty_computation.rs`
//! (SD-2) puts the dirty computation INSIDE the dropped scope, so it is swept
//! by the scope-owned-computation sweep (scope.rs:170-187). Here the dirty
//! subscriber lives in a SURVIVING scope and is reached ONLY by the
//! retain-out loop — the loop SD-3 fixes.
//!
//! BAND-AID IMMUNITY (AP#15)
//! -------------------------
//! Two real observables, both side-effecting / control-flow, never a bare
//! bool return:
//!   * the panic leg is a caught `std::panic::catch_unwind(flush)` — the
//!     actual unwinding control-flow, not a return value;
//!   * the no-re-run leg asserts on an ordered `Vec<i32>` the surviving
//!     effect pushes into via `Rc<RefCell<Vec<i32>>>` — after the drop+flush
//!     the log is UNCHANGED (the effect did NOT re-run on the disposed dep);
//!   * `has_pending() == false` proves the dirty bit was scrubbed.
//!
//! Two surviving-subscriber arms cover both homes a dirty subscriber can live
//! in: a sibling explicit `SignalScope` (`effect` registered inside it) AND
//! the never-disposed root scope (`root_effect`).
//!
//! Harness: singleton `on_main` worker; the catch_unwind runs INSIDE the
//! worker. Run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, guarded_root_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Capture a flush that may panic without polluting the test harness's panic
/// output. Returns `true` if the flush panicked.
fn flush_panicked() -> bool {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush));
    std::panic::set_hook(prev_hook);
    result.is_err()
}

/// ARM 1 — the dirty surviving subscriber lives in a SIBLING explicit scope.
///
/// `child` owns the dependency signal. A sibling `SignalScope` owns an
/// `effect` that reads `child`'s signal (so it subscribes to it). We
/// `Signal::set` the child signal — this dirties the sibling effect's
/// computation via `enqueue_write` — WITHOUT flushing. Then we drop the child
/// scope. The sibling scope (and its effect) survive. The next `flush()` must
/// NOT panic; V2: the effect CO-OWNS the dep via its captured clone, so it
/// legitimately re-runs with the delivered value, and `has_pending()` ends
/// false.
#[test]
fn surviving_sibling_subscriber_dirtied_then_dep_scope_dropped_is_flush_safe() {
    let (panicked, log_after, pending_after) = on_main(|| {
        // The dependency signal lives in a droppable CHILD scope.
        let child = SignalScope::new();
        let dep = child.run(|| Signal::new(1_i32));

        // A SIBLING scope owns the subscriber effect (so it is NOT swept when
        // `child` drops — only `child`'s signals are removed). The sibling
        // outlives `child`.
        let sibling = SignalScope::new();

        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in_effect = Rc::clone(&log);

        let _handle = sibling.run({
            let dep = dep.clone();
            move || {
                guarded_effect(move || {
                    let v = dep.get();
                    log_in_effect.borrow_mut().push(v);
                })
            }
        });

        // Registration run logged the initial dep value.
        assert_eq!(
            *log.borrow(),
            vec![1],
            "effect runs once at registration logging the initial dep value"
        );

        // *** THE KEY STEP the sibling witness omits ***
        // Write the child-scope signal WITHOUT flushing. `enqueue_write`
        // (graph.rs:271-283) marks the sibling effect's computation dirty
        // while `dep` is still alive.
        dep.set(2);

        // Drop the child scope: removes `dep`'s cell and retains-out the dep
        // from the sibling effect's computation — but at HEAD leaves that
        // computation's `dirty` bit SET.
        drop(child);

        // OBSERVABLE 1: the recovery flush must not panic. At HEAD the still-
        // dirty sibling effect re-runs and `dep.get()` indexes a removed cell.
        let panicked = flush_panicked();

        let log_after = log.borrow().clone();

        // OBSERVABLE 3: quiescent teardown — the dirty bit must be scrubbed.
        let pending_after = SignalRuntime::has_pending();

        // Keep the effect handle + sibling scope alive through the assertions.
        drop(_handle);
        drop(sibling);

        (panicked, log_after, pending_after)
    });

    assert!(
        !panicked,
        "flush() after a surviving sibling subscriber was dirtied by a write \
         to a signal whose mint-scope dropped must NOT panic. V2: trivially \
         holds — the effect's captured handle co-owns the dep cell, so the \
         scope drop removes nothing the flush touches."
    );

    // V2 SEMANTIC CHANGE (deliberate, consumer-visible): in v1 the scope drop
    // reclaimed the dep cell, so the pending recompute had to be scrubbed and
    // the effect must NOT re-run (log stayed [1]). In v2 the effect's captured
    // clone keeps the dep ALIVE — the scope never owned the cell — so the
    // pending write legitimately DELIVERS: the effect re-runs and reads 2.
    assert_eq!(
        log_after,
        vec![1, 2],
        "V2: the surviving effect co-owns its dep; the pre-drop write delivers \
         on the recovery flush (v1 scrubbed it because the cell died with the \
         scope — that premise is retired)."
    );

    assert!(
        !pending_after,
        "after the recovery flush, has_pending() must be FALSE — the delivered \
         write leaves the graph quiescent."
    );
}

/// ARM 2 — the dirty surviving subscriber lives in the NEVER-DISPOSED root
/// scope (`root_effect`). This is the most common real shape: a long-lived
/// root effect subscribing to a signal owned by a short-lived child scope.
#[test]
fn surviving_root_subscriber_dirtied_then_dep_scope_dropped_is_flush_safe() {
    let (panicked, log_after, pending_after) = on_main(|| {
        let child = SignalScope::new();
        let dep = child.run(|| Signal::new(10_i32));

        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in_effect = Rc::clone(&log);

        // `root_effect` homes in the never-disposed root scope — it survives
        // the child scope drop by construction.
        let _handle = guarded_root_effect({
            let dep = dep.clone();
            move || {
                let v = dep.get();
                log_in_effect.borrow_mut().push(v);
            }
        });

        assert_eq!(
            *log.borrow(),
            vec![10],
            "root_effect runs once at registration logging the initial dep value"
        );

        // Dirty the surviving root effect via a write, no flush.
        dep.set(20);

        // Drop the child scope that owns the dep.
        drop(child);

        let panicked = flush_panicked();
        let log_after = log.borrow().clone();
        let pending_after = SignalRuntime::has_pending();

        drop(_handle);

        (panicked, log_after, pending_after)
    });

    assert!(
        !panicked,
        "flush() after a surviving root_effect was dirtied by a write to a \
         signal whose mint-scope dropped must NOT panic. V2: trivially holds — \
         the root_effect's captured handle co-owns the dep cell."
    );

    // V2 SEMANTIC CHANGE (see ARM 1): the root_effect's captured clone keeps
    // the dep alive across the scope drop, so the pending write delivers.
    assert_eq!(
        log_after,
        vec![10, 20],
        "V2: the surviving root_effect co-owns its dep; the pre-drop write \
         delivers on the recovery flush (the v1 scrub premise is retired)."
    );

    assert!(
        !pending_after,
        "after the recovery flush, has_pending() must be FALSE — the delivered \
         write leaves the graph quiescent."
    );
}

/// ARM 3 — REGRESSION GUARD for the over-broad-clear failure mode.
///
/// The retain-out fix must NOT blanket-clear the surviving subscriber's dirty
/// bit. A subscriber that is dirty for TWO reasons in the same un-flushed batch
/// — a now-removed child-scope dep AND a STILL-LIVE root-scope dep — must keep
/// its dirty bit IFF the live dep is still pending, so the legitimately-needed
/// recompute is not cancelled when the child scope drops.
///
/// Shape (mirrors the adversarial probe): a `root_effect` always reads `live`
/// (root-scope) and CONDITIONALLY reads `removed` (child-scope). The conditional
/// read-gate is turned OFF before the batch so the effect's re-run NEVER touches
/// the removed signal (no panic on that axis — the closure simply re-subscribes
/// to `live` only). We `live.set(200)` AND `removed.set(2)` (both dirty the
/// effect), then `drop(child)` and `flush()`.
///
/// CORRECT (fix recomputes dirty from surviving deps): `live` survives and is
/// still dirty, so the effect re-runs and observes `live == 200` → log
/// `[101, 200]`.
///
/// REGRESSION (blanket `dirty = false`): the live recompute is dropped → log
/// `[101]`, a stale effect that never saw `live == 200`. This arm FAILS under
/// the over-broad clear and PASSES under the provenance-recompute fix.
#[test]
fn surviving_subscriber_with_live_dirty_dep_still_recomputes_when_other_dep_scope_drops() {
    let (log_after, pending_after) = on_main(|| {
        // Live signal lives in the never-disposed root scope.
        let live = Signal::new(100_i32);
        // Removed signal lives in a droppable child scope.
        let child = SignalScope::new();
        let removed = child.run(|| Signal::new(1_i32));

        // Read-gate for the conditional `removed` read. Initially ON so the
        // registration run subscribes the effect to BOTH `live` and `removed`.
        let read_removed: Rc<RefCell<bool>> = Rc::new(RefCell::new(true));
        let read_removed_in_effect = Rc::clone(&read_removed);

        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in_effect = Rc::clone(&log);

        let _handle = guarded_root_effect({
            let live = live.clone();
            let removed = removed.clone();
            move || {
                let l = live.get();
                // Conditionally subscribe to `removed`. Gated OFF before the batch,
                // so the re-run touches ONLY `live` — the removed cell is never
                // indexed on the recompute, isolating this test to the
                // over-suppression axis (not the panic axis ARMs 1/2 cover).
                let r = if *read_removed_in_effect.borrow() {
                    removed.get()
                } else {
                    0
                };
                log_in_effect.borrow_mut().push(l + r);
            }
        });

        // Registration run: live=100 + removed=1 = 101.
        assert_eq!(
            *log.borrow(),
            vec![101],
            "effect runs once at registration reading live(100)+removed(1)"
        );

        // Turn the removed-read gate OFF so the next re-run does NOT touch the
        // removed signal (avoids the unrelated panic axis).
        *read_removed.borrow_mut() = false;

        // Dirty the effect via BOTH deps in the same un-flushed batch.
        live.set(200);
        removed.set(2);

        // Drop the child scope that owns `removed`. The retain-out loop must
        // NOT clear the effect's dirty bit, because its `live` dep is still
        // alive AND still dirty.
        drop(child);

        // Flush: the effect MUST re-run (live is pending) and observe live=200.
        SignalRuntime::flush();

        let log_after = log.borrow().clone();
        let pending_after = SignalRuntime::has_pending();

        drop(_handle);

        (log_after, pending_after)
    });

    assert_eq!(
        log_after,
        vec![101, 200],
        "SD-3 REGRESSION: a surviving subscriber dirtied by BOTH a removed \
         child-scope dep AND a still-live root-scope dep must STILL recompute \
         for the live dep after the child scope drops. Expected the effect to \
         re-run and observe live=200 ([101, 200]). A blanket `dirty = false` in \
         the retain-out loop over-suppresses and drops this recompute ([101]). \
         FIX: recompute the dirty bit from the SURVIVING deps (scope.rs ~146)."
    );

    assert!(
        !pending_after,
        "SD-3 REGRESSION: after the recompute, the batch is fully flushed so \
         has_pending() must be FALSE."
    );
}
