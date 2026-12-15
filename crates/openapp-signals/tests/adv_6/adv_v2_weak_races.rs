//! ADVERSARIAL V2 suite — lens: **`WeakSignal` semantics**.
//!
//! `v2_ownership_witnesses.rs` states the contract; this file tries to BREAK
//! its fourth clause — *"`WeakSignal` observes, never extends"*. Every test
//! below is an attack on a seam where a weak handle could plausibly hand out
//! a dangling owner, keep a cell alive, or resurrect a corpse:
//!
//! * the **graveyard window** — the interval between the last strong drop
//!   (token dead, cell physically still in the slotmap) and the drain;
//! * **payload `Drop` re-entry** — an upgrade issued from inside a payload
//!   being destroyed BY the drain, for itself and for cross-linked siblings
//!   in the same batch (including a re-entrant drain from inside that `Drop`);
//! * **derived output cells** — whose computation still holds the raw key and
//!   keeps writing after the owning handle is gone;
//! * **slot reuse** — 100 mint/drain generations, plus a payload that MINTS
//!   fresh cells into the slot it just freed, mid-drain, under a stale weak;
//! * **panic unwind** — the owner destroyed by an unwinding stack;
//! * **ownership batons** — passing sole ownership hand-to-hand THROUGH
//!   `upgrade()` so the strong count must never touch zero.
//!
//! The load-bearing invariant every test triangulates on:
//!
//! > `upgrade()` returns `Some` **iff** an owning handle survives, and any
//! > handle it returns is backed by a cell that is genuinely readable.
//!
//! A weak that upgrades to a removed cell would not fail here quietly — the
//! `peek()` that follows every upgrade in this file would panic with
//! `dropped_signal_panic`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_signals::{
    derived, guarded_effect, Signal, SignalRuntime, SignalScope, SignalSetFallback, WeakSignal,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (the house
// idiom, copied verbatim from `v2_ownership_witnesses.rs`: libtest runs test
// fns on a thread pool and the runtime pins to first touch).
// =========================================================================

use openapp_test_worker::on_main;

/// Drain first so sibling-test residue never skews a count delta.
fn settled_count() -> usize {
    SignalRuntime::drain_graveyard();
    SignalRuntime::signal_count()
}

// =========================================================================
// Shared probe payloads. All of them own/observe handles, so they are `!Send`
// and can only be minted through the `new_shared_payload` escape hatch —
// which is exactly the surface where a weak-upgrade-from-`Drop` can happen.
// =========================================================================

thread_local! {
    /// Ordered log of what each probe payload's `Drop` observed.
    static DROP_LOG: RefCell<Vec<DropObservation>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug, PartialEq, Eq)]
struct DropObservation {
    name: &'static str,
    /// `Some(value)` if the observed weak upgraded AND the upgraded handle was
    /// readable; `None` if `upgrade()` returned `None`.
    watched: Option<i32>,
    /// Live cell count observed from inside the `Drop` (only recorded by the
    /// re-entrant-drain probe; `None` elsewhere).
    cells_seen: Option<usize>,
}

fn take_log() -> Vec<DropObservation> {
    DROP_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

fn log(obs: DropObservation) {
    DROP_LOG.with(|l| l.borrow_mut().push(obs));
}

/// A payload that, while dying, upgrades a weak back-reference to ITSELF and a
/// weak to a sibling cell — and reads through whatever it gets.
struct SelfAndSiblingProbe {
    name: &'static str,
    me: Option<WeakSignal<SelfAndSiblingProbe>>,
    sibling: Option<WeakSignal<i32>>,
}

impl Drop for SelfAndSiblingProbe {
    fn drop(&mut self) {
        // Upgrading a weak to the very cell whose payload this IS must fail:
        // the last owning handle is what queued this cell for disposal.
        // If this ever yields `Some`, the `peek()` below hands the caller a
        // handle to an already-removed cell (the v1 use-after-reclaim class,
        // resurrected through the weak surface).
        let self_alive = self
            .me
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|s| s.is_alive());
        assert_eq!(
            self_alive, None,
            "{}: upgrading a weak to my own dying cell must be None",
            self.name
        );
        // The sibling weak: whatever it yields must be READABLE. `peek()` from
        // inside a payload drop also proves the drain released its graph borrow
        // before running user `Drop` code.
        let watched = self
            .sibling
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|s| s.peek());
        log(DropObservation {
            name: self.name,
            watched,
            cells_seen: None,
        });
    }
}

