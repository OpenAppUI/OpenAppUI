//! ADVERSARIAL SUITE — V2 ownership model, lens: **escape hatch & cycles**.
//!
//! `Signal::new_shared_payload` is the ONE constructor that can build a
//! payload owning a handle, and therefore the ONE way to build a reference
//! cycle in V2. `tests/v2_ownership_witnesses.rs` pins exactly one cycle
//! shape — the pinned SELF-cycle (`w5`) — as the documented residual leak
//! class. That leaves a large unpinned surface, and every test below is an
//! attempt to BREAK the model on it rather than to confirm it:
//!
//! * cycles the pinned witness never names (2-cell mutual, 3-cell ring,
//!   cycles hidden inside an opaque `Rc<dyn Fn>` capture);
//! * cycles that are BROKEN again — the interesting direction, since a
//!   leak-class that cannot be escaped would be a design defect and a
//!   cascade that only *half* reclaims would be a runtime defect;
//! * the ordering hazards the escape hatch creates around the write path:
//!   last-handle drops released by `set` / `update` write-backs (the todo
//!   "Clear Completed" `retain`-inside-`update` shape), a payload `Drop`
//!   that re-enters the runtime FROM INSIDE the drain, a cycle broken from
//!   inside an effect (so the reclaim must ride the flush's own drain), and
//!   an unwinding `update` closure holding cloned handles.
//!
//! Every assertion is a SPECIFIC expected-correct observable: exact
//! `signal_count()` deltas around explicit `drain_graveyard()` calls,
//! `WeakSignal::upgrade` liveness at exact instants, and real values read
//! back through the surviving handles. Tests that merely must not panic say
//! so and still assert the counts afterwards.
//!
//! All bodies run inside ONE `on_main` job (the house singleton-worker
//! idiom): libtest runs `#[test]` fns on a thread pool while the signals
//! runtime pins to the first thread that touches it, and one job per test
//! also makes each test atomic with respect to its siblings' counts.
//!
//! NOTE ON DELIBERATE LEAKS: the immortal-cycle tests intentionally strand
//! cells for the lifetime of the test binary. Every test therefore snapshots
//! its own drained baseline first and asserts DELTAS, never absolutes.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

// `SignalSetFallback` — every handle-bearing payload below is non-`Debug`,
// so `set` resolves to the fallback trait method.
use openapp_signals::{
    derived, guarded_effect, Signal, SignalRuntime, SignalSetFallback, WeakSignal,
};

// =========================================================================
// Singleton `on_main` worker (house idiom — see
// tests/v2_ownership_witnesses.rs and seam_d2_l1_re_entrant_borrow_diagnostic.rs).
// =========================================================================

use openapp_test_worker::on_main;

/// Drain first so sibling-test residue never skews a count delta.
fn settled_count() -> usize {
    SignalRuntime::drain_graveyard();
    SignalRuntime::signal_count()
}

// =========================================================================
// Payload shapes.
// =========================================================================

/// A payload that either ends a chain or OWNS the handle to another cell.
/// `!Send` by construction — the escape hatch is the only way to mint one.
/// `Clone` so a computation can `.get()` a ring member (subscribing to a
/// cell that a cycle break will later reclaim — see `esc13`).
#[derive(Clone)]
enum Node {
    Nil,
    // The handle is never READ as data — it is load-bearing purely as an
    // OWNER (that is the whole point of these tests), so `dead_code` has
    // nothing to see here.
    #[allow(dead_code)]
    To(Signal<Node>),
}

/// Build an `n`-cell ring: cell[i]'s payload owns cell[(i+1) % n]'s handle.
/// Returns the external handles (each cell then has strong count 2: the
/// returned handle plus its predecessor's payload).
fn build_ring(n: usize) -> Vec<Signal<Node>> {
    let cells: Vec<Signal<Node>> = (0..n)
        .map(|_| Signal::new_shared_payload(Node::Nil))
        .collect();
    for i in 0..n {
        cells[i].set(Node::To(cells[(i + 1) % n].clone()));
    }
    SignalRuntime::flush();
    cells
}

// =========================================================================
// 1. Cycle shapes the pinned self-cycle witness does NOT cover.
// =========================================================================

/// ATTACK: the pinned residual-leak witness only names the SELF-cycle. If
/// reclaim were (wrongly) driven by anything weaker than true reachability
/// — e.g. "the cell's own key appears in its payload" — a TWO-cell mutual
/// cycle would reclaim and the documented leak class would be a lie in the
/// other direction. Pin the honest answer: a 2-cycle is equally immortal.
#[test]
fn esc1_two_cell_mutual_cycle_is_immortal() {
    on_main(|| {
        let baseline = settled_count();

        let ring = build_ring(2);
        assert_eq!(
            settled_count(),
            baseline + 2,
            "two escape-hatch cells minted"
        );

        let weak_a = ring[0].downgrade();
        let weak_b = ring[1].downgrade();

        drop(ring); // both EXTERNAL handles gone; only the payloads own now
        SignalRuntime::drain_graveyard();

        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "an A→B→A mutual cycle is immortal, exactly like the pinned \
             self-cycle: each cell's last surviving owner is the other's \
             payload, so neither strong count reaches zero. If this ever \
             reads `baseline`, the runtime gained cycle collection and BOTH \
             this test and the `new_shared_payload` rustdoc must be updated"
        );
        assert!(
            weak_a.upgrade().is_some() && weak_b.upgrade().is_some(),
            "the stranded cells are still genuinely LIVE (upgradeable), not \
             merely slotmap tombstones — the leak is observable, not silent"
        );
    });
}

