//! V2 ownership-model witnesses — the token-handle redesign's contract, pinned.
//!
//! The v1 model (`Copy` id handles + scope-owned cells) had two structural
//! runtime failure classes: leak-by-losing-track (a cell minted into the
//! never-disposed default scope with no reclaim counterpart) and
//! read-after-reclaim (a `Copy` id outliving its scope-swept cell —
//! `dropped_signal_panic`). V2 replaces both with ownership: `Signal<T>` is an
//! owning handle (`Rc` token), the LAST handle's drop queues the cell on a TLS
//! graveyard, and `SignalRuntime::flush` (or the explicit
//! `SignalRuntime::drain_graveyard`) disposes queued cells at one well-defined
//! point per frame.
//!
//! These witnesses pin the five load-bearing properties of that model:
//!
//! 1. **Reclaim-on-last-drop** — a lost handle reclaims its cell (at drain),
//!    a live clone keeps it alive. The v1 leak class is unrepresentable.
//! 2. **Handles outlive scopes** — a cell minted inside a `SignalScope`
//!    survives the scope's drop for as long as a handle holds it. The v1
//!    panic class is unrepresentable. (Scopes still own COMPUTATIONS.)
//! 3. **Graveyard reentrancy-safety** — the last handle to a cell may drop
//!    ANYWHERE, including inside a write path's payload overwrite (a graph
//!    borrow is live); the token's Drop is a pure TLS push, so nothing
//!    re-enters, and the drain reclaims the casualty afterwards. Cascades
//!    (payload drop → releases the last handle to another cell → …) resolve
//!    fully in one drain call.
//! 4. **`WeakSignal` observes, never extends** — `upgrade()` yields `None`
//!    the moment the last owning handle drops (not merely after the drain).
//! 5. **The residual leak class is the self-cycle, and only through the
//!    escape hatch** — a `new_shared_payload` cell whose value owns its own
//!    handle never reclaims (documented limitation, pinned honestly); the
//!    default `Signal::new` rejects handle-bearing payloads at compile time
//!    (`T: Send` — see the `compile_fail` doctest on `Signal::new`).
//! 6. **A `derived()` handle owns the WHOLE derived** — the output cell AND
//!    its recompute computation. A derived is the one construct in the crate
//!    that is a PAIR under a single handle, so it is the one place ownership
//!    could half-apply: reclaiming the cell but leaving the computation makes
//!    the computation unreachable-but-immortal (registered against the
//!    never-disposed default scope), still running the user's closure on every
//!    source write and still pinning every handle that closure captured — the
//!    v1 leak class, back through the side door.

use std::cell::Cell;
use std::rc::Rc;

// `SignalSetFallback` — `set` on a payload that is not `Debug` (the
// handle-bearing escape-hatch payloads below) routes through the fallback.
use openapp_signals::{derived, Signal, SignalRuntime, SignalScope, SignalSetFallback};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (the house
// idiom; see seam_d2_l1_re_entrant_borrow_diagnostic.rs for the rationale).
// =========================================================================

use openapp_test_worker::on_main;

/// Drain first so sibling-test residue never skews a count delta.
fn settled_count() -> usize {
    SignalRuntime::drain_graveyard();
    SignalRuntime::signal_count()
}

// =========================================================================
// 1. Reclaim-on-last-drop (and clone keeps alive).
// =========================================================================

#[test]
fn w1_last_handle_drop_reclaims_cell_at_drain() {
    on_main(|| {
        let baseline = settled_count();

        let s = Signal::new(7_i32);
        assert_eq!(settled_count(), baseline + 1, "mint added exactly one cell");

        // A clone co-owns: dropping the ORIGINAL reclaims nothing.
        let keep = s.clone();
        drop(s);
        assert_eq!(
            settled_count(),
            baseline + 1,
            "a surviving clone keeps the cell alive across a drain"
        );
        assert_eq!(keep.get(), 7, "the survivor still reads the value");

        // Last handle down: reclaim is DEFERRED to the drain…
        drop(keep);
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "pre-drain the cell is still present (graveyard window)"
        );
        // …and the drain frees it.
        assert_eq!(
            settled_count(),
            baseline,
            "drain reclaims the orphaned cell"
        );
    });
}

#[test]
fn w1b_handle_churn_leaves_count_flat() {
    on_main(|| {
        let baseline = settled_count();
        for i in 0..100 {
            let s = Signal::new(i as i64);
            let c1 = s.clone();
            let c2 = c1.clone();
            drop(s);
            drop(c1);
            drop(c2);
        }
        assert_eq!(
            settled_count(),
            baseline,
            "100 mint/clone/drop cycles reclaim to a flat count"
        );
    });
}

// =========================================================================
// 2. Handles outlive scopes — the v1 panic class, inverted into a feature.
// =========================================================================