/// A payload that OWNS one cell's last strong handle and WATCHES another's.
struct CrossLinkProbe {
    name: &'static str,
    _owns: Option<Signal<i32>>,
    watches: Option<WeakSignal<i32>>,
}

impl Drop for CrossLinkProbe {
    fn drop(&mut self) {
        let watched = self
            .watches
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|s| s.peek());
        log(DropObservation {
            name: self.name,
            watched,
            cells_seen: None,
        });
    }
}

thread_local! {
    /// Handles minted from inside a drain-driven `Drop` (t13). Kept out of the
    /// dying payload so they genuinely outlive it.
    static KEEPER: RefCell<Vec<Signal<i32>>> = const { RefCell::new(Vec::new()) };
}

/// A payload that, mid-drain, orphans a sibling, forces its slot to be freed,
/// then MINTS fresh cells into the recycled slots before consulting a stale
/// weak to the sibling it just killed.
struct SlotThiefProbe {
    name: &'static str,
    owns: RefCell<Option<Signal<i32>>>,
    watches: WeakSignal<i32>,
}

impl Drop for SlotThiefProbe {
    fn drop(&mut self) {
        // 1. Orphan the sibling, 2. free its slot NOW (mid-drain)…
        drop(self.owns.borrow_mut().take());
        SignalRuntime::drain_graveyard();
        // 3. …and mint fresh cells, which the slotmap free list hands the
        //    just-recycled slots (this payload's own cell was removed before
        //    this `Drop` ran, so its slot is free too).
        KEEPER.with(|k| {
            let mut k = k.borrow_mut();
            for i in 0..4_i32 {
                k.push(Signal::new(1000 + i));
            }
        });
        // 4. The stale weak must STILL be dead — a slotmap key recycled into a
        //    brand-new live cell must never satisfy an old weak.
        let watched = self.watches.upgrade().map(|s| s.peek());
        log(DropObservation {
            name: self.name,
            watched,
            cells_seen: Some(SignalRuntime::signal_count()),
        });
    }
}

/// A payload that runs a FULL `SignalRuntime::flush()` — user effects and all
/// — from inside its own drain-driven `Drop`, while holding a weak to the very
/// cell being disposed.
struct FlushingProbe {
    name: &'static str,
    /// `false` for the seed payload the real probe overwrites — an inert seed
    /// keeps the effect-run accounting below unambiguous.
    armed: bool,
    me: Option<WeakSignal<FlushingProbe>>,
    trigger: Signal<i32>,
}

impl Drop for FlushingProbe {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        // Dirty a live signal and pump a whole frame's flush from inside the
        // drain: subscriber notification, effect bodies, and the flush's own
        // trailing graveyard drain all re-enter while the outer drain is
        // mid-batch and this very cell has just been removed.
        self.trigger.set(7);
        SignalRuntime::flush();
        let self_alive = self
            .me
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|s| s.is_alive());
        assert_eq!(
            self_alive, None,
            "{}: a nested flush must not resurrect the cell being disposed",
            self.name
        );
        log(DropObservation {
            name: self.name,
            watched: Some(self.trigger.peek()),
            cells_seen: Some(SignalRuntime::signal_count()),
        });
    }
}

/// A payload that releases a sibling's last strong handle and then re-enters
/// `drain_graveyard()` from inside its own drain-driven `Drop`.
struct ReentrantDrainProbe {
    name: &'static str,
    owns: RefCell<Option<Signal<i32>>>,
    watches: Option<WeakSignal<i32>>,
}

impl Drop for ReentrantDrainProbe {
    fn drop(&mut self) {
        // Release the sibling's LAST strong handle from inside this Drop —
        // the key lands on the graveyard while an outer drain is mid-batch.
        drop(self.owns.borrow_mut().take());
        // Re-enter the drain. The outer drain already `mem::take`-d its batch,
        // so this inner call must dispose the just-orphaned sibling without
        // double-disposing anything the outer loop still holds.
        SignalRuntime::drain_graveyard();
        let watched = self
            .watches
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|s| s.peek());
        log(DropObservation {
            name: self.name,
            watched,
            cells_seen: Some(SignalRuntime::signal_count()),
        });
    }
}

// =========================================================================
// t01 — the graveyard window: physically present, ownership-wise dead.
// =========================================================================