/// ATTACK: a 3-cell ring, dropped in three different external-handle
/// orders. Drop order is the classic place a reclaim scheme goes wrong (a
/// half-cascade, a double-dispose panic, or an order-dependent count). The
/// correct answer is order-INDEPENDENT: exactly 3 cells stranded per ring,
/// never a panic.
#[test]
fn esc2_three_cycle_immortal_regardless_of_drop_order() {
    on_main(|| {
        let baseline = settled_count();

        // (a) forward, (b) reverse, (c) middle-first.
        for (round, order) in [[0, 1, 2], [2, 1, 0], [1, 0, 2]].into_iter().enumerate() {
            let mut ring: Vec<Option<Signal<Node>>> = build_ring(3).into_iter().map(Some).collect();
            for idx in order {
                ring[idx] = None; // drop that external handle, in the given order
                                  // A drain between drops must never dispose a ring member.
                SignalRuntime::drain_graveyard();
            }
            drop(ring);
            SignalRuntime::drain_graveyard();
            assert_eq!(
                SignalRuntime::signal_count(),
                baseline + 3 * (round + 1),
                "round {round} (drop order {order:?}): a 3-ring strands \
                 exactly 3 cells — no drop order reclaims a member, none \
                 double-disposes, and no drop order panics"
            );
        }
    });
}

// =========================================================================
// 2. Cycles that are BROKEN — reclaim must be complete, in ONE drain.
// =========================================================================

/// ATTACK: the pinned self-cycle says "immortal". Is it an inescapable
/// trap? Overwrite the payload while the external handle still lives; the
/// cell must become ordinarily reclaimable again. (A leak class you cannot
/// exit would be a design defect, not just a documented limitation.)
#[test]
fn esc3_self_cycle_is_escapable_by_overwriting_the_payload() {
    on_main(|| {
        let baseline = settled_count();

        let cell: Signal<Node> = Signal::new_shared_payload(Node::Nil);
        let weak = cell.downgrade();

        // Arm the pinned residual leak: the payload owns the cell's OWN handle.
        cell.set(Node::To(cell.clone()));
        SignalRuntime::flush();
        assert_eq!(
            settled_count(),
            baseline + 1,
            "armed, and still alive on its external handle"
        );

        // Disarm it while an external handle still exists.
        cell.set(Node::Nil);
        assert!(
            weak.upgrade().is_some(),
            "breaking the self-cycle must not orphan the cell — the external \
             handle is still an owner"
        );

        drop(cell);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "a self-cycle is a TRAP, not a one-way door: overwriting the \
             payload before the last external handle drops restores ordinary \
             reclaim. If this stranded a cell, the escape hatch's documented \
             limitation would be unrecoverable rather than merely deferred"
        );
        assert!(weak.upgrade().is_none(), "and the cell is genuinely gone");
    });
}

/// ATTACK: break a 2-cycle by clearing ONE payload, then drop both external
/// handles. Reclaim now requires a CASCADE across the drain's inner loop
/// (disposing B drops B's payload, which releases the last handle to A,
/// which must land in the SAME `drain_graveyard()` call's next batch). A
/// single-batch drain would leave A stranded and read `baseline + 1`.
#[test]
fn esc4_broken_two_cycle_fully_reclaims_in_one_drain() {
    on_main(|| {
        let baseline = settled_count();

        let ring = build_ring(2);
        let (a, b) = (ring[0].clone(), ring[1].clone());
        drop(ring);
        let weak_a = a.downgrade();
        let weak_b = b.downgrade();

        // Break the ring at A: A's payload releases its B handle.
        a.set(Node::Nil);
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "breaking the ring reclaims NOTHING yet — both cells still have \
             live external handles"
        );
        assert!(
            weak_b.upgrade().is_some(),
            "B is still owned by its external handle after the break"
        );

        drop(a);
        drop(b);
        // Exactly ONE drain call must resolve the whole chain.
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "one drain reclaimed BOTH cells: B (orphaned by its own external \
             drop) and then A, whose last owner was B's payload — the \
             cascade must resolve inside a single drain, not require a second"
        );
        assert!(
            weak_a.upgrade().is_none() && weak_b.upgrade().is_none(),
            "neither cell survives the break + drain"
        );
    });
}

