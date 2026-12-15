//! SUBSTRATE GAP WITNESSES — the `subscription.rs` notify-guard / registry
//! arms the Stage-A audit found untested.
//!
//! Subsystem: substrate (`crates/openapp-model/src/subscription.rs`,
//! `src/table.rs`, `src/tree.rs`). Every witness here is **band-aid-immune**
//! (AP#15): the observable is a real panic, a captured-change buffer, a spy
//! `Cell<usize>` fire-count, an actual registry cardinality, or a stored value
//! — never a bare bool or a return value the production code could fake.
//!
//! The witnesses drive the REAL `subscribe` / `notify` / `Subscription::drop`
//! bodies through the `#[doc(hidden)]` `ListSubstrate` / `TableSubstrate`
//! __test-support harnesses (the exact wiring a real model performs) and a
//! hand-written tree fixture over the crate's public `TreeModel` surface.
//!
//! Each `#[test]` documents the gap entry it covers and the mutant it kills.

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use openapp_model::{ListChange, NodeIdAny, Notifier, Subscription, TableChange, TreeChange};

// ===========================================================================
// GAP 1 — subscription.rs (Notifier::notify per-Notifier re-entrancy):
//         cross-model A->B->A cycle, queued-and-delivered (A5-04 / Y8).
//
// Two SEPARATE ListSubstrate models A and B, each with its OWN Notifier (own
// `notifying` Cell + own pending queue). A's listener mutates B; B's listener
// mutates A. The re-entry into A is QUEUED on A only because A's OWN flag is
// still true when the cycle re-enters A — NOT because B's flag is set (B's flag
// is independent, so B's pass runs to completion).
//
// Kills a mutant that scopes the flag per-call-stack-depth rather than
// per-Notifier, or that resets `notifying` to false before the drain completes
// (moving the NotifyGuard drop earlier / draining on the wrong notifier). Both
// would let the cross-model cycle recurse synchronously or lose the re-entry.
// ===========================================================================

/// Sequence: `a.push` → A.notify sets A.flag=true → A's listener calls
/// `b.push` → B.notify sets B.flag=true (A.flag STILL true) → B's listener
/// calls `a.push` → A.notify sees A.flag==true → the re-entry is QUEUED on A
/// and delivered after A's outer pass (A5-04 / Y8). Because the flag is
/// PER-`Notifier`, B's pass runs to completion independently, and the re-entry
/// into A is captured by A's queue rather than recursing synchronously.
///
/// With B re-entering A exactly ONCE (bounded), the queued re-entry re-runs A's
/// listener (which mutates B again), so each side fires exactly TWICE. A drop
/// would leave each at 1; a per-call-stack or eagerly-reset guard would recurse
/// synchronously (and, unbounded, trip the hard depth cap). Profile-independent.
#[test]
fn cross_model_cycle_reentry_is_queued_per_notifier_and_delivered() {
    let a = Notifier::<ListChange>::new();
    let b = Notifier::<ListChange>::new();

    let fires_a = Rc::new(Cell::new(0usize));
    let fires_b = Rc::new(Cell::new(0usize));
    // B re-enters A exactly ONCE (bounded, legitimate re-entrancy).
    let did = Rc::new(Cell::new(false));

    // B's listener: bump fires_b, then re-enter A once. A.notify sees A.flag
    // still true → the change is QUEUED on A and delivered after A's outer pass.
    let a_for_b = a.clone();
    let fires_b_in = fires_b.clone();
    let did_in = did.clone();
    let _sub_b = b.subscribe(move |_change| {
        fires_b_in.set(fires_b_in.get() + 1);
        if !did_in.replace(true) {
            a_for_b.notify(&ListChange::Inserted { start: 0, len: 1 });
        }
    });

    // A's listener: bump fires_a, then mutate B (an independent notifier).
    let b_for_a = b.clone();
    let fires_a_in = fires_a.clone();
    let _sub_a = a.subscribe(move |_change| {
        fires_a_in.set(fires_a_in.get() + 1);
        b_for_a.notify(&ListChange::Inserted { start: 0, len: 1 });
    });

    // Outer pass + drain: a.push → A fires(1) → b.push → B fires(1) → a.push
    // QUEUED on A → (drain) A fires(2) → b.push → B fires(2) [no re-enter].
    a.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(
        fires_a.get(),
        2,
        "A's re-entry is queued and delivered after A's outer pass (not dropped, not synchronously \
         recursed): A's listener fires for the outer change AND the queued re-entrant change"
    );
    assert_eq!(
        fires_b.get(),
        2,
        "B's listener fires once for the outer pass and once for the queued re-entrant re-run"
    );

    // A fresh push must deliver again — proving A's flag was reset after the
    // outer pass + drain (NotifyGuard drop), not left stuck true.
    a.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(
        fires_a.get(),
        3,
        "after the outer pass A's flag is reset, so a fresh a.push delivers to A again"
    );
}