#[test]
fn t01_upgrade_is_none_inside_the_graveyard_window() {
    on_main(|| {
        let baseline = settled_count();

        let s = Signal::new(31_i32);
        let weak = s.downgrade();
        assert_eq!(
            weak.upgrade().expect("owner alive").peek(),
            31,
            "upgrade works while the owner lives"
        );

        drop(s);
        // NO drain yet. The cell is still in the slotmap…
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "graveyard window: the cell is physically present pre-drain"
        );
        // …but ownership is already over, so the weak must refuse.
        assert!(
            weak.upgrade().is_none(),
            "upgrade must be None in the graveyard window, NOT keyed on \
             physical cell presence"
        );
        // A weak cloned *inside* the window is equally dead, and cloning a
        // dead weak must not panic.
        let cloned_in_window = weak.clone();
        assert!(
            cloned_in_window.upgrade().is_none(),
            "a weak cloned inside the graveyard window is dead too"
        );

        assert_eq!(settled_count(), baseline, "drain reclaims the orphan");
        assert!(weak.upgrade().is_none(), "still None after the drain");
        assert!(
            cloned_in_window.upgrade().is_none(),
            "the window-cloned weak is still None after the drain"
        );
    });
}

// =========================================================================
// t02 — an upgraded handle is a FULL co-owner (it defers reclaim), and the
//       weak tracks the HANDLE, never the mint scope.
// =========================================================================

#[test]
fn t02_upgraded_handle_is_a_full_co_owner_and_outlives_the_mint_scope() {
    on_main(|| {
        let baseline = settled_count();

        let scope = SignalScope::new();
        let s = scope.run(|| Signal::new(1_i32));
        let weak = s.downgrade();

        // v2: scopes own COMPUTATIONS. The mint scope's death must touch
        // neither the cell nor the weak.
        drop(scope);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            weak.upgrade().expect("handle still owns the cell").peek(),
            1,
            "the mint scope's death must not kill the weak"
        );

        // Park an upgraded handle somewhere long-lived, then lose the original.
        let parked = weak.upgrade().expect("owner alive");
        // A weak taken FROM an upgraded handle must be indistinguishable from
        // one taken from the original — same cell, same fate.
        let weak_of_upgraded = parked.downgrade();
        drop(s);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the upgraded handle co-owns: the drain must NOT reclaim"
        );
        parked.set(2);
        SignalRuntime::flush();
        assert_eq!(
            parked.peek(),
            2,
            "the resurrected-by-upgrade owner writes fine"
        );
        assert_eq!(
            weak.upgrade().expect("parked owner alive").peek(),
            2,
            "the weak still upgrades through the parked owner"
        );
        assert_eq!(
            weak_of_upgraded
                .upgrade()
                .expect("parked owner alive")
                .peek(),
            2,
            "a weak taken from an upgraded handle observes the same cell"
        );

        drop(parked);
        assert!(
            weak.upgrade().is_none(),
            "dropping the last (upgraded) owner kills the weak immediately"
        );
        assert!(
            weak_of_upgraded.upgrade().is_none(),
            "both weaks die together — one cell, one ownership fate"
        );
        assert_eq!(settled_count(), baseline, "and the drain reclaims");
    });
}

// =========================================================================
// t03 — a weak to a DERIVED output cell: the computation outlives the handle
//       and keeps writing through the raw key. It must not resurrect.
// =========================================================================