/// ATTACK: `WeakSignal` must track the exact INSTANT a cycle break orphans
/// a cell — not the drain. Observe the three distinct states around a break
/// (owned-by-cycle → orphaned-but-not-yet-drained → gone) and pin that the
/// middle state is invisible to `upgrade` yet still counted in the slotmap.
#[test]
fn esc5_weak_upgrade_flips_at_the_break_not_at_the_drain() {
    on_main(|| {
        let baseline = settled_count();

        let ring = build_ring(2);
        let (a, b) = (ring[0].clone(), ring[1].clone());
        drop(ring);
        let weak_b: WeakSignal<Node> = b.downgrade();

        drop(b); // B's ONLY remaining owner is now A's payload
        assert!(
            weak_b.upgrade().is_some(),
            "a cell owned solely by another cell's payload is fully alive"
        );

        a.set(Node::Nil); // the break — B's last owner released HERE
        assert!(
            weak_b.upgrade().is_none(),
            "upgrade is None the instant the payload released the last \
             handle — pre-drain, exactly like the non-cyclic case"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "…yet the cell is still IN the slotmap during the graveyard \
             window (no user-reachable path can observe it: reading needs a \
             handle, and the last one just died)"
        );

        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the drain closes the window; A survives on its external handle"
        );
        drop(a);
        assert_eq!(settled_count(), baseline, "A reclaims ordinarily");
    });
}

// =========================================================================
// 3. Ordering hazards the escape hatch creates around the WRITE path.
// =========================================================================

/// ATTACK: the todo "Clear Completed" shape under V2 — a `Vec<Signal<_>>`
/// payload whose `retain` inside `update` makes the write-back the LAST
/// owner of the removed cells. The orphaning drop therefore fires from
/// inside `Signal::update`'s write path. Must not panic (v1's in-borrow
/// payload drop was a `BorrowMutError`), must reclaim exactly the removed
/// cells, and must leave the retained ones fully readable.
#[test]
fn esc6_vec_payload_retain_inside_update_reclaims_exactly_the_removed() {
    on_main(|| {
        let baseline = settled_count();

        let items: Vec<Signal<i32>> = (0..6).map(Signal::new).collect();
        let weaks: Vec<WeakSignal<i32>> = items.iter().map(|s| s.downgrade()).collect();
        // The payload becomes the SOLE owner of all six item cells.
        let list: Signal<Vec<Signal<i32>>> = Signal::new_shared_payload(items);
        assert_eq!(settled_count(), baseline + 7, "6 items + the list cell");

        // `retain` drops the CLONED handles inside the closure; the
        // write-back then drops the ORIGINAL vec — that is where the odd
        // cells lose their last owner, mid-write-path.
        list.update(|v| v.retain(|s| s.peek() % 2 == 0));

        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 7,
            "pre-drain: the 3 orphaned cells are queued, not yet disposed"
        );
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 4,
            "exactly the 3 removed cells were reclaimed; the 3 retained \
             cells + the list cell survive"
        );

        for (i, w) in weaks.iter().enumerate() {
            if i % 2 == 0 {
                assert_eq!(
                    w.upgrade().expect("retained cell alive").peek(),
                    i as i32,
                    "retained cell {i} kept its value through the retain"
                );
            } else {
                assert!(w.upgrade().is_none(), "removed cell {i} was reclaimed");
            }
        }
        // And the surviving payload is coherent.
        let survivors: Vec<i32> = list.peek().iter().map(|s| s.peek()).collect();
        assert_eq!(survivors, vec![0, 2, 4]);

        drop(list);
        assert_eq!(
            settled_count(),
            baseline,
            "dropping the list cascades the remaining 3 item cells"
        );
    });
}

/// ATTACK: hold a handle, then try to get the runtime to reclaim the cell
/// out from under a call ALREADY IN FLIGHT on it. Inside `x.update`'s
/// closure (which runs outside the graph borrow) we orphan x from every
/// OTHER owner and force a drain. If the token model leaked liveness ("the
/// payload was the owner"), the write-back's `guard_signal_alive` would
/// trip with a use-after-dispose panic. The `&self` receiver IS an owner,
/// so the correct behaviour is a clean write-back.
#[test]
fn esc7_mid_call_drain_cannot_reclaim_the_receivers_own_cell() {
    on_main(|| {
        let baseline = settled_count();

        let inner = Signal::new(1_i32);
        let keeper: Signal<Option<Signal<i32>>> = Signal::new_shared_payload(Some(inner.clone()));
        assert_eq!(settled_count(), baseline + 2);

        {
            let keeper = keeper.clone();
            inner.update(|v| {
                // Release the payload's co-ownership of `inner` mid-call…
                keeper.set(None);
                // …and force the reclaim point right here. Only the live
                // `&self` receiver stands between `inner` and disposal.
                SignalRuntime::drain_graveyard();
                *v += 41;
            });
        }

        assert_eq!(
            inner.peek(),
            42,
            "the write-back landed: a held handle is proof of liveness even \
             across a drain that ran mid-call"
        );
        assert_eq!(
            settled_count(),
            baseline + 2,
            "nothing was reclaimed — `inner` still has its handle, `keeper` \
             still has its own"
        );

        drop(inner);
        assert_eq!(settled_count(), baseline + 1, "now inner reclaims");
        drop(keeper);
        assert_eq!(settled_count(), baseline);
    });
}