#[test]
fn w2_handle_keeps_cell_alive_across_scope_drop() {
    on_main(|| {
        let baseline = settled_count();

        let scope = SignalScope::new();
        let s = scope.run(|| Signal::new(String::from("survives")));

        // v1: this drop swept the cell and the next read panicked
        // ("owning reactive scope was already torn down"). v2: the handle
        // owns the cell; the scope owned only computations.
        drop(scope);

        assert_eq!(
            s.get(),
            "survives",
            "a held handle reads fine after its mint-scope dropped"
        );
        s.set(String::from("and writes"));
        SignalRuntime::flush();
        assert_eq!(s.peek(), "and writes");

        // Ownership still ends when the HANDLE goes.
        drop(s);
        assert_eq!(
            settled_count(),
            baseline,
            "handle drop reclaims, scope never did"
        );
    });
}

// =========================================================================
// 3. Graveyard reentrancy-safety + cascades.
// =========================================================================

#[test]
fn w3_payload_overwrite_drops_last_handle_inside_write_path_no_panic() {
    on_main(|| {
        let baseline = settled_count();

        // `carrier`'s payload owns the LAST handle to `inner` — legal only
        // through the escape hatch (`Option<Signal<..>>` is !Send).
        let inner = Signal::new(41_i32);
        let carrier: Signal<Option<Signal<i32>>> = Signal::new_shared_payload(Some(inner));
        assert_eq!(settled_count(), baseline + 2);

        // Overwriting the payload drops the old `Some(inner)` — releasing the
        // last handle to `inner` — while `set` holds graph state. v1's
        // disposal guards needed stash-discipline at every such site; v2's
        // token Drop is a TLS push and cannot re-enter. Must not panic.
        carrier.set(None);
        SignalRuntime::flush();

        assert_eq!(
            settled_count(),
            baseline + 1,
            "the payload-orphaned inner cell was reclaimed by the drain"
        );

        drop(carrier);
        assert_eq!(settled_count(), baseline);
    });
}

/// Recursive ownership payload: a link either ends the chain or owns the
/// handle to the next link's cell. (`!Send` by construction — escape-hatch
/// territory, which is the point of these two witnesses.)
enum Link {
    End,
    // The payload is deliberately HELD and never read — owning the next
    // link's cell is the witness (reclaim must walk the ownership chain).
    Next(#[allow(dead_code)] Signal<Link>),
}

#[test]
fn w3b_cascade_chain_reclaims_fully_in_one_drain() {
    on_main(|| {
        const N: usize = 12;
        let baseline = settled_count();

        // head → owns → next → owns → … (each link's payload holds the ONLY
        // handle to the next cell). Dropping the head must cascade: each
        // dispose drops a payload, which queues the next cell, which the SAME
        // drain call picks up in its next batch.
        let mut head: Signal<Link> = Signal::new_shared_payload(Link::End);
        for _ in 1..N {
            let link: Signal<Link> = Signal::new_shared_payload(Link::End);
            link.set(Link::Next(head));
            head = link;
        }
        SignalRuntime::flush(); // settle the construction writes
        assert_eq!(settled_count(), baseline + N, "chain holds N live cells");

        drop(head);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "ONE drain call reclaimed the entire {N}-link ownership chain"
        );
    });
}

// =========================================================================
// 4. WeakSignal observes without extending.
// =========================================================================

#[test]
fn w4_weak_upgrade_none_after_last_owner_drops() {
    on_main(|| {
        let baseline = settled_count();

        let s = Signal::new(5_u8);
        let weak = s.downgrade();

        // Weak upgrade works while an owner lives — and the upgraded handle
        // is a real co-owner.
        let upgraded = weak.upgrade().expect("owner alive → upgrade succeeds");
        assert_eq!(upgraded.get(), 5);
        drop(s);
        assert_eq!(
            weak.upgrade()
                .expect("upgraded co-owner still alive")
                .peek(),
            5,
            "the upgraded handle co-owns; dropping the original changes nothing"
        );

        // Last owner down: upgrade fails IMMEDIATELY (Rc weak semantics) —
        // no drain required to observe death.
        drop(upgraded);
        assert!(
            weak.upgrade().is_none(),
            "upgrade is None the moment the last owner drops (pre-drain)"
        );

        // And the weak handle never kept the cell alive.
        assert_eq!(
            settled_count(),
            baseline,
            "weak handles do not extend cell lifetime"
        );
        assert!(weak.upgrade().is_none(), "still None after the drain");
    });
}

// =========================================================================
// 5. The residual leak class: a self-cycle through the escape hatch.
//    Pinned HONESTLY — this is the one way to leak in v2, it requires the
//    greppable `new_shared_payload` spelling, and this witness documents it.
// =========================================================================

#[test]
fn w5_self_cycle_through_escape_hatch_never_reclaims_documented_limitation() {
    on_main(|| {
        let baseline = settled_count();

        let cell: Signal<Link> = Signal::new_shared_payload(Link::End);
        // Store the cell's OWN handle inside its payload: strong count can
        // now never reach zero (payload keeps the token alive, token keeps
        // the cell alive, cell keeps the payload alive).
        cell.set(Link::Next(cell.clone()));
        SignalRuntime::flush();

        drop(cell);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the self-cycle is immortal — the documented residual leak class; \
             if this ever reads `baseline`, the runtime gained cycle collection \
             and this witness (plus the new_shared_payload rustdoc) must be \
             updated together"
        );
    });
}