// ===========================================================================
// GAP 2 — subscription.rs (notify re-entrancy-check ordering vs RefCell borrow):
//         the flag-check-before-borrow invariant.
//
// The `if self.notifying.get()` check runs BEFORE `self.list.borrow_mut()` on
// purpose: a re-entrant mutator must hit the flag (queue-and-return) and NEVER
// reach the registry borrow (which would panic with the WRONG already-borrowed
// message). This invariant is profile-independent and is the load-bearing path
// for the queue-and-deliver contract.
//
// Kills a mutant swapping the order of the `if self.notifying.get()` check and
// the `self.list.borrow_mut()` (re-entry double-borrows → BorrowMutError), and
// a mutant that reaches the registry borrow on the re-entrant path instead of
// queueing. Both surface here as a panic instead of a clean queued delivery.
// ===========================================================================

/// A re-entrant mutator (bounded, once) returns cleanly — NO panic of ANY kind
/// (neither the depth-cap `"re-entrant"` panic nor a RefCell `already borrowed`
/// double-borrow) — and the inner change is QUEUED and delivered after the outer
/// pass (spy fires exactly twice). The re-entrancy check runs BEFORE any
/// `self.list` borrow, so the re-entry is queued cleanly; a mutant reordering
/// the borrow before the flag-check would surface here as a BorrowMutError panic
/// instead. Profile-independent (the former release-drop is gone).
#[test]
fn reentrant_mutator_queued_without_double_borrow() {
    let model = Notifier::<ListChange>::new();
    let fires = Rc::new(Cell::new(0usize));
    // Re-enter exactly ONCE (bounded) — not the runaway that trips the cap.
    let did = Rc::new(Cell::new(false));

    let inner = model.clone();
    let fires_in = fires.clone();
    let did_in = did.clone();
    let _sub = model.subscribe(move |_change| {
        fires_in.set(fires_in.get() + 1);
        if !did_in.replace(true) {
            // Re-enter while the outer notify may hold the registry borrow. The
            // `notifying` flag-check runs BEFORE any `self.list` borrow, so this
            // QUEUES the change cleanly. With the borrow before the check (the
            // mutant), this would be a second borrow_mut on an already-borrowed
            // RefCell → BorrowMutError panic.
            inner.notify(&ListChange::Inserted { start: 0, len: 1 });
        }
    });

    let result = catch_unwind(AssertUnwindSafe(|| {
        model.notify(&ListChange::Inserted { start: 7, len: 2 });
    }));

    assert!(
        result.is_ok(),
        "a bounded re-entrant mutator must return cleanly — no panic of any kind \
         (a RefCell double-borrow panic is the signature of the borrow-before-check mutant)"
    );
    assert_eq!(
        fires.get(),
        2,
        "the inner re-entrant change is queued and delivered after the outer pass \
         (the listener fires for the outer change AND the queued re-entrant change)"
    );

    // And the model is still usable afterward — the registry was not left
    // borrowed (a leaked borrow would make this push panic).
    let result2 = catch_unwind(AssertUnwindSafe(|| {
        model.notify(&ListChange::Inserted { start: 0, len: 1 });
    }));
    assert!(
        result2.is_ok(),
        "after the re-entrant pass the registry borrow was released cleanly (model still usable)"
    );
    assert_eq!(
        fires.get(),
        3,
        "the later non-recursive push delivers (flag reset)"
    );
}