/// ATTACK: maximal re-entrancy — a payload whose `Drop` runs INSIDE the
/// drain's dispose loop and immediately re-enters the runtime three ways:
/// it releases another cell's last handle, calls `drain_graveyard()`
/// recursively, mints a fresh cell, and runs a nested `flush()`. Any graph
/// borrow still held across the payload drop, or any batch the nested drain
/// steals from the outer loop, shows up as a panic or a non-flat count.
#[test]
fn esc8_payload_drop_reenters_drain_flush_and_mint() {
    thread_local! {
        static DROPS: Cell<usize> = const { Cell::new(0) };
    }

    struct Reentrant {
        inner: Option<Signal<i32>>,
    }

    impl Drop for Reentrant {
        fn drop(&mut self) {
            DROPS.with(|d| d.set(d.get() + 1));
            // (1) orphan another cell from inside the dispose loop
            drop(self.inner.take());
            // (2) re-enter the drain recursively
            SignalRuntime::drain_graveyard();
            // (3) mint + orphan a cell from inside a drop that the OUTER
            //     drain loop must still pick up
            let fresh = Signal::new(0_i32);
            fresh.set(1);
            drop(fresh);
            // (4) nested flush (which itself ends in a drain)
            SignalRuntime::flush();
        }
    }

    on_main(|| {
        let baseline = settled_count();
        DROPS.with(|d| d.set(0));

        let inner = Signal::new(7_i32);
        let weak_inner = inner.downgrade();
        let carrier: Signal<Reentrant> =
            Signal::new_shared_payload(Reentrant { inner: Some(inner) });
        assert_eq!(settled_count(), baseline + 2);

        drop(carrier);
        SignalRuntime::drain_graveyard();

        assert_eq!(
            DROPS.with(|d| d.get()),
            1,
            "the payload dropped exactly once"
        );
        assert!(
            weak_inner.upgrade().is_none(),
            "the nested drain got `inner`"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "ONE outer drain settled everything: the carrier, the payload's \
             inner cell (reclaimed by the RE-ENTRANT drain), and the cell \
             minted-then-orphaned after that nested drain had already \
             returned — the outer loop must keep looping until quiescent"
        );

        // The runtime is still usable after all that re-entrancy.
        let after = Signal::new(3_i32);
        after.set(4);
        SignalRuntime::flush();
        assert_eq!(
            after.peek(),
            4,
            "runtime coherent after re-entrant teardown"
        );
        drop(after);
        assert_eq!(settled_count(), baseline);
    });
}

/// ATTACK: break a cycle from INSIDE an effect, so the orphaning happens
/// during `flush`'s computation phase and the reclaim must ride that same
/// `flush`'s own trailing drain — with no explicit `drain_graveyard()`
/// anywhere. The effect holds only a `WeakSignal`, so it never extends the
/// cycle's lifetime; the transient upgraded handle inside the effect body
/// must not strand the cell either.
#[test]
fn esc9_cycle_broken_from_inside_an_effect_reclaims_on_that_flush() {
    on_main(|| {
        let baseline = settled_count();
        let comps_before = SignalRuntime::computation_count();

        let ring = build_ring(2);
        let (a, b) = (ring[0].clone(), ring[1].clone());
        drop(ring);
        let weak_a = a.downgrade();
        let weak_b = b.downgrade();

        let trigger = Signal::new(false);
        let handle = {
            let trigger = trigger.clone();
            let weak_a = weak_a.clone();
            guarded_effect(move || {
                if trigger.get() {
                    if let Some(sa) = weak_a.upgrade() {
                        sa.set(Node::Nil);
                    }
                }
            })
        };

        drop(a);
        drop(b); // the ring is now self-sustaining and immortal…
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 3,
            "the 2-ring plus the trigger cell — the ring survives its \
             external handles"
        );
        assert!(weak_a.upgrade().is_some() && weak_b.upgrade().is_some());

        trigger.set(true);
        SignalRuntime::flush(); // …until the effect breaks it, mid-flush.

        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the flush's OWN trailing drain reclaimed both ring cells: the \
             effect's `set` orphaned B, disposing B orphaned A, and the \
             cascade completed without any explicit drain call"
        );
        assert!(
            weak_a.upgrade().is_none() && weak_b.upgrade().is_none(),
            "the effect's transient upgraded handle did not strand the cycle"
        );

        drop(handle);
        drop(trigger);
        assert_eq!(
            settled_count(),
            baseline,
            "trigger reclaims with its effect"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comps_before,
            "the effect computation was disposed with its handle"
        );
    });
}

