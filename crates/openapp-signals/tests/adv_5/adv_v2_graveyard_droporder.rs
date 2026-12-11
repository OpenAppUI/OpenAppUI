//! ADVERSARIAL — V2 graveyard & hostile drop points.
//!
//! Lens: drop the LAST handle to a cell at every place the runtime does NOT
//! control, and try to make the deferred-reclaim machinery misbehave — panic
//! on a re-entrant borrow, leave dirty-queue residue that resurrects a dead
//! cell, cancel a recompute it should keep, keep one it should cancel, lose a
//! cascade batch, or leak.
//!
//! These are attacks, not confirmations. Every test asserts a SPECIFIC
//! expected-correct observable (counts, values, run tallies, `has_pending`),
//! never merely "it didn't crash" unless not-crashing IS the contract
//! (`SignalToken::drop` is documented as safe to run anywhere).
//!
//! Companion to `v2_ownership_witnesses.rs`, which pins the happy-path
//! contract; this file tries to break it.

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{
    derived, effect, guarded_effect, Signal, SignalRuntime, SignalScope, SignalSetFallback,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (the house
// idiom; copied verbatim from `v2_ownership_witnesses.rs`).
// =========================================================================

use openapp_test_worker::on_main;

/// Quiesce the shared runtime (sibling-test residue) and return the settled
/// cell count. Every test baselines against this so a leak elsewhere in the
/// binary shifts the origin rather than corrupting a delta.
fn quiesce() -> usize {
    SignalRuntime::flush();
    SignalRuntime::drain_graveyard();
    SignalRuntime::signal_count()
}

// =========================================================================
// Shared hostile payload shapes.
// =========================================================================

/// Ownership chain link: a payload that owns the ONLY handle to the next
/// cell. `!Send` by construction → escape-hatch territory, which is exactly
/// the drop-cascade surface under attack.
///
/// The `Next` payload is never *read* — owning the handle (and releasing it on
/// drop) IS the whole point, so silence the field-never-read lint.
#[allow(dead_code)]
enum Link {
    End,
    Next(Signal<Link>),
}

/// Build a `depth`-long ownership chain and return the head handle. Every
/// link but the tail is written via `set` (so, absent a flush, every one of
/// them also carries a `dirty_signals` entry — the interleave attack).
fn build_chain(depth: usize) -> Signal<Link> {
    let mut head: Signal<Link> = Signal::new_shared_payload(Link::End);
    for _ in 1..depth {
        let link: Signal<Link> = Signal::new_shared_payload(Link::End);
        link.set(Link::Next(head));
        head = link;
    }
    head
}

/// Payload whose `Drop` releases another cell's last handle AND re-enters the
/// drain. `!Send` (owns a handle + an `Rc`) → `new_shared_payload` only.
struct ReentrantDrainOnDrop {
    inner: Option<Signal<i32>>,
    saw_drop: Rc<Cell<bool>>,
}

impl Drop for ReentrantDrainOnDrop {
    fn drop(&mut self) {
        // Releases the last handle to `inner` — this runs INSIDE the outer
        // drain's `dispose_signal_cell` (after its graph borrow released).
        drop(self.inner.take());
        // …and then re-enters the drain from inside the drain.
        SignalRuntime::drain_graveyard();
        self.saw_drop.set(true);
    }
}

/// Payload whose `Drop` re-enters a FULL flush (graph mutation, effect
/// execution) from inside the drain.
struct FlushOnDrop {
    saw_drop: Rc<Cell<bool>>,
}

impl Drop for FlushOnDrop {
    fn drop(&mut self) {
        SignalRuntime::flush();
        self.saw_drop.set(true);
    }
}

/// Payload whose `Drop` panics — the mid-batch casualty.
struct BoomOnDrop {
    boom: bool,
}

impl Drop for BoomOnDrop {
    fn drop(&mut self) {
        if self.boom {
            panic!("adv-graveyard: deliberate payload-drop panic");
        }
    }
}

// =========================================================================
// 1. Hostile drop point: inside an EFFECT body, mid-flush.
// =========================================================================

/// The last handle to a cell is released from inside an effect body while the
/// flush is running. Expected-correct: the flush completes, and the flush's
/// OWN trailing drain (no extra `drain_graveyard` call) reclaims the casualty.
#[test]
fn g01_effect_body_drops_last_handle_midflush_reclaimed_by_that_flush() {
    on_main(|| {
        let baseline = quiesce();

        let trigger = Signal::new(0_i32);
        // The stash holds the ONLY handle to the victim — the effect body can
        // therefore make its drop the LAST one.
        let stash: Rc<RefCell<Option<Signal<i32>>>> =
            Rc::new(RefCell::new(Some(Signal::new(99_i32))));
        let runs = Rc::new(Cell::new(0_u32));

        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "trigger + victim minted"
        );

        let handle = {
            let trigger = trigger.clone();
            let stash = Rc::clone(&stash);
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let n = trigger.get();
                runs.set(runs.get() + 1);
                if n > 0 {
                    // LAST handle released mid-flush, inside a user closure
                    // the runtime invoked. The token's Drop is a TLS push;
                    // nothing may re-enter the graph here.
                    drop(stash.borrow_mut().take());
                }
            })
        };
        SignalRuntime::flush();
        assert_eq!(runs.get(), 1, "effect ran once at registration");
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "no reclaim yet — the victim handle is still stashed"
        );

        trigger.set(1);
        SignalRuntime::flush();

        assert_eq!(
            runs.get(),
            2,
            "the trigger write re-ran the effect exactly once"
        );
        assert!(stash.borrow().is_none(), "the effect released the victim");
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "flush's own trailing drain reclaimed the mid-flush casualty \
             (only `trigger` survives) — no explicit drain_graveyard needed"
        );
        assert_eq!(trigger.peek(), 1, "the surviving cell is intact");
        assert!(!SignalRuntime::has_pending(), "quiescent after the flush");

        drop(handle);
        drop(trigger);
        assert_eq!(quiesce(), baseline, "full teardown reclaims everything");
    });
}