// ===========================================================================
// GAP 3 — subscription.rs:170 + 199-203 (NotifyGuard set/drop):
//         empty-registry notify still toggles the flag.
//
// notify() on a Notifier with ZERO listeners still runs NotifyGuard::set
// (flag true) then drops it (flag false), iterating an empty loop. No prior
// test fires notify with no listeners then proves a subsequent notify still
// delivers (flag correctly reset through the empty path).
//
// Kills a mutant making NotifyGuard::set conditional on !listeners.is_empty()
// or early-returning before constructing the guard when the list is empty;
// also kills a mutant flipping flag.set(false) to flag.set(true) in Drop
// (caught by the muted second delivery).
// ===========================================================================

/// notify on an EMPTY registry must not panic and must leave the flag reset, so
/// a later subscribe+notify still delivers (a real post-empty fire, not a bool).
#[test]
fn empty_registry_notify_then_later_delivery_still_fires() {
    let model = Notifier::<ListChange>::new();
    assert_eq!(model.listener_count(), 0, "fresh substrate is empty");

    // Fire on the empty registry several times — must not panic. This runs the
    // NotifyGuard set/drop around an empty loop.
    let empty_fire = catch_unwind(AssertUnwindSafe(|| {
        model.notify(&ListChange::Reset);
        model.notify(&ListChange::Inserted { start: 0, len: 0 });
    }));
    assert!(
        empty_fire.is_ok(),
        "notify on an empty registry must not panic (the NotifyGuard wraps the empty loop)"
    );

    // Now subscribe and notify: if the empty-path NotifyGuard failed to reset
    // (or set-then-stuck, or Drop flips to true), this delivery is muted.
    let fired = Rc::new(Cell::new(false));
    let fired_in = fired.clone();
    let _sub = model.subscribe(move |_| fired_in.set(true));
    model.notify(&ListChange::Reset);

    assert!(
        fired.get(),
        "after an empty-registry notify the flag is reset, so a later subscribe+notify delivers"
    );
}

// ===========================================================================
// GAP 4 — Subscription outliving its model: post-model-drop Drop is a no-op.
//
// [Under the tombstone design the contract holds via joint flag ownership:
// the Subscription
// owns an `Rc<Cell<bool>>` alive flag, so once the model (and its registry)
// is gone, Drop's tombstone write has nothing left to observe it.] Dropping
// the Subscription AFTER the model is gone must be a no-op — no panic, no
// dangling access.
// ===========================================================================

/// Drop the registry-owning model FIRST (the registry and its alive flags'
/// co-owners go away), THEN drop the
/// `Subscription` — must be a no-op (no panic, no UB). A second, independent
/// model's listener count is unaffected.
#[test]
fn subscription_drop_after_model_gone_is_a_noop() {
    // A second model kept alive for the whole test — its registry must be
    // untouched by the dead-model subscription's drop.
    let survivor = Notifier::<ListChange>::new();
    let survivor_fires = Rc::new(Cell::new(0usize));
    let survivor_in = survivor_fires.clone();
    let _survivor_sub = survivor.subscribe(move |_| {
        survivor_in.set(survivor_in.get() + 1);
    });
    assert_eq!(
        survivor.listener_count(),
        1,
        "survivor has its one listener"
    );

    // The doomed model: subscribe to get a Subscription whose alive flag is
    // co-owned by this model's registry. `ListSubstrate` is Clone (shared Rc<Notifier>), so
    // we hold the model in an Option and `take()` + drop ALL strong refs before
    // dropping the subscription.
    let doomed: Option<Notifier<ListChange>> = Some(Notifier::<ListChange>::new());
    let doomed_ref = doomed.as_ref().unwrap();
    let sub = doomed_ref.subscribe(|_| {});
    assert_eq!(
        doomed_ref.listener_count(),
        1,
        "doomed model has its listener"
    );

    // Drop the model (and its registry Rc) BEFORE the subscription. The
    // subscription's tombstone write will have no registry left to observe it.
    drop(doomed);

    // Dropping the subscription must be a clean no-op (a bare Cell write).
    let result = catch_unwind(AssertUnwindSafe(move || {
        drop(sub);
    }));
    assert!(
        result.is_ok(),
        "dropping a Subscription after its model is gone must be a no-op \
         (a borrow-free tombstone write with no surviving observer)"
    );

    // The independent survivor's registry is untouched and still delivers.
    assert_eq!(
        survivor.listener_count(),
        1,
        "the dead-model subscription drop must not touch a different live model's registry"
    );
    survivor.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(
        survivor_fires.get(),
        1,
        "the surviving model still notifies its own listener normally"
    );
}