/// ATTACK: hide the ownership inside an OPAQUE `Rc<dyn Fn>` capture, where
/// no `Signal<_>` appears in the payload's type at all. Reclaim must still
/// be exact: overwriting the payload drops the closure, which drops the
/// captured handle, which orphans the cell.
#[test]
fn esc10_closure_payload_capture_releases_its_handle_on_overwrite() {
    on_main(|| {
        let baseline = settled_count();

        let inner = Signal::new(5_i32);
        let weak = inner.downgrade();
        let f: Rc<dyn Fn() -> i32> = {
            let inner = inner.clone();
            Rc::new(move || inner.peek() * 2)
        };
        drop(inner); // the CLOSURE is now the sole owner of the cell

        let holder: Signal<Option<Rc<dyn Fn() -> i32>>> = Signal::new_shared_payload(Some(f));
        assert_eq!(settled_count(), baseline + 2);
        assert_eq!(
            holder.peek().expect("closure present")(),
            10,
            "the captured handle keeps its cell alive and readable through \
             an entirely opaque payload type"
        );

        holder.set(None);
        assert!(
            weak.upgrade().is_none(),
            "the overwrite dropped the closure, which dropped the last handle"
        );
        assert_eq!(
            settled_count(),
            baseline + 1,
            "exactly the captured cell was reclaimed"
        );
        drop(holder);
        assert_eq!(settled_count(), baseline);
    });
}

/// ATTACK: the same opaque closure capture, but capturing the holder's OWN
/// handle — a self-cycle with NO `Signal` in the payload's type signature.
/// The honest answer is that this leaks exactly like the pinned self-cycle:
/// the `T: Send` bound on `Signal::new` cannot see through an `Rc<dyn Fn>`,
/// so `new_shared_payload`'s greppability is the ONLY line of defence, and
/// this test is the record of that.
#[test]
fn esc11_closure_capturing_its_own_holder_is_an_invisible_self_cycle() {
    on_main(|| {
        let baseline = settled_count();

        let holder: Signal<Option<Rc<dyn Fn() -> i32>>> = Signal::new_shared_payload(None);
        let weak = holder.downgrade();
        let f: Rc<dyn Fn() -> i32> = {
            let holder = holder.clone();
            Rc::new(move || i32::from(holder.is_alive()))
        };
        holder.set(Some(f));

        drop(holder);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "a self-cycle laundered through an `Rc<dyn Fn>` capture is \
             immortal, exactly like the explicit one — the payload TYPE \
             carries no `Signal`, so nothing but the `new_shared_payload` \
             spelling marks the hazard"
        );
        assert!(
            weak.upgrade().is_some(),
            "and the stranded cell is genuinely live, not a tombstone"
        );
    });
}