// =========================================================================
// 2. Dirty-queue pressure: write, then drop the last handle BEFORE the flush.
// =========================================================================

/// `set` enqueues the cell on `dirty_signals`; the last handle then drops
/// before any flush. Expected-correct: the pending write neither resurrects
/// the cell nor panics a later flush, and the drain SCRUBS the dirty entry so
/// `has_pending()` goes false.
#[test]
fn g02_write_then_drop_last_handle_before_flush_scrubs_the_dirty_entry() {
    on_main(|| {
        let baseline = quiesce();
        assert!(!SignalRuntime::has_pending(), "precondition: quiescent");

        let s = Signal::new(0_i32);
        let key = s.id_for_test_support();
        s.set(1);

        assert!(
            SignalRuntime::has_pending(),
            "the write is pending before the flush"
        );
        assert!(
            SignalRuntime::dirty_signals_detail_for_test()
                .iter()
                .any(|(k, _, _)| *k == key),
            "the written cell is queued dirty"
        );

        drop(s);
        // Pre-drain the cell is still present AND still queued dirty — the
        // documented graveyard window.
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "graveyard window: the cell outlives its last handle until the drain"
        );

        SignalRuntime::drain_graveyard();

        assert_eq!(SignalRuntime::signal_count(), baseline, "cell reclaimed");
        assert!(
            !SignalRuntime::dirty_signals_detail_for_test()
                .iter()
                .any(|(k, _, _)| *k == key),
            "the dirty entry for the reclaimed cell was scrubbed"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "an orphaned pending write must not keep the runtime awake"
        );

        // And the next flush must be a clean no-op, not a panic on a dangling
        // dirty key.
        SignalRuntime::flush();
        assert_eq!(SignalRuntime::signal_count(), baseline);
        assert!(!SignalRuntime::has_pending());
    });
}