// ===========================================================================
// GAP 5 — unsubscribing one entry must silence exactly that entry: dropping
//         the MIDDLE subscription leaves the other live entries delivering,
//         and a drop's effect is idempotent (no live entry is clobbered).
//
// [Under the tombstone design the mutation sites are `Subscription::drop`'s
// `alive.set(false)` (a true/flipped-flag mutant silences the wrong entry or
// none), `compact`'s retain predicate, and `notify`'s per-call alive check —
// all of which these fire-count observables kill.]
// ===========================================================================

/// Subscribe A, B, C; drop the MIDDLE (B); push and assert A and C BOTH fire
/// while B's spy stays 0 across 1000 further notifies, and count == 2. Pins
/// real cardinality + per-listener fire-counts — not a bool. A predicate-
/// inverting mutant (`*i != id`) would remove A or C instead of B.
#[test]
fn dropping_middle_listener_keeps_others_delivering_for_1000_notifies() {
    let model = Notifier::<ListChange>::new();

    let a = Rc::new(Cell::new(0usize));
    let b = Rc::new(Cell::new(0usize));
    let c = Rc::new(Cell::new(0usize));

    let a_in = a.clone();
    let _sub_a = model.subscribe(move |_| a_in.set(a_in.get() + 1));
    let b_in = b.clone();
    let sub_b = model.subscribe(move |_| b_in.set(b_in.get() + 1));
    let c_in = c.clone();
    let _sub_c = model.subscribe(move |_| c_in.set(c_in.get() + 1));
    assert_eq!(model.listener_count(), 3);

    // Drop the MIDDLE entry (tombstones its alive flag).
    drop(sub_b);
    assert_eq!(
        model.listener_count(),
        2,
        "exactly one (the middle) listener removed — not the wrong one, not index 0 by default"
    );

    // 1000 notifies: A and C accumulate; the removed B's slot never re-delivers.
    for _ in 0..1000 {
        model.notify(&ListChange::Inserted { start: 0, len: 1 });
    }
    assert_eq!(
        a.get(),
        1000,
        "the first listener still fires on every notify"
    );
    assert_eq!(
        b.get(),
        0,
        "the dropped middle listener never fires again (its slot is gone, not re-delivered)"
    );
    assert_eq!(
        c.get(),
        1000,
        "the third listener still fires (not removed by a shift)"
    );
}