// =========================================================================
// 6. A `derived()` handle owns BOTH halves — output cell AND computation.
// =========================================================================

#[test]
fn w6_derived_handle_owns_its_computation_not_just_its_output_cell() {
    on_main(|| {
        let baseline = settled_count();
        let baseline_comps = SignalRuntime::computation_count();

        // NO explicit scope: the computation homes in the thread-local default
        // scope, which is NEVER disposed. Nothing but the handle can retire it.
        let src = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));

        let d = {
            let src = src.clone();
            let runs = Rc::clone(&runs);
            derived(move || {
                runs.set(runs.get() + 1);
                src.get() * 2
            })
        };
        SignalRuntime::flush();
        assert_eq!(d.peek(), 0);
        assert_eq!(
            (settled_count(), SignalRuntime::computation_count()),
            (baseline + 2, baseline_comps + 1),
            "(cells, computations): a derived is a PAIR — src + output cell, \
             one recompute computation"
        );

        // A clone co-owns the pair: dropping the original retires NEITHER half.
        let keep = d.clone();
        drop(d);
        src.set(1);
        SignalRuntime::flush();
        assert_eq!(
            (
                keep.peek(),
                settled_count(),
                SignalRuntime::computation_count()
            ),
            (2, baseline + 2, baseline_comps + 1),
            "(value, cells, computations): a surviving clone keeps the whole \
             derived working"
        );

        let runs_at_drop = {
            drop(keep); // the LAST handle to the derived
            SignalRuntime::drain_graveyard();
            runs.get()
        };
        assert_eq!(
            (settled_count(), SignalRuntime::computation_count()),
            (baseline + 1, baseline_comps),
            "(cells, computations): the drain retires BOTH halves — output cell \
             reclaimed and recompute disposed; only `src` survives"
        );

        // The computation is GONE, not merely output-less: a source write can
        // no longer reach the user's closure.
        src.set(21);
        SignalRuntime::flush();
        assert_eq!(
            (runs.get(), SignalRuntime::computation_count()),
            (runs_at_drop, baseline_comps),
            "(recompute tally, computations): a retired derived executes no \
             user code on later source writes"
        );

        // …and disposing the computation released the `src` clone its closure
        // captured, so the user's own drop is genuinely the last handle.
        drop(src);
        assert_eq!(
            settled_count(),
            baseline,
            "the retired recompute must not pin its captured deps immortal — \
             dropping the user's last `src` handle reclaims the cell"
        );
    });
}

#[test]
fn w6b_derived_scope_teardown_and_handle_drop_compose_in_either_order() {
    on_main(|| {
        // Arm 1: scope dies FIRST (it owns the computation), handle after.
        // The later handle drop must not double-dispose or miscount.
        let baseline = settled_count();
        let baseline_comps = SignalRuntime::computation_count();

        let src = Signal::new(2_i32);
        let d = {
            let scope = SignalScope::new();
            let out = scope.run(|| {
                let src = src.clone();
                derived(move || src.get() * 10)
            });
            SignalRuntime::flush();
            assert_eq!(SignalRuntime::computation_count(), baseline_comps + 1);
            out
        }; // `scope` drops here — it does NOT own the derived (F-B, card B)
        assert_eq!(
            SignalRuntime::computation_count(),
            baseline_comps + 1,
            "scope teardown must NOT dispose a derived whose handle is still \
             live: a `derived` is a UNIT (output cell + recompute) owned by its \
             `Signal<T>` handle. Disposing the recompute here while the cell \
             lives is the F-B tear — a readable, permanently-frozen signal."
        );
        assert_eq!(
            d.peek(),
            20,
            "the output cell outlives its scope — the handle owns it (property 2)"
        );
        // …and so does the RECOMPUTE: the unit still tracks its source.
        src.set(3);
        SignalRuntime::flush();
        assert_eq!(
            d.peek(),
            30,
            "the whole unit outlives the scope — a surviving cell with a swept \
             recompute would still read 20 here"
        );

        drop(d);
        assert_eq!(
            (settled_count(), SignalRuntime::computation_count()),
            (baseline + 1, baseline_comps),
            "(cells, computations): the handle drop reclaims the output cell and \
             its stale producer key is a no-op — no double-dispose, no undercount"
        );

        // Arm 2: handle dies first, scope after — the symmetric order.
        let scope = SignalScope::new();
        let d2 = scope.run(|| {
            let src = src.clone();
            derived(move || src.get() * 100)
        });
        SignalRuntime::flush();
        assert_eq!(SignalRuntime::computation_count(), baseline_comps + 1);

        drop(d2);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            (settled_count(), SignalRuntime::computation_count()),
            (baseline + 1, baseline_comps),
            "(cells, computations): the handle drop retires both halves ahead of \
             the scope"
        );

        drop(scope);
        assert_eq!(
            (settled_count(), SignalRuntime::computation_count()),
            (baseline + 1, baseline_comps),
            "(cells, computations): the scope's teardown over the already-disposed \
             computation is a clean no-op"
        );

        drop(src);
        assert_eq!(settled_count(), baseline, "no captured dep left pinned");
    });
}