#[test]
fn t03_weak_to_derived_output_dies_with_handle_and_recompute_never_resurrects() {
    on_main(|| {
        let baseline = settled_count();
        let comps_baseline = SignalRuntime::computation_count();

        let scope = SignalScope::new();
        let src = Signal::new(1_i32);
        let d = {
            let src = src.clone();
            scope.run(move || derived(move || src.get() * 2))
        };
        let weak = d.downgrade();
        SignalRuntime::flush();
        assert_eq!(weak.upgrade().expect("derived handle alive").peek(), 2);
        assert_eq!(
            settled_count(),
            baseline + 2,
            "source + derived output cells"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comps_baseline + 1,
            "the derived computation is registered in the scope"
        );

        // Lose the derived's ONLY owning handle. The computation survives (the
        // scope owns it) and still holds the output's raw key.
        drop(d);
        assert!(
            weak.upgrade().is_none(),
            "the derived output cell has no owner left"
        );

        // A recompute now runs against a cell in the graveyard window and then
        // against a reclaimed key. Neither may panic, and neither may hand the
        // weak a live handle back.
        src.set(5);
        SignalRuntime::flush();
        assert!(
            weak.upgrade().is_none(),
            "a recompute through the raw output key must not resurrect the weak"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the ownerless derived output was reclaimed even though its \
             computation is alive and dirty"
        );

        src.set(9);
        SignalRuntime::flush();
        assert!(
            weak.upgrade().is_none(),
            "recompute against a fully reclaimed output key stays dead"
        );
        assert_eq!(SignalRuntime::signal_count(), baseline + 1);
        assert_eq!(src.peek(), 9, "the surviving source is unharmed");

        drop(scope);
        assert_eq!(
            SignalRuntime::computation_count(),
            comps_baseline,
            "scope drop swept the computation"
        );
        drop(src);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t04 — the owner is destroyed by a PANIC UNWIND (inside a scope that is
//       itself unwinding). The graveyard must not be skipped or corrupted,
//       and the weak must be honestly dead.
// =========================================================================

#[test]
fn t04_weak_dies_when_its_owner_is_lost_to_a_panic_unwind() {
    on_main(|| {
        let baseline = settled_count();
        let stash: Rc<RefCell<Option<WeakSignal<i32>>>> = Rc::new(RefCell::new(None));

        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {})); // the unwind below is deliberate
        let result = {
            let stash = Rc::clone(&stash);
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let scope = SignalScope::new();
                scope.run(|| {
                    let s = Signal::new(42_i32);
                    *stash.borrow_mut() = Some(s.downgrade());
                    assert_eq!(
                        stash
                            .borrow()
                            .as_ref()
                            .expect("just stored")
                            .upgrade()
                            .expect("owner alive")
                            .peek(),
                        42
                    );
                    panic!("adversarial unwind with the sole owner on the stack");
                })
            }))
        };
        std::panic::set_hook(prev_hook);
        assert!(result.is_err(), "the deliberate panic must have unwound");

        let weak = stash.borrow().clone().expect("weak was stashed pre-panic");
        assert!(
            weak.upgrade().is_none(),
            "the unwind destroyed the sole owner — upgrade must be None"
        );
        assert_eq!(
            settled_count(),
            baseline,
            "the token's Drop ran during the unwind and the drain reclaimed"
        );
        // The graveyard is still healthy after the unwind: a fresh
        // mint/drop/drain cycle behaves exactly as before.
        let fresh = Signal::new(1_i32);
        let fresh_weak = fresh.downgrade();
        drop(fresh);
        assert!(fresh_weak.upgrade().is_none());
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t05 — upgrade from inside a payload `Drop` that the drain is running:
//       self must be None, a still-owned sibling must be READABLE.
// =========================================================================

#[test]
fn t05_upgrade_inside_dying_payload_drop_self_none_sibling_readable() {
    on_main(|| {
        let baseline = settled_count();
        let _ = take_log();

        let sibling = Signal::new(7_i32);
        let cell: Signal<SelfAndSiblingProbe> = Signal::new_shared_payload(SelfAndSiblingProbe {
            name: "seed",
            me: None,
            sibling: None,
        });
        // Overwrite the seed with a payload holding a weak to its OWN cell.
        // (The seed's own `Drop` runs inside `set`'s post-borrow payload drop —
        // the first assertion this test makes about drop placement.)
        cell.set(SelfAndSiblingProbe {
            name: "victim",
            me: Some(cell.downgrade()),
            sibling: Some(sibling.downgrade()),
        });
        assert_eq!(
            take_log(),
            vec![DropObservation {
                name: "seed",
                watched: None,
                cells_seen: None
            }],
            "the overwritten payload drops during `set`, outside the graph borrow"
        );
        assert_eq!(settled_count(), baseline + 2);

        drop(cell);
        assert!(
            take_log().is_empty(),
            "payload destruction is DEFERRED to the drain, not run at handle drop"
        );

        SignalRuntime::drain_graveyard();
        assert_eq!(
            take_log(),
            vec![DropObservation {
                name: "victim",
                watched: Some(7),
                cells_seen: None
            }],
            "during its drain-driven Drop the payload saw: self-weak dead \
             (asserted inside the Drop), sibling weak alive AND readable"
        );
        assert_eq!(SignalRuntime::signal_count(), baseline + 1);
        assert_eq!(sibling.peek(), 7, "the sibling survived the whole dance");

        drop(sibling);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t06 — cross-linked payloads in ONE drain batch. Each payload watches a cell
//       the OTHER payload owns. `upgrade()` must never hand out a cell whose
//       owner already died earlier in the same batch.
// =========================================================================

#[test]
fn t06_cross_linked_batch_upgrade_never_hands_out_a_dangling_cell() {
    on_main(|| {
        let baseline = settled_count();
        let _ = take_log();

        let x = Signal::new(100_i32);
        let y = Signal::new(200_i32);

        let a: Signal<CrossLinkProbe> = Signal::new_shared_payload(CrossLinkProbe {
            name: "a-seed",
            _owns: None,
            watches: None,
        });
        let b: Signal<CrossLinkProbe> = Signal::new_shared_payload(CrossLinkProbe {
            name: "b-seed",
            _owns: None,
            watches: None,
        });
        a.set(CrossLinkProbe {
            name: "A",
            _owns: Some(x.clone()),
            watches: Some(y.downgrade()),
        });
        b.set(CrossLinkProbe {
            name: "B",
            _owns: Some(y.clone()),
            watches: Some(x.downgrade()),
        });
        let _ = take_log(); // discard the two seed drops
        let weak_x = x.downgrade();
        let weak_y = y.downgrade();
        // The payloads now hold the ONLY strong handles to x and y.
        drop(x);
        drop(y);
        assert!(weak_x.upgrade().is_some(), "x is owned by A's payload");
        assert!(weak_y.upgrade().is_some(), "y is owned by B's payload");
        assert_eq!(settled_count(), baseline + 4);

        drop(a);
        drop(b);
        SignalRuntime::drain_graveyard();

        // A dies first (push order): it still sees y (owned by B's payload,
        // not yet dropped) and its own release of x orphans x. B dies next:
        // x's owner is gone, so B's watch must refuse — if it returned `Some`,
        // the `peek()` inside `CrossLinkProbe::drop` would panic on a cell
        // queued for reclaim.
        assert_eq!(
            take_log(),
            vec![
                DropObservation {
                    name: "A",
                    watched: Some(200),
                    cells_seen: None
                },
                DropObservation {
                    name: "B",
                    watched: None,
                    cells_seen: None
                },
            ],
            "in-batch cross-links: upgrade is Some IFF a strong owner survives"
        );
        assert!(weak_x.upgrade().is_none());
        assert!(weak_y.upgrade().is_none());
        assert_eq!(
            settled_count(),
            baseline,
            "the whole cross-linked cluster reclaimed"
        );
    });
}

// =========================================================================
// t07 — a re-entrant `drain_graveyard()` issued from inside a payload `Drop`
//       that the OUTER drain is running.
// =========================================================================

#[test]
fn t07_reentrant_drain_from_inside_a_dying_payload_kills_the_sibling() {
    on_main(|| {
        let baseline = settled_count();
        let _ = take_log();

        let sibling = Signal::new(55_i32);
        let weak_sibling = sibling.downgrade();
        let cell: Signal<ReentrantDrainProbe> = Signal::new_shared_payload(ReentrantDrainProbe {
            name: "seed",
            owns: RefCell::new(None),
            watches: None,
        });
        cell.set(ReentrantDrainProbe {
            name: "reentrant",
            owns: RefCell::new(Some(sibling)),
            watches: Some(weak_sibling.clone()),
        });
        let _ = take_log();
        assert_eq!(settled_count(), baseline + 2);

        drop(cell);
        SignalRuntime::drain_graveyard();

        // Inside its Drop the probe released the sibling's last handle and
        // re-entered the drain: the sibling must be GONE by the time the same
        // Drop body upgrades its weak (`watched: None`) and the count it read
        // must reflect the inner drain having reclaimed it (baseline: its own
        // cell was already removed before the payload drop ran).
        assert_eq!(
            take_log(),
            vec![DropObservation {
                name: "reentrant",
                watched: None,
                cells_seen: Some(baseline)
            }],
            "the re-entrant drain reclaimed the sibling and the weak refuses it"
        );
        assert!(weak_sibling.upgrade().is_none());
        assert_eq!(
            settled_count(),
            baseline,
            "no double-dispose, no leftover: the nested drain composed cleanly"
        );
    });
}

// =========================================================================
// t08 — the weak-only registry pattern: observe many, own none.
// =========================================================================

#[test]
fn t08_weak_only_registry_never_extends_lifetime_and_prunes() {
    on_main(|| {
        const N: usize = 20;
        let baseline = settled_count();

        let mut owners: Vec<Option<Signal<u32>>> = Vec::new();
        let mut registry: Vec<WeakSignal<u32>> = Vec::new();
        for i in 0..N {
            let s = Signal::new(i as u32);
            registry.push(s.downgrade());
            owners.push(Some(s));
        }
        assert_eq!(settled_count(), baseline + N, "registry added no ownership");

        // Drop every odd owner.
        for (i, slot) in owners.iter_mut().enumerate() {
            if i % 2 == 1 {
                *slot = None;
            }
        }
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + N / 2,
            "the weak-only registry did NOT keep the orphaned halves alive"
        );
        for (i, w) in registry.iter().enumerate() {
            match w.upgrade() {
                Some(s) => {
                    assert_eq!(i % 2, 0, "only even indices still have owners");
                    assert_eq!(s.peek(), i as u32, "an upgraded handle reads its own value");
                }
                None => assert_eq!(i % 2, 1, "odd indices are dead"),
            }
        }
        registry.retain(|w| w.upgrade().is_some());
        assert_eq!(registry.len(), N / 2, "prune keeps exactly the live half");

        owners.clear();
        SignalRuntime::drain_graveyard();
        assert!(
            registry.iter().all(|w| w.upgrade().is_none()),
            "all owners gone → every registry entry is dead"
        );
        registry.retain(|w| w.upgrade().is_some());
        assert!(registry.is_empty());
        assert_eq!(SignalRuntime::signal_count(), baseline);
    });
}

// =========================================================================
// t09 — 100 mint/drop/drain generations. The slotmap allocator hands the same
//       physical slot out over and over; every stale weak must stay dead.
// =========================================================================

#[test]
fn t09_hundred_generations_no_false_positive_upgrade_from_slot_reuse() {
    on_main(|| {
        const GENERATIONS: usize = 100;
        let baseline = settled_count();

        let mut dead: Vec<WeakSignal<u64>> = Vec::new();
        for generation in 0..GENERATIONS {
            let s = Signal::new(generation as u64);
            let w = s.downgrade();
            assert_eq!(
                w.upgrade()
                    .expect("this generation's owner is alive")
                    .peek(),
                generation as u64,
                "generation {generation} upgrades to its OWN value"
            );
            drop(s);
            // Drain immediately so the freed slot is a reuse candidate for the
            // NEXT generation's mint — the whole point of the attack.
            SignalRuntime::drain_graveyard();
            assert_eq!(
                SignalRuntime::signal_count(),
                baseline,
                "generation {generation} left nothing behind"
            );
            dead.push(w);
            for (older, w) in dead.iter().enumerate() {
                assert!(
                    w.upgrade().is_none(),
                    "generation {older}'s weak came back to life at generation \
                     {generation} — token/slot reuse produced a false-positive upgrade"
                );
            }
        }
        assert_eq!(dead.len(), GENERATIONS);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t10 — ownership baton: sole ownership is passed hand-to-hand THROUGH
//       `upgrade()`, so the strong count must never touch zero.
// =========================================================================

#[test]
fn t10_ownership_baton_through_upgrade_never_drops_the_cell() {
    on_main(|| {
        const ROUNDS: i32 = 200;
        let baseline = settled_count();

        let mut current = Signal::new(0_i32);
        let weak = current.downgrade();
        for round in 0..ROUNDS {
            // Take a second owner BEFORE releasing the first — if `upgrade`
            // handed back a non-owning handle (or the token were per-handle
            // rather than per-cell), the `drop(current)` below would orphan
            // the cell and the next `set` would trip `dropped_signal_panic`.
            let next = weak
                .upgrade()
                .unwrap_or_else(|| panic!("round {round}: the baton was dropped"));
            drop(current);
            next.set(round);
            current = next;
            if round % 7 == 0 {
                SignalRuntime::drain_graveyard();
            }
            assert_eq!(
                SignalRuntime::signal_count(),
                baseline + 1,
                "round {round}: exactly one cell, continuously owned"
            );
        }
        SignalRuntime::flush();
        assert_eq!(
            current.peek(),
            ROUNDS - 1,
            "the baton carried the value through"
        );
        drop(current);
        assert!(weak.upgrade().is_none());
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t11 — an effect holding ONLY a weak: its dep cell loses its owner between
//       the write and the flush that reruns it.
// =========================================================================

#[test]
fn t11_effect_holding_only_a_weak_sees_none_when_owner_dies_mid_flush() {
    on_main(|| {
        let baseline = settled_count();
        let comps_baseline = SignalRuntime::computation_count();

        let s = Signal::new(1_i32);
        let weak = s.downgrade();
        let hits = Rc::new(Cell::new(0_u32));
        let misses = Rc::new(Cell::new(0_u32));
        let seen = Rc::new(Cell::new(0_i32));

        let scope = SignalScope::new();
        let handle = {
            let weak = weak.clone();
            let hits = Rc::clone(&hits);
            let misses = Rc::clone(&misses);
            let seen = Rc::clone(&seen);
            scope.run(move || {
                guarded_effect(move || match weak.upgrade() {
                    // `get` (not `peek`) so the effect really subscribes.
                    Some(sig) => {
                        seen.set(sig.get());
                        hits.set(hits.get() + 1);
                    }
                    None => misses.set(misses.get() + 1),
                })
            })
        };
        assert_eq!(hits.get(), 1, "the effect runs once at registration");
        assert_eq!(misses.get(), 0);
        assert_eq!(seen.get(), 1);
        assert_eq!(
            SignalRuntime::computation_count(),
            comps_baseline + 1,
            "the effect is registered"
        );

        s.set(2);
        // Owner dies BEFORE the flush that will rerun the dirty effect: the
        // flush now processes a dirty cell that nobody owns.
        drop(s);
        assert!(
            weak.upgrade().is_none(),
            "an effect's subscription edge is not ownership"
        );
        SignalRuntime::flush();
        assert_eq!(
            (hits.get(), misses.get()),
            (1, 1),
            "the effect reran on the dirty edge and its weak correctly refused"
        );
        assert_eq!(seen.get(), 1, "the effect never observed the orphan write");
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "the flush's drain reclaimed the ownerless dep cell"
        );

        // A second flush over a computation whose only dep was reclaimed must
        // be inert and panic-free.
        SignalRuntime::flush();
        assert_eq!((hits.get(), misses.get()), (1, 1), "no spurious reruns");

        drop(handle);
        drop(scope);
        assert_eq!(SignalRuntime::computation_count(), comps_baseline);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t12 — `Signal::update`'s clone-out/write-back path transiently DOUBLES the
//       strong count of a handle-bearing payload. The weak must track the real
//       ownership, not the transient.
// =========================================================================

#[test]
fn t12_update_payload_overwrite_releases_last_strong_and_kills_the_weak() {
    on_main(|| {
        let baseline = settled_count();

        let inner = Signal::new(5_i32);
        let weak = inner.downgrade();
        // Move the ONLY strong handle into a carrier's payload.
        let carrier: Signal<Option<Signal<i32>>> = Signal::new_shared_payload(Some(inner));
        assert_eq!(settled_count(), baseline + 2);
        assert_eq!(
            weak.upgrade().expect("the payload owns it").peek(),
            5,
            "a weak upgrades through a payload-held owner"
        );

        // `update` clone-reads the payload out (strong 1→2), runs the closure
        // outside the graph borrow (2→1 when the clone is overwritten), writes
        // back and drops the old payload (1→0) AFTER the borrow releases.
        carrier.update(|slot| {
            assert!(
                weak.upgrade().is_some(),
                "mid-closure: the cell's payload AND update's local clone own it"
            );
            *slot = None; // release update's local clone
            assert!(
                weak.upgrade().is_some(),
                "mid-closure: the cell's payload is STILL the owner — the weak \
                 must not report death on a transient count dip"
            );
        });
        assert!(
            weak.upgrade().is_none(),
            "the update's write-back released the last strong handle"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 2,
            "graveyard window: the orphan is present but unownable"
        );
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline + 1,
            "the drain reclaimed the payload-orphaned cell"
        );
        assert!(weak.upgrade().is_none());

        drop(carrier);
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t13 — mid-drain SLOT RECYCLING: a dying payload kills a sibling, drains to
//       free its slotmap slot, mints fresh cells into the recycled slots, and
//       only then consults a stale weak to the sibling.
// =========================================================================

#[test]
fn t13_stale_weak_never_upgrades_into_a_recycled_slot() {
    on_main(|| {
        let baseline = settled_count();
        let _ = take_log();
        KEEPER.with(|k| k.borrow_mut().clear());

        let victim = Signal::new(-1_i32);
        let weak_victim = victim.downgrade();
        // The carrier's payload takes the victim's ONLY strong handle.
        let carrier: Signal<SlotThiefProbe> = Signal::new_shared_payload(SlotThiefProbe {
            name: "thief",
            owns: RefCell::new(Some(victim)),
            watches: weak_victim.clone(),
        });
        assert_eq!(settled_count(), baseline + 2);

        drop(carrier);
        assert!(
            weak_victim.upgrade().is_some(),
            "the carrier's PAYLOAD still owns the victim even though the \
             carrier's own handle is gone"
        );

        SignalRuntime::drain_graveyard();
        assert_eq!(
            take_log(),
            vec![DropObservation {
                name: "thief",
                watched: None,
                cells_seen: Some(baseline + 4)
            }],
            "after freeing the victim's slot and minting 4 fresh cells into the \
             recycled slots, the stale weak still refuses to upgrade"
        );
        assert!(
            weak_victim.upgrade().is_none(),
            "and it stays dead once the drain unwinds back out"
        );
        assert_eq!(SignalRuntime::signal_count(), baseline + 4);

        // The recycled slots hold genuinely new, readable cells.
        KEEPER.with(|k| {
            let k = k.borrow();
            assert_eq!(k.len(), 4);
            for (i, s) in k.iter().enumerate() {
                assert_eq!(
                    s.peek(),
                    1000 + i as i32,
                    "cell {i} minted inside the drain reads its own value"
                );
            }
        });
        assert!(
            weak_victim.upgrade().is_none(),
            "reading the recycled cells did not resurrect the stale weak"
        );

        KEEPER.with(|k| k.borrow_mut().clear());
        assert_eq!(settled_count(), baseline);
    });
}

// =========================================================================
// t14 — a full re-entrant `flush()` (user effects included) issued from inside
//       a drain-driven payload `Drop`. An effect that upgrades a weak to the
//       cell currently being disposed must see it dead.
// =========================================================================

#[test]
fn t14_nested_flush_from_a_dying_payload_cannot_resurrect_it_for_an_effect() {
    on_main(|| {
        let baseline = settled_count();
        let comps_baseline = SignalRuntime::computation_count();
        let _ = take_log();

        let trigger = Signal::new(0_i32);
        let cell: Signal<FlushingProbe> = Signal::new_shared_payload(FlushingProbe {
            name: "seed",
            armed: false,
            me: None,
            trigger: trigger.clone(),
        });
        let weak_cell = cell.downgrade();

        let runs = Rc::new(Cell::new(0_u32));
        let saw_upgrade = Rc::new(Cell::new(true));
        let scope = SignalScope::new();
        let handle = {
            let trigger = trigger.clone();
            let weak_cell = weak_cell.clone();
            let runs = Rc::clone(&runs);
            let saw_upgrade = Rc::clone(&saw_upgrade);
            scope.run(move || {
                guarded_effect(move || {
                    let _ = trigger.get(); // subscribe
                    saw_upgrade.set(weak_cell.upgrade().is_some());
                    runs.set(runs.get() + 1);
                })
            })
        };
        assert_eq!(runs.get(), 1, "effect ran at registration");
        assert!(saw_upgrade.get(), "at registration the carrier is alive");

        cell.set(FlushingProbe {
            name: "flusher",
            armed: true,
            me: Some(weak_cell.clone()),
            trigger: trigger.clone(),
        });
        assert!(take_log().is_empty(), "the inert seed logged nothing");
        assert_eq!(settled_count(), baseline + 2);

        drop(cell);
        SignalRuntime::drain_graveyard();

        assert_eq!(
            take_log(),
            vec![DropObservation {
                name: "flusher",
                watched: Some(7),
                cells_seen: Some(baseline + 1)
            }],
            "the nested flush completed inside the drain: the write landed and \
             only the surviving trigger cell remains"
        );
        assert_eq!(
            runs.get(),
            2,
            "the nested flush really did run the user effect"
        );
        assert!(
            !saw_upgrade.get(),
            "the effect running inside the nested flush must NOT be able to \
             upgrade a weak to the cell the outer drain is disposing"
        );
        assert!(weak_cell.upgrade().is_none());
        assert_eq!(SignalRuntime::signal_count(), baseline + 1);
        assert_eq!(trigger.peek(), 7);

        drop(handle);
        drop(scope);
        assert_eq!(SignalRuntime::computation_count(), comps_baseline);
        drop(trigger);
        assert_eq!(settled_count(), baseline);
    });
}