/// An earlier unsubscribe must not disturb later live entries: drop a third
/// subscription, then register a fourth that occupies the compacted slot —
/// all three live entries must deliver. [Originally pinned the id-keyed
/// `position()==None` arm; under the tombstone design this pins that a
/// tombstone + compaction affects exactly the dropped entry and a slot's
/// reuse carries no leftover dead state.]
#[test]
fn absent_id_removal_does_not_disturb_live_entries() {
    let model = Notifier::<ListChange>::new();

    // Two long-lived survivors at indices 0 and 1.
    let s0 = Rc::new(Cell::new(0usize));
    let s1 = Rc::new(Cell::new(0usize));
    let s0_in = s0.clone();
    let _sub0 = model.subscribe(move |_| s0_in.set(s0_in.get() + 1));
    let s1_in = s1.clone();
    let _sub1 = model.subscribe(move |_| s1_in.set(s1_in.get() + 1));

    // A third subscription we drop (tombstoned, then compacted). Then a FOURTH
    // that occupies the freed slot with a fresh entry.
    let drop_me = model.subscribe(|_| {});
    assert_eq!(model.listener_count(), 3);
    drop(drop_me);
    assert_eq!(model.listener_count(), 2, "dropping the third leaves two");

    let s_new = Rc::new(Cell::new(0usize));
    let s_new_in = s_new.clone();
    let _sub_new = model.subscribe(move |_| s_new_in.set(s_new_in.get() + 1));
    assert_eq!(
        model.listener_count(),
        3,
        "the fourth subscription registered"
    );

    // All three live entries must deliver — none was clobbered by the earlier
    // drop's tombstone/compaction mapping onto the reused slot.
    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(s0.get(), 1, "survivor 0 still delivers");
    assert_eq!(s1.get(), 1, "survivor 1 still delivers");
    assert_eq!(
        s_new.get(),
        1,
        "the new entry at the reused slot delivers (the absent dropped id did not clobber it)"
    );
}

// ===========================================================================
// GAP 6 — an entry registered after an earlier drop (re-using the compacted
//         slot) delivers independently of the dropped one.
//
// [Ids are OFF the unsubscribe path, so this behavioral surface cannot
// observe the `next_id` mutants (the
// `+= → *=` dead-store mutant survives this test, audit finding 1). The
// "ids never repeat" invariant (subscription.rs:57-58) is pinned by the
// white-box in-module test
// `subscription_ids_are_minted_monotonically_and_never_reused`, which reads
// the minted ids directly. This test pins the behavioral half: the
// slot-reusing entry B must survive and deliver.]
// ===========================================================================

/// Subscribe A at slot 0, drop A (slot 0 freed), subscribe B which reuses slot
/// 0 — B must carry a fresh id and survive a notify (delivers exactly once,
/// count == 1). With reused ids, B's id would collide with A's, and a later
/// drop (or even the same construction) could remove B. The band-aid-immune
/// observable is B's real fire-count at the reused slot.
#[test]
fn next_id_never_reused_after_removal_reused_slot_survives() {
    let model = Notifier::<ListChange>::new();

    // A at Vec slot 0.
    let a = Rc::new(Cell::new(0usize));
    let a_in = a.clone();
    let sub_a = model.subscribe(move |_| a_in.set(a_in.get() + 1));
    assert_eq!(model.listener_count(), 1);

    // Drop A → Vec empty; next_id MUST stay monotonic (not reset to len()==0).
    drop(sub_a);
    assert_eq!(model.listener_count(), 0);

    // B reuses Vec slot 0 but must mint the NEXT monotonic id.
    let b = Rc::new(Cell::new(0usize));
    let b_in = b.clone();
    let sub_b = model.subscribe(move |_| b_in.set(b_in.get() + 1));
    assert_eq!(model.listener_count(), 1, "B registered at the reused slot");

    // B delivers — if B carried A's (reused) id, a stale-id collision could have
    // already removed it; a missing-increment mutant (all ids 0) is also caught.
    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(b.get(), 1, "B at the reused slot delivers exactly once");
    assert_eq!(a.get(), 0, "the dropped A never fires again");

    // Now the harder collision: subscribe C, then drop B. With monotonic ids,
    // dropping B (the FIRST-registered of {B at slot0, C at slot1}) removes
    // exactly B. With all-ids-0, `*i == id` matches the first entry regardless,
    // so dropping B would remove whatever is at index 0 — still B here — so we
    // additionally drop in an order that distinguishes: subscribe C, drop B,
    // and assert C (not B's would-be replacement) survives.
    let c = Rc::new(Cell::new(0usize));
    let c_in = c.clone();
    let _sub_c = model.subscribe(move |_| c_in.set(c_in.get() + 1));
    assert_eq!(model.listener_count(), 2);

    drop(sub_b); // remove B (id is unique & monotonic)
    assert_eq!(model.listener_count(), 1, "exactly B removed");

    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    assert_eq!(
        c.get(),
        1,
        "C survives B's removal (distinct monotonic ids)"
    );
    assert_eq!(b.get(), 1, "B did not fire again after its own drop");
}