/// ATTACK: unwind through `update` while the closure holds CLONED handles
/// from a handle-bearing payload. The write-back is skipped, so the cloned
/// vec is dropped by the unwind — releasing handles from a panicking drop
/// path. Nothing may be reclaimed (the cell's own payload still owns every
/// item), the value must survive intact, and the runtime must stay usable.
#[test]
fn esc12_panicking_update_on_a_handle_payload_reclaims_nothing() {
    on_main(|| {
        let baseline = settled_count();

        let items: Vec<Signal<i32>> = (0..4).map(|i| Signal::new(i * 10)).collect();
        let weaks: Vec<WeakSignal<i32>> = items.iter().map(|s| s.downgrade()).collect();
        let list: Signal<Vec<Signal<i32>>> = Signal::new_shared_payload(items);
        assert_eq!(settled_count(), baseline + 5);

        let r = std::panic::catch_unwind(AssertUnwindSafe(|| {
            list.update(|v| {
                v.clear(); // drops the CLONED handles…
                panic!("adversarial unwind mid-update");
            });
        }));
        assert!(r.is_err(), "the closure's panic propagated");

        assert_eq!(
            settled_count(),
            baseline + 5,
            "the unwind dropped only CLONES: the write-back never ran, so \
             the cell still owns all four item cells and nothing reclaims"
        );
        for (i, w) in weaks.iter().enumerate() {
            assert_eq!(
                w.upgrade().expect("item survived the unwind").peek(),
                i as i32 * 10,
                "item {i} intact"
            );
        }
        assert_eq!(
            list.peek().len(),
            4,
            "the payload preserved its pre-update value"
        );

        // The runtime is coherent afterwards, including a normal removal.
        list.update(|v| v.truncate(1));
        assert_eq!(
            settled_count(),
            baseline + 2,
            "a subsequent NON-panicking update reclaims the 3 dropped items \
             normally — the unwind left no stuck state"
        );
        drop(list);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// 4. Reclaim × the computation graph — the sharpest edge of the escape
//    hatch: a cell that a cycle break kills while a COMPUTATION still
//    references it.
// =========================================================================

/// ATTACK: subscribe a live effect to a ring cell (through a transient
/// `upgrade()`, so the effect never co-owns it), then break the ring so the
/// subscribed cell is reclaimed WHILE the computation survives. The
/// computation's dep list now names a disposed key — if `dispose_signal_cell`
/// failed to scrub it, the next flush would index a removed slot and panic
/// with slotmap's opaque "invalid SlotMap key used".
#[test]
fn esc13_computation_subscribed_to_a_reclaimed_ring_cell_flushes_safely() {
    on_main(|| {
        let baseline = settled_count();
        let comps_before = SignalRuntime::computation_count();

        let ring = build_ring(2);
        let (a, b) = (ring[0].clone(), ring[1].clone());
        drop(ring);
        let weak_a = a.downgrade();

        let runs = Rc::new(Cell::new(0_usize));
        let tick = Signal::new(0_i32);
        let handle = {
            let runs = Rc::clone(&runs);
            let tick = tick.clone();
            let weak_a = weak_a.clone();
            guarded_effect(move || {
                runs.set(runs.get() + 1);
                let _ = tick.get();
                if let Some(sa) = weak_a.upgrade() {
                    // Subscribes THIS computation to the ring cell — and the
                    // upgraded handle dies at the end of the statement, so it
                    // never extends the cell's life.
                    let _ = sa.get();
                }
            })
        };
        assert_eq!(runs.get(), 1, "effect ran once at registration");

        // Break the ring at B so A's only remaining owner is its external
        // handle, then drop that: A dies with a live subscriber attached.
        b.set(Node::Nil);
        drop(a);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "A was reclaimed even though a live computation subscribes to it \
             (B + tick survive)"
        );
        assert!(weak_a.upgrade().is_none());

        // The flush must be clean: the disposed key was scrubbed from the
        // computation's deps AND from the dirty queue.
        tick.set(1);
        SignalRuntime::flush();
        assert_eq!(runs.get(), 2, "the effect re-ran exactly once");
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "the flush reclaimed nothing further and disposed nothing twice"
        );

        drop(handle);
        drop(b);
        drop(tick);
        assert_eq!(settled_count(), baseline);
        assert_eq!(SignalRuntime::computation_count(), comps_before);
    });
}

/// ATTACK: the worst-ordered version — reclaim a cell that is simultaneously
/// (a) DIRTY with a pending write, (b) subscribed by a live effect, and (c)
/// disposed from INSIDE another effect's body, mid-flush, by an explicit
/// `drain_graveyard()`. Every one of the graph's key-indexed side tables
/// (dirty queue, computation deps, subscriber list) is holding that key at
/// the moment it dies. Correct behaviour: the flush converges, no panic, the
/// subscribed effect observes the cell as gone, and the counts are exact.
#[test]
fn esc14_reclaiming_a_dirty_subscribed_cell_from_inside_a_flush_is_safe() {
    on_main(|| {
        let baseline = settled_count();
        let comps_before = SignalRuntime::computation_count();

        let victim = Signal::new(0_i32);
        let weak_v = victim.downgrade();
        // The payload becomes the victim's sole owner once we drop `victim`.
        let holder: Signal<Option<Signal<i32>>> = Signal::new_shared_payload(Some(victim.clone()));

        let gate = Signal::new(false);
        let saw_dead = Rc::new(Cell::new(false));
        let reads = Rc::new(Cell::new(0_usize));

        // Reader: subscribes to the victim through a transient upgrade.
        let reader = {
            let gate = gate.clone();
            let weak_v = weak_v.clone();
            let saw_dead = Rc::clone(&saw_dead);
            let reads = Rc::clone(&reads);
            guarded_effect(move || {
                reads.set(reads.get() + 1);
                let _ = gate.get();
                match weak_v.upgrade() {
                    Some(v) => {
                        let _ = v.get();
                    }
                    None => saw_dead.set(true),
                }
            })
        };
        // Killer: on the gate flip it releases the victim's LAST owner and
        // forces the reclaim right there, inside the flush.
        let killer = {
            let gate = gate.clone();
            let holder = holder.clone();
            guarded_effect(move || {
                if gate.get() {
                    holder.set(None);
                    SignalRuntime::drain_graveyard();
                }
            })
        };
        assert_eq!(reads.get(), 1);
        assert!(!saw_dead.get(), "the victim was alive at registration");

        drop(victim); // holder's payload is now the sole owner
                      // Leave a PENDING DIRTY write on the victim's key going into the flush.
        weak_v
            .upgrade()
            .expect("payload still owns the victim")
            .set(5);
        assert_eq!(
            settled_count(),
            baseline + 3,
            "victim + holder + gate are live and the victim is dirty"
        );

        gate.set(true);
        SignalRuntime::flush();

        assert!(
            weak_v.upgrade().is_none(),
            "the victim was reclaimed from inside the flush"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "exactly the victim cell went; holder + gate survive"
        );
        assert!(
            reads.get() >= 2,
            "the reader re-ran on the flush (it was dirtied by the pending \
             victim write and by the gate) — a mid-phase disposal of one of \
             its deps must not cancel a run it was already snapshotted for"
        );
        // NOTE (deliberate non-assertion): whether the reader saw the victim
        // alive or dead on THIS flush depends on which effect the round ran
        // first, which is computation-slot order and not a contract. The
        // dead-observation is asserted on the NEXT flush, where it is
        // order-independent.

        // Runtime still coherent: another write/flush round works, and the
        // reader now unambiguously observes the reclaimed cell as gone.
        gate.set(false);
        SignalRuntime::flush();
        assert!(
            saw_dead.get(),
            "the reader observed the victim as dead through its weak handle \
             rather than reading a reclaimed cell"
        );
        assert!(reads.get() >= 3, "the reader re-ran on the second flush");
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "post-teardown flush is stable"
        );

        drop(reader);
        drop(killer);
        drop(holder);
        drop(gate);
        assert_eq!(settled_count(), baseline);
        assert_eq!(SignalRuntime::computation_count(), comps_before);
    });
}