// =========================================================================
// 3. Dirty-queue pressure with a SUBSCRIBER: the orphaned recompute.
// =========================================================================

/// A live effect subscribes to a cell it does NOT own a handle to. The cell is
/// written (dirtying the effect), then its last handle drops. Expected-correct:
/// the drain cancels the now-meaningless recompute (the write is unobservable —
/// nothing can read the cell) WITHOUT over-suppressing, and the effect never
/// re-runs against a reclaimed dep.
#[test]
fn g03_orphaned_subscriber_recompute_is_cancelled_not_resurrected() {
    on_main(|| {
        let baseline = quiesce();

        let stash: Rc<RefCell<Option<Signal<i32>>>> =
            Rc::new(RefCell::new(Some(Signal::new(10_i32))));
        let runs = Rc::new(Cell::new(0_u32));
        let seen = Rc::new(Cell::new(-1_i32));

        let handle = {
            let stash = Rc::clone(&stash);
            let runs = Rc::clone(&runs);
            let seen = Rc::clone(&seen);
            guarded_effect(move || {
                runs.set(runs.get() + 1);
                // Subscribe WITHOUT co-owning: the read goes through the
                // stash, so the effect holds no handle of its own.
                if let Some(v) = stash.borrow().as_ref() {
                    seen.set(v.get());
                }
            })
        };
        SignalRuntime::flush();
        assert_eq!(runs.get(), 1, "registration run");
        assert_eq!(seen.get(), 10, "the effect observed the dep");

        // Write → the effect is now dirty and the cell is queued.
        stash.borrow().as_ref().expect("still stashed").set(77);
        assert!(
            SignalRuntime::has_pending(),
            "the write dirtied the subscriber"
        );

        // …and NOW the last handle drops, before the flush that would have
        // delivered the write.
        drop(stash.borrow_mut().take());
        SignalRuntime::drain_graveyard();

        assert_eq!(SignalRuntime::signal_count(), baseline, "cell reclaimed");
        assert!(
            !SignalRuntime::has_pending(),
            "the subscriber's dirty bit must be recomputed from SURVIVING deps \
             (it had none) — a dead dep may not keep the loop awake"
        );

        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            1,
            "the effect must NOT re-run for a write to a cell nobody can read"
        );
        assert_eq!(seen.get(), 10, "and it never observed the orphaned write");

        drop(handle);
        assert_eq!(quiesce(), baseline);
    });
}

// =========================================================================
// 4-5. Cascades: depth, and depth under dirty-queue pressure.
// =========================================================================

/// A 200-link ownership chain collapses in ONE `drain_graveyard` call — the
/// drain must loop until quiescent, not process a single batch. Also pins that
/// the collapse is iterative (a recursive implementation would blow the stack
/// well before 200 on a debug build's frames, and certainly at the depths real
/// document trees reach).
#[test]
fn g04_cascade_depth_200_collapses_in_one_drain() {
    on_main(|| {
        const DEPTH: usize = 200;
        let baseline = quiesce();

        let head = build_chain(DEPTH);
        SignalRuntime::flush(); // settle the construction writes
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + DEPTH,
            "chain holds {DEPTH} live cells"
        );

        drop(head);
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + DEPTH,
            "only the head is orphaned before the drain runs"
        );

        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "ONE drain call reclaimed the entire {DEPTH}-link chain"
        );
        assert!(!SignalRuntime::has_pending());
    });
}