// ===========================================================================
// GAP 7 — subscription.rs:172-174 (notify loop iter_mut):
//         FnMut listener state persists across notifies (DD1 FnMut, not Fn).
//
// Listeners are Box<dyn FnMut(&C)> (DD1) fired via iter_mut() so a listener may
// mutate its OWN captured state across calls. A listener owning a
// move-captured local usize it += 1s internally each call must read 1,2,3
// across three notifies — proving the SAME FnMut is re-invoked, not
// re-created/cloned.
//
// Kills a mutant changing iter_mut() to iter() + cloning the closure per call
// (resets FnMut state) or boxing listeners as Fn. A test that mutates external
// shared state would survive such a mutant; this owns the counter INSIDE the
// closure.
// ===========================================================================

/// A listener owns a move-captured `usize` it increments INTERNALLY each call,
/// mirroring the running total into an external `Cell` only to observe. Across
/// 3 notifies the mirror reads 1, 2, 3 — the same `FnMut` re-invoked with
/// persisting internal state. A clone-per-fire / Fn mutant would reset to 1.
#[test]
fn fnmut_listener_internal_state_persists_across_notifies() {
    let model = Notifier::<ListChange>::new();

    // The progression the EXTERNAL observer sees, in order.
    let observed = Rc::new(RefCell::new(Vec::<usize>::new()));
    let observed_in = observed.clone();

    // `internal` lives INSIDE the closure (move-captured), not shared. If the
    // closure is cloned per fire or boxed as Fn, this resets every call.
    let mut internal: usize = 0;
    let _sub = model.subscribe(move |_change| {
        internal += 1;
        observed_in.borrow_mut().push(internal);
    });

    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    model.notify(&ListChange::Inserted { start: 0, len: 1 });
    model.notify(&ListChange::Inserted { start: 0, len: 1 });

    assert_eq!(
        *observed.borrow(),
        vec![1, 2, 3],
        "the SAME FnMut is re-invoked with persisting internal state (1,2,3) — \
         a clone-per-fire / Fn mutant would read 1,1,1"
    );
}

// ===========================================================================
// GAP 10 — subscription.rs:144-146 + table.rs:283-285 / tree.rs (listener_count):
//          Table channel count never asserted; Tree channel return-to-baseline
//          via cardinality (not just "no further delivery").
//
// Kills a mutant making ListenerList::len() return a constant, or making
// TableSubstrate::listener_count delegate to the wrong notifier. The Tree side
// has no count seam, so its drop-path return-to-baseline is pinned via a
// sentinel-survivor pattern (the inner Notifier<TreeChange> count is observed
// through "the sentinel still fires while the dropped listener does not").
// ===========================================================================

/// Table channel: subscribe N listeners, assert listener_count() == N as it
/// grows, drop the MIDDLE, assert == N-1 and the surviving two fire (capture
/// buffers). Mirrors the List-channel count seam on the Table channel — closes
/// the cross-channel symmetry gap. A constant-len() or wrong-notifier mutant
/// fails the cardinality assertions.
#[test]
fn table_substrate_listener_count_tracks_subscribe_and_drop() {
    let model = Notifier::<TableChange>::new();
    assert_eq!(model.listener_count(), 0, "fresh table substrate is empty");

    let a = Rc::new(Cell::new(0usize));
    let b = Rc::new(Cell::new(0usize));
    let c = Rc::new(Cell::new(0usize));

    let a_in = a.clone();
    let _sub_a = model.subscribe(move |_c: &TableChange| a_in.set(a_in.get() + 1));
    assert_eq!(model.listener_count(), 1, "count rises to 1");
    let b_in = b.clone();
    let sub_b = model.subscribe(move |_c: &TableChange| b_in.set(b_in.get() + 1));
    assert_eq!(model.listener_count(), 2, "count rises to 2");
    let c_in = c.clone();
    let _sub_c = model.subscribe(move |_c: &TableChange| c_in.set(c_in.get() + 1));
    assert_eq!(
        model.listener_count(),
        3,
        "count rises to 3 (not a constant)"
    );

    // Drop the middle; count must drop by exactly one.
    drop(sub_b);
    assert_eq!(
        model.listener_count(),
        2,
        "Notifier::listener_count tracks the REAL table-channel notifier (N-1 after a drop)"
    );

    // The surviving two fire on a TableChange; the dropped one does not.
    model.notify(&TableChange::ColumnsChanged);
    assert_eq!(a.get(), 1, "surviving table listener A fires");
    assert_eq!(b.get(), 0, "dropped table listener B does not fire");
    assert_eq!(c.get(), 1, "surviving table listener C fires");
}