/// ATTACK: `dispose_signal_cell` does not merely scrub the dead key out of a
/// subscribing computation's dep list — it RECOMPUTES that computation's
/// dirty flag from the surviving deps and writes the result back
/// unconditionally (`graph.rs:1114-1119`). That is a clear-capable
/// assignment sitting on a reclaim path, so reclaiming a cell can in
/// principle CANCEL a re-run some OTHER dep legitimately owed. Set that trap
/// deliberately: dirty the effect through `tick`, then reclaim its unrelated
/// `victim` dep before the flush. The owed run must survive the reclaim.
#[test]
fn esc15_reclaiming_one_dep_must_not_cancel_a_run_another_dep_owes() {
    on_main(|| {
        let baseline = settled_count();
        let comps_before = SignalRuntime::computation_count();

        let victim = Signal::new(100_i32);
        let weak_v = victim.downgrade();
        let holder: Signal<Option<Signal<i32>>> = Signal::new_shared_payload(Some(victim.clone()));
        drop(victim); // the payload is the victim's sole owner

        let tick = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_usize));
        let last_seen = Rc::new(Cell::new(-1_i32));
        let reader = {
            let tick = tick.clone();
            let weak_v = weak_v.clone();
            let runs = Rc::clone(&runs);
            let last_seen = Rc::clone(&last_seen);
            guarded_effect(move || {
                runs.set(runs.get() + 1);
                let t = tick.get();
                // Subscribes to BOTH `tick` and the victim cell.
                last_seen.set(match weak_v.upgrade() {
                    Some(v) => v.get() + t,
                    None => -t,
                });
            })
        };
        assert_eq!((runs.get(), last_seen.get()), (1, 100), "registration run");

        // (1) `tick` is written — the effect is now OWED a run.
        tick.set(7);
        // (2) …and before that run happens, its OTHER dep is reclaimed. This
        //     is the exact moment `dispose_signal_cell` rewrites the effect's
        //     dirty flag from the surviving deps.
        holder.set(None);
        SignalRuntime::drain_graveyard();
        assert!(
            weak_v.upgrade().is_none(),
            "the victim really was reclaimed"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "holder + tick survive; exactly the victim went"
        );

        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            2,
            "the effect ran exactly once for the `tick` write — reclaiming an \
             unrelated dep must not clear a dirty flag that a live dep set"
        );
        assert_eq!(
            last_seen.get(),
            -7,
            "and it ran with the CURRENT `tick` value, having correctly \
             observed the reclaimed dep as gone"
        );

        // The scrubbed dep is genuinely unsubscribed: further flushes are
        // quiescent, not replaying a dead edge.
        SignalRuntime::flush();
        assert_eq!(runs.get(), 2, "no phantom re-run from the scrubbed edge");

        drop(reader);
        drop(holder);
        drop(tick);
        assert_eq!(settled_count(), baseline);
        assert_eq!(SignalRuntime::computation_count(), comps_before);
    });
}

// =========================================================================
// esc16 / esc17 — the (2c) reclaim window.
//
// REFUTER ADDITION. `esc15` pins that reclaiming a dep OUTSIDE a flush
// cannot cancel a run another dep owes. This pair pushes the same attack
// INSIDE the flush, where the reconstruction `dispose_signal_cell` performs
// is no longer sound.
//
// `Graph::enqueue_write` (graph.rs:304-316) records "this computation owes a
// run" in TWO places: the signal's own `dirty` bit AND every subscribing
// `comp.dirty`. `flush_graph` phase (2b) (graph.rs:637-646) clears the
// SIGNAL bits at the top of a round while the COMP bits stay set — they are
// what phase (2d) (graph.rs:788-800) later snapshots to decide who runs.
//
// Between those two points, `dispose_signal_cell` RECONSTRUCTS a
// subscriber's dirty flag from the surviving deps' SIGNAL bits and assigns
// it unconditionally (`comp.dirty = still_dirty`, graph.rs:1117-1119). In
// that window every surviving signal bit is already false, so the
// reconstruction yields `false` and CLEARS a run that a live dep genuinely
// owes — the exact "over-suppress a still-needed sibling recompute" outcome
// the function's own rustdoc (graph.rs:1078-1081) says it must never cause.
//
// The two tests are the same graph, the same writes, and the same end state
// (the victim is reclaimed either way). The ONLY difference is WHEN the
// drain runs, which isolates the defect to the reclaim path.
// =========================================================================