/// The same cascade, but every link is left DIRTY (never flushed) when the head
/// drops. Each dispose must scrub its own `dirty_signals` entry as the cascade
/// unrolls; a single missed entry leaves `has_pending()` stuck true forever
/// (the idle-spin class) or panics the next flush on a dangling key.
#[test]
fn g05_cascade_under_dirty_queue_pressure_scrubs_every_entry() {
    on_main(|| {
        const DEPTH: usize = 64;
        let baseline = quiesce();

        let head = build_chain(DEPTH);
        // NO flush — every `set` from the construction is still queued.
        assert_eq!(SignalRuntime::signal_count(), baseline + DEPTH);
        assert_eq!(
            SignalRuntime::dirty_signals_detail_for_test().len(),
            DEPTH - 1,
            "every link but the tail carries a pending write"
        );

        drop(head);
        SignalRuntime::drain_graveyard();

        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "the cascade reclaimed every link despite the pending writes"
        );
        assert!(
            SignalRuntime::dirty_signals_detail_for_test().is_empty(),
            "every queued write to a reclaimed cell was scrubbed"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "a cascade of orphaned writes must not leave the runtime awake"
        );

        // The next flush must be a clean no-op.
        SignalRuntime::flush();
        assert_eq!(SignalRuntime::signal_count(), baseline);
    });
}

// =========================================================================
// 6. Hostile drop point: SignalScope::drop's computation teardown.
// =========================================================================

/// A scope-owned effect's closure holds the ONLY handle to a cell. Dropping the
/// scope tears the computation down, which drops the closure, which releases
/// the last handle — from inside the scope-teardown path (which itself holds a
/// graph borrow until the stash is released). Expected-correct: no panic, and
/// the cell + the computation are both reclaimed.
#[test]
fn g06_scope_teardown_releasing_effect_captured_last_handle_reclaims() {
    on_main(|| {
        let baseline = quiesce();
        let baseline_comps = SignalRuntime::computation_count();

        let external = Signal::new(1_i32);
        let scope = SignalScope::new();
        let observed = Rc::new(Cell::new(0_i32));

        scope.run(|| {
            let owned_only_by_the_closure = Signal::new(5_i32);
            let observed = Rc::clone(&observed);
            let external = external.clone();
            // `persist` hands sole ownership to the scope, so the ONLY route
            // to teardown is `SignalScope::drop`.
            effect(move || {
                observed.set(owned_only_by_the_closure.get() + external.get());
            });
        });

        SignalRuntime::flush();
        assert_eq!(observed.get(), 6, "the scoped effect ran");
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "external + closure-owned cell"
        );
        assert_eq!(SignalRuntime::computation_count(), baseline_comps + 1);

        drop(scope);
        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps,
            "the scope swept its computation"
        );
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the closure's last handle was released by the teardown and reclaimed"
        );

        // The surviving external cell must still be fully functional — the
        // teardown must not have scrubbed a live subscriber's bookkeeping.
        external.set(9);
        SignalRuntime::flush();
        assert_eq!(external.peek(), 9);
        assert_eq!(
            observed.get(),
            6,
            "the swept effect must NOT re-run after its scope died"
        );

        drop(external);
        assert_eq!(quiesce(), baseline);
    });
}

// =========================================================================
// 7-8. Re-entrancy: a payload Drop that re-enters the runtime mid-drain.
// =========================================================================

/// A payload's `Drop` runs INSIDE `drain_graveyard` (after `dispose_signal_cell`
/// releases its borrow). Here it releases another last handle AND calls
/// `drain_graveyard` again — a drain inside a drain. Expected-correct: no
/// `BorrowMutError`, no double-dispose panic, both cells reclaimed.
#[test]
fn g07_reentrant_drain_from_a_payload_drop_reclaims_both() {
    on_main(|| {
        let baseline = quiesce();
        let saw_drop = Rc::new(Cell::new(false));

        let inner = Signal::new(1_i32);
        let carrier: Signal<ReentrantDrainOnDrop> =
            Signal::new_shared_payload(ReentrantDrainOnDrop {
                inner: Some(inner),
                saw_drop: Rc::clone(&saw_drop),
            });
        assert_eq!(SignalRuntime::signal_count(), baseline + 2);

        drop(carrier);
        SignalRuntime::drain_graveyard();

        assert!(saw_drop.get(), "the hostile payload Drop actually ran");
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "a re-entrant drain from inside a drain reclaims both cells exactly once"
        );

        // Idempotence after the re-entrancy: further drains change nothing.
        SignalRuntime::drain_graveyard();
        SignalRuntime::drain_graveyard();
        assert_eq!(SignalRuntime::signal_count(), baseline);
        assert!(!SignalRuntime::has_pending());
    });
}