/// Drive the Tree channel's subscribe/drop through the crate's PUBLIC concrete
/// `TreeModel` (`MapTreeModel<u64, String>`), whose `TreeModel::subscribe`
/// returns the production `Subscription` and whose `insert_child` emits a real
/// `TreeChange::Inserted` synchronously. The TreeChange channel exposes no
/// count accessor, so its drop-path return-to-baseline is pinned with a
/// SENTINEL-SURVIVOR pattern: a sentinel listener stays subscribed and keeps
/// firing AFTER the dropped listener stops — proving the tree-channel registry
/// shrank to "just the sentinel" (the dropped entry was tombstoned), not
/// that the notifier went silent.
#[test]
fn tree_channel_drop_returns_to_baseline_sentinel_survivor() {
    use openapp_model::MapTreeModel;

    // A real TreeModel whose `insert_child` emits a TreeChange synchronously.
    // `subscribe` borrows `&self`, the mutators borrow `&mut self`; the
    // Subscriptions do NOT borrow the tree (they hold a Weak to the registry),
    // so we subscribe first, hold the Subscriptions, and then mutate freely.
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());

    // Sentinel: stays subscribed for the whole test (it captures a fire-count).
    let sentinel = Rc::new(Cell::new(0usize));
    let sentinel_in = sentinel.clone();
    let _sentinel_sub: Subscription = ModelChannels::subscribe(
        &tree,
        Box::new(move |_c: &TreeChange| sentinel_in.set(sentinel_in.get() + 1))
            as Box<dyn FnMut(&TreeChange)>,
    );

    // The doomed listener.
    let doomed = Rc::new(Cell::new(0usize));
    let doomed_in = doomed.clone();
    let doomed_sub: Subscription = ModelChannels::subscribe(
        &tree,
        Box::new(move |_c: &TreeChange| doomed_in.set(doomed_in.get() + 1))
            as Box<dyn FnMut(&TreeChange)>,
    );

    // Fire one mutation that emits a TreeChange (append a child under root).
    tree.insert_child(0, 1, "a".into()).unwrap();
    let sentinel_after_first = sentinel.get();
    let doomed_after_first = doomed.get();
    assert_eq!(
        sentinel_after_first, 1,
        "the sentinel received the first emit"
    );
    assert_eq!(
        doomed_after_first, 1,
        "the doomed listener also received the first emit (both subscribed)"
    );

    // Drop the doomed subscription → tree-channel entry tombstoned.
    drop(doomed_sub);

    // Two further emitting mutations: the sentinel advances by exactly 2, the
    // doomed stays put — the tree-channel registry returned to baseline.
    tree.insert_child(0, 2, "b".into()).unwrap();
    tree.insert_child(0, 3, "c".into()).unwrap();
    assert_eq!(
        sentinel.get(),
        sentinel_after_first + 2,
        "the sentinel keeps receiving emits after the doomed listener is dropped \
         (the tree-channel notifier is alive and firing its remaining listener)"
    );
    assert_eq!(
        doomed.get(),
        doomed_after_first,
        "the dropped tree-channel listener receives nothing further \
         (its id-keyed entry was removed by Subscription::drop — return to baseline)"
    );
}

// Suppress the unused-import lint for NodeIdAny if a refactor drops its last
// use; it documents the public surface the witnesses target.
#[allow(dead_code)]
fn _surface_anchor(_n: Option<NodeIdAny>) {}