/// Shared body for the esc16/esc17 pair. `drain_mid_flush` selects whether
/// the reclaim lands inside flush phase (2c) or after the flush. Returns
/// `(effect_runs, last_value_the_effect_saw)`.
fn owed_run_vs_reclaim(drain_mid_flush: bool) -> (usize, i32) {
    let victim = Signal::new(100_i32);
    let weak_v = victim.downgrade();
    let holder: Signal<Option<Signal<i32>>> = Signal::new_shared_payload(Some(victim.clone()));
    drop(victim); // the payload is now the victim's sole owner

    // `a` is the dep that will OWE the effect a run; `src` drives the derived.
    let a = Signal::new(0_i32);
    let src = Signal::new(0_i32);

    let runs = Rc::new(Cell::new(0_usize));
    let last_seen = Rc::new(Cell::new(-1_i32));
    let reader = {
        let a = a.clone();
        let weak_v = weak_v.clone();
        let runs = Rc::clone(&runs);
        let last_seen = Rc::clone(&last_seen);
        guarded_effect(move || {
            runs.set(runs.get() + 1);
            let av = a.get();
            // Subscribes to BOTH `a` and the victim cell.
            last_seen.set(match weak_v.upgrade() {
                Some(v) => v.get() + av,
                None => -av,
            });
        })
    };
    assert_eq!((runs.get(), last_seen.get()), (1, 100), "registration run");

    // The derived performs NO write — it only drains. Keeping it write-free
    // means the divergence below cannot be blamed on an in-closure write.
    let killer = {
        let src = src.clone();
        derived(move || {
            let s = src.get();
            if s != 0 && drain_mid_flush {
                SignalRuntime::drain_graveyard();
            }
            s
        })
    };

    // Release the victim's last owner BEFORE the flush: its key is on the
    // graveyard awaiting a drain, but no dispose has happened yet.
    holder.set(None);

    // The effect is now OWED a run for `a`; the derived is owed a recompute.
    a.set(7);
    src.set(1);

    SignalRuntime::flush();
    SignalRuntime::flush();

    assert!(
        weak_v.upgrade().is_none(),
        "the victim is reclaimed in BOTH arms — only the timing differs"
    );

    let out = (runs.get(), last_seen.get());
    drop(reader);
    drop(killer);
    drop(holder);
    drop(a);
    drop(src);
    out
}

/// CONTROL arm: the reclaim lands after the flush, outside every phase
/// window. The owed run happens normally. (`upgrade()` already reads `None`
/// pre-drain — the esc5 contract — so the effect correctly computes `-a`.)
#[test]
fn esc16_owed_run_survives_a_dep_reclaim_outside_the_flush() {
    on_main(|| {
        let baseline = settled_count();
        let (runs, last_seen) = owed_run_vs_reclaim(false);
        assert_eq!(runs, 2, "the effect ran for the `a` write it was owed");
        assert_eq!(last_seen, -7, "and it ran with the CURRENT `a` value");
        // `baseline` exactly: the killer's handle owns the derived as a UNIT
        // (output cell AND recompute computation), so dropping it retired the
        // pair at the drain. The victim / `a` / `src` / holder cells all
        // reclaimed too — nothing survives.
        assert_eq!(
            settled_count(),
            baseline,
            "every cell reclaimed — the derived retired whole with its handle"
        );
    });
}

/// ATTACK arm — the D4 defect witness, now GREEN (fixed in `bb4a2870e`).
///
/// Identical graph and writes to esc16; the reclaim merely moves into flush
/// phase (2c). Pre-fix, `dispose_signal_cell` rebuilt the effect's dirty flag
/// from `a`'s SIGNAL bit — which phase (2b) already cleared this round — and
/// assigned `false` over the `true` that `a.set(7)` legitimately set, so
/// phase (2d) snapshotted an effect no longer marked dirty and the owed run
/// was dropped — silently and permanently (the effect froze at its
/// registration-time value with `has_pending()` false, so no host wake would
/// ever repair it). The fix makes the reconstruction live-dep-conditional:
/// reclaiming an unrelated dep can no longer clear a dirty flag a LIVE dep
/// set.
#[test]
fn esc17_dep_reclaim_during_the_derived_phase_must_not_cancel_an_owed_run() {
    on_main(|| {
        let baseline = settled_count();
        let (runs, last_seen) = owed_run_vs_reclaim(true);
        assert_eq!(
            runs, 2,
            "the effect must run for the `a` write it was OWED; reclaiming its \
             unrelated `victim` dep during flush phase (2c) must not clear a \
             dirty flag that a LIVE dep set (graph.rs:1117-1119)"
        );
        assert_eq!(
            last_seen, -7,
            "and it must observe the current `a`, not stay frozen at its \
             registration-time value"
        );
        // Same accounting as esc16 — the derived retired whole with its handle.
        assert_eq!(
            settled_count(),
            baseline,
            "every cell reclaimed — the derived retired whole with its handle"
        );
    });
}