/// Harsher: the payload's `Drop` re-enters a FULL `flush()` — graph mutation,
/// effect execution, and that flush's OWN trailing drain — from inside the
/// outer drain. Expected-correct: no panic, the pending work is delivered, and
/// the outer drain still completes its batch.
#[test]
fn g08_reentrant_flush_from_a_payload_drop_midbatch() {
    on_main(|| {
        let baseline = quiesce();
        let saw_drop = Rc::new(Cell::new(false));
        let runs = Rc::new(Cell::new(0_u32));

        let watched = Signal::new(0_i32);
        let handle = {
            let watched = watched.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = watched.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert_eq!(runs.get(), 1);

        // Two orphans: the flusher, and a plain cell queued BEHIND it in the
        // same batch (so the re-entrant flush happens mid-batch).
        let flusher: Signal<FlushOnDrop> = Signal::new_shared_payload(FlushOnDrop {
            saw_drop: Rc::clone(&saw_drop),
        });
        let trailing = Signal::new(7_i32);
        assert_eq!(SignalRuntime::signal_count(), baseline + 3);

        // Pending work the re-entrant flush must deliver.
        watched.set(42);
        drop(flusher);
        drop(trailing);
        SignalRuntime::drain_graveyard();

        assert!(saw_drop.get(), "the flushing payload Drop ran");
        assert_eq!(
            runs.get(),
            2,
            "the re-entrant flush delivered the pending write exactly once"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "both orphans reclaimed — the re-entrant flush must not swallow the \
             rest of the outer drain's batch (only `watched` survives)"
        );
        assert_eq!(watched.peek(), 42);
        assert!(!SignalRuntime::has_pending());

        drop(handle);
        drop(watched);
        assert_eq!(quiesce(), baseline);
    });
}

// =========================================================================
// 9. Hostile drop point: inside a DERIVED recompute closure.
// =========================================================================

/// The last handle to an unrelated cell is released from inside a derived's
/// recompute closure, mid-flush, while the derived's own memoized write-back is
/// about to take a graph borrow. Expected-correct: the derived produces the
/// right value and the casualty is reclaimed by the flush's trailing drain.
#[test]
fn g09_derived_recompute_dropping_last_handle_midflush() {
    on_main(|| {
        let baseline = quiesce();

        let src = Signal::new(0_i32);
        let stash: Rc<RefCell<Option<Signal<i32>>>> =
            Rc::new(RefCell::new(Some(Signal::new(3_i32))));

        let doubled = {
            let src = src.clone();
            let stash = Rc::clone(&stash);
            derived(move || {
                let n = src.get();
                if n > 0 {
                    drop(stash.borrow_mut().take());
                }
                n * 2
            })
        };
        SignalRuntime::flush();
        assert_eq!(doubled.peek(), 0);
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 3,
            "src + victim + derived output"
        );

        src.set(21);
        SignalRuntime::flush();

        assert_eq!(doubled.peek(), 42, "the recompute produced the right value");
        assert!(
            stash.borrow().is_none(),
            "the recompute released the victim"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "the mid-recompute casualty was reclaimed by the flush's drain"
        );

        // Teardown: every user-visible handle is now gone. Both cells must be
        // reclaimable — but the derived's COMPUTATION is immortal (it lives in
        // the never-disposed default scope) and its closure keeps co-owning a
        // clone of `src`, so `src`'s cell is simultaneously unreachable by the
        // user and permanently alive. Same root cause as `g13`, observed from
        // the captured-dependency side.
        drop(doubled);
        drop(src);
        assert_eq!(
            quiesce(),
            baseline,
            "dropping every user handle (derived output AND source) must reclaim \
             BOTH cells; a computation nobody can reach must not pin its captured \
             deps alive forever — that is precisely the leak-by-losing-track class \
             V2 claims to have retired"
        );
    });
}

// =========================================================================
// 10. WeakSignal: upgrade-then-drop where the TEMPORARY is the last handle.
// =========================================================================

/// The upgraded temporary becomes the sole owner mid-expression (the original
/// handle drops while the temporary is live), so the temporary's end-of-scope
/// drop is the LAST-handle drop. Expected-correct: the read still succeeds, the
/// weak dies immediately at that drop, and exactly one cell is reclaimed.
#[test]
fn g10_weak_upgrade_temporary_becomes_the_last_handle() {
    on_main(|| {
        let baseline = quiesce();

        let s = Signal::new(42_i32);
        let weak = s.downgrade();
        assert_eq!(SignalRuntime::signal_count(), baseline + 1);

        let observed = {
            let temp = weak.upgrade().expect("an owner is alive");
            drop(s); // ownership now rests SOLELY on `temp`
            assert!(
                weak.upgrade().is_some(),
                "the upgraded temporary is a real co-owner, not a view"
            );
            temp.peek() // `temp` — the last handle — drops at end of block
        };

        assert_eq!(observed, 42, "the read through the temporary is intact");
        assert!(
            weak.upgrade().is_none(),
            "the weak dies the instant the last handle drops — no drain needed, \
             and a graveyard-window upgrade must NOT resurrect the cell"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "graveyard window: reclaim is deferred to the drain"
        );

        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "exactly one cell reclaimed"
        );
        assert!(weak.upgrade().is_none(), "still dead after the drain");
    });
}

// =========================================================================
// 11. One push per cell; drain idempotence; slot-reuse aliasing.
// =========================================================================

/// A clone storm must queue the cell EXACTLY once (a per-clone push would
/// double-dispose or corrupt the count), repeated/empty drains must be no-ops,
/// and a fresh mint that recycles the reclaimed slot must NOT alias the dead
/// key.
#[test]
fn g11_clone_storm_queues_once_drains_are_idempotent_and_slots_dont_alias() {
    on_main(|| {
        let baseline = quiesce();

        // Empty drain before anything is queued.
        SignalRuntime::drain_graveyard();
        assert_eq!(SignalRuntime::signal_count(), baseline);

        let s = Signal::new(1_u32);
        let dead_key = s.id_for_test_support();
        let clones: Vec<Signal<u32>> = (0..50).map(|_| s.clone()).collect();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "51 handles, ONE cell"
        );

        drop(clones);
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "50 non-last drops queue nothing"
        );
        drop(s);

        SignalRuntime::drain_graveyard();
        assert_eq!(SignalRuntime::signal_count(), baseline, "one dispose");
        // Double + triple drain: idempotent, never a double-dispose panic.
        SignalRuntime::drain_graveyard();
        SignalRuntime::drain_graveyard();
        assert_eq!(SignalRuntime::signal_count(), baseline);

        // Slot recycling must mint a NEW versioned key — a reused slot that
        // aliased `dead_key` would let stale internal key paths (the flush's
        // dirty drain, a zombie derived's write-back) hit an unrelated cell.
        let fresh: Vec<Signal<u32>> = (0..8).map(|i| Signal::new(100 + i)).collect();
        for (i, f) in fresh.iter().enumerate() {
            assert_eq!(
                f.peek(),
                100 + i as u32,
                "fresh cell {i} holds its own value"
            );
            assert_ne!(
                f.id_for_test_support(),
                dead_key,
                "a recycled slot must not alias the reclaimed key"
            );
        }
        drop(fresh);
        assert_eq!(quiesce(), baseline);
    });
}

// =========================================================================
// 12. Panic-safety of the drain batch.
// =========================================================================

/// A user payload's `Drop` panics mid-batch. The panic itself is the user's
/// problem — but the OTHER cells already queued in that batch are the
/// runtime's. Expected-correct: once the panic is caught, the graveyard
/// machinery is still able to reclaim the rest (no permanently-unreachable
/// cells, no wedged drain).
#[test]
fn g12_panicking_payload_drop_must_not_strand_the_rest_of_the_batch() {
    on_main(|| {
        let baseline = quiesce();

        let first = Signal::new(BoomOnDrop { boom: false });
        let bomb = Signal::new(BoomOnDrop { boom: true });
        let trailing_a = Signal::new(BoomOnDrop { boom: false });
        let trailing_b = Signal::new(BoomOnDrop { boom: false });
        assert_eq!(SignalRuntime::signal_count(), baseline + 4);

        // Queue order = drop order: the bomb sits in the middle of the batch.
        drop(first);
        drop(bomb);
        drop(trailing_a);
        drop(trailing_b);

        let caught = std::panic::catch_unwind(AssertUnwindSafe(SignalRuntime::drain_graveyard));
        assert!(
            caught.is_err(),
            "the payload's panic propagates to the caller"
        );

        // Recovery: give the runtime every chance to finish the job.
        SignalRuntime::drain_graveyard();
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();

        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "cells queued BEHIND a panicking payload drop must still be \
             reclaimable — a batch abandoned mid-iteration strands them \
             forever (no token remains to re-queue their keys)"
        );
        assert!(!SignalRuntime::has_pending());
    });
}

// =========================================================================
// 13. The other half of a dropped handle: the computation behind it.
// =========================================================================

/// Dropping the ONLY handle to a `derived` reclaims its output cell — after
/// which the value is unreadable by construction. Expected-correct: the
/// recompute stops too. A computation that keeps executing user code on every
/// flush, writing into a key that no longer exists, is exactly the
/// "leak-by-losing-track" class V2 claims to have retired — and the user
/// closure's side effects keep firing with no owner to stop them.
#[test]
fn g13_dropped_derived_handle_must_not_leave_a_zombie_recompute() {
    on_main(|| {
        let baseline = quiesce();
        let baseline_comps = SignalRuntime::computation_count();

        let src = Signal::new(0_i32);
        let recomputes = Rc::new(Cell::new(0_u32));

        {
            let d = {
                let src = src.clone();
                let recomputes = Rc::clone(&recomputes);
                derived(move || {
                    recomputes.set(recomputes.get() + 1);
                    src.get() * 2
                })
            };
            SignalRuntime::flush();
            assert_eq!(d.peek(), 0, "the derived works while it is owned");
            assert_eq!(SignalRuntime::signal_count(), baseline + 2, "src + output");
            assert_eq!(SignalRuntime::computation_count(), baseline_comps + 1);
        } // the ONLY handle to the derived's output drops here

        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the orphaned output cell is reclaimed (only `src` survives)"
        );

        let runs_at_drop = recomputes.get();
        src.set(21);
        SignalRuntime::flush();

        // Both facts in ONE assertion so the failure report carries both
        // numbers (a sequential pair would hide the second behind the first).
        assert_eq!(
            (recomputes.get(), SignalRuntime::computation_count()),
            (runs_at_drop, baseline_comps),
            "(recompute tally, computation count): a derived whose last handle \
             dropped must stop recomputing AND be reclaimed — its output cell is \
             already gone, so every further run executes user code and writes \
             into a reclaimed key for a value nobody can ever read"
        );

        drop(src);
        assert_eq!(
            quiesce(),
            baseline,
            "and the zombie's captured `src` clone must not outlive the user's"
        );
    });
}
