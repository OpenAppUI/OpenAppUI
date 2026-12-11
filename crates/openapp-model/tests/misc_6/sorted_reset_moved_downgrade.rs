//! MTB-SORTED GAP WITNESSES — the inner `Reset` / inner `Moved` DOWNGRADE path of
//! `SortedListModel` (the `handle_inner_change` wildcard `_ =>` arm →
//! `on_inner_reset`, `src/proxy/sorted.rs:262-272` + `:464-467`).
//!
//! The doc (sorted.rs:44-46, :266-271) states inner `Reset` AND inner `Moved`
//! both DOWNGRADE to a full `rebuild_sorted` + a single outer `Reset`, via the
//! same wildcard arm. The inner `Reset` path is not reachable from `VecModel`
//! (p5m-03): `VecModel::clear` emits `Removed { 0, n }` (not `Reset`). The inner
//! `Moved` path IS now reachable from `VecModel::move_item` (see the
//! production-model coverage in `proxy_forwards_vecmodel_moved.rs`); this file
//! keeps driving BOTH via the hand-written `FaultList` — for `Reset` because
//! nothing else can, and for `Moved` because the fixture can synthesize an
//! arbitrary bare inner `Moved` (any `{from, to}`) to exercise the downgrade arm
//! independently of what a `VecModel` reorder would produce. (The inline
//! `inner_clear_then_repopulate_resets_then_inserts` test is MISNAMED: `clear` →
//! `Removed`, hitting `on_inner_removed`, not this arm.)
//!
//! gap-map entries #3 (inner Reset downgrade) and #4 (inner Moved downgrade).
//!
//! # Band-aid-immune observable (AP#15)
//!
//! A real `subscribe`d capture buffer asserts the outer stream is EXACTLY
//! `[ListChange::Reset]` (count + kind, element-wise) — proving the downgrade
//! emits one Reset and nothing else (not a passthrough Moved, not Updated/Inserted,
//! not silence). The post-downgrade `item()` sweep is asserted to equal a
//! from-scratch `ref_sorted` of the CURRENT inner contents — proving
//! `rebuild_sorted` actually re-ran and re-derived the permutation (a no-op arm
//! would leave the sweep stale / mis-sorted).
//!
//! # How a genuine inner `Reset` / `Moved` is driven
//!
//! `Reset` is not producible by `VecModel` and a bare `{from, to}` inner `Moved`
//! is most directly driven by a fixture, so the witnesses use the
//! hand-written-fixture seam (`tests/mapped_chained_translate_changes.rs`): a tiny
//! `impl ListModel` (`FaultList`) holding a `Vec<u32>` plus the public
//! `#[doc(hidden)]` `ListSubstrate`. Its `emit_reset` / `emit_moved` mutators
//! scramble the backing out-of-band THEN emit the single `Reset` / `Moved` change
//! through the genuine `notify` body — exactly the contract the wildcard arm
//! claims to downgrade.

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Notifier, SortedListModel, Subscription};

use common::{full_sweep, ref_sorted};

/// A hand-written `ListModel` that can emit a genuine inner `Reset` and a genuine
/// inner `Moved` (neither of which `VecModel` produces). The mutators reorder the
/// backing out-of-band, then emit the corresponding single change through the
/// real `Notifier::notify`.
struct FaultList {
    rows: RefCell<Vec<u32>>,
    notifier: Notifier<ListChange>,
}

impl FaultList {
    fn from(items: Vec<u32>) -> Self {
        FaultList {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }
    }

    /// Replace the entire backing with `new_rows`, then emit ONE
    /// `ListChange::Reset` — the whole-model-rebuilt downgrade signal.
    fn emit_reset(&self, new_rows: Vec<u32>) {
        *self.rows.borrow_mut() = new_rows;
        self.notifier.notify(&ListChange::Reset);
    }

    /// Move one inner row from `from` to `to` (keeping the backing faithful so
    /// `item()` stays consistent), then emit ONE `ListChange::Moved { from, to,
    /// len: 1 }`.
    fn emit_moved(&self, from: usize, to: usize) {
        {
            let mut rows = self.rows.borrow_mut();
            let v = rows.remove(from);
            rows.insert(to, v);
        }
        self.notifier
            .notify(&ListChange::Moved { from, to, len: 1 });
    }
}

impl ListModel for FaultList {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for FaultList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

/// A thin shared handle over `Rc<FaultList>`: cloning yields another handle to
/// the SAME backing + substrate.
#[derive(Clone)]
struct Shared(Rc<FaultList>);

impl Shared {
    fn from(items: Vec<u32>) -> Self {
        Shared(Rc::new(FaultList::from(items)))
    }
    fn emit_reset(&self, new_rows: Vec<u32>) {
        self.0.emit_reset(new_rows);
    }
    fn emit_moved(&self, from: usize, to: usize) {
        self.0.emit_moved(from, to);
    }
}

impl ListModel for Shared {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for Shared {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

fn asc(a: &u32, b: &u32) -> Ordering {
    a.cmp(b)
}

fn capture(s: &SortedListModel<Shared>) -> (Rc<RefCell<Vec<ListChange>>>, Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = s.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

// ===========================================================================
// GAP #3 — inner `Reset` → on_inner_reset (rebuild + one outer Reset).
// ===========================================================================
//
// Kills:
//   * the `_ => self.on_inner_reset()` arm body replaced with `()` (no-op):
//     buffer empty, sweep stale.
//   * `on_inner_reset` emitting a variant other than Reset: element-wise buffer
//     check fails.
//   * `rebuild_sorted` skipped: the sweep is the stale pre-Reset order.

/// An inner `Reset` downgrades to EXACTLY one outer `Reset`, and the proxy
/// re-derives the permutation from scratch over the new inner contents.
#[test]
fn inner_reset_emits_exactly_one_outer_reset_and_rebuilds() {
    // Seed [3, 1, 2] sorts to [1, 2, 3].
    let driver = Shared::from(vec![3, 1, 2]);
    let proxy: SortedListModel<Shared> = SortedListModel::new(driver.clone(), asc);
    assert_eq!(full_sweep(&proxy), vec![1, 2, 3], "initial sorted view");

    let (buf, _sub) = capture(&proxy);

    // Replace the inner with a SCRAMBLED, DIFFERENTLY-SIZED set and fire Reset.
    // The new contents [50, 10, 40, 20] are unrelated to the old, so a stale (no
    // rebuild) sweep cannot accidentally match the reference.
    driver.emit_reset(vec![50, 10, 40, 20]);

    // ORACLE 1 — the outer stream is EXACTLY one Reset, nothing else.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "an inner Reset downgrades to EXACTLY one outer Reset (a no-op arm leaves \
         the buffer empty; a wrong variant fails the element-wise check)"
    );

    // ORACLE 2 — the post-Reset sweep is the from-scratch stable sort of the NEW
    // inner contents, proving rebuild_sorted re-ran.
    let reference = ref_sorted(&[50u32, 10, 40, 20], asc);
    assert_eq!(reference, vec![10, 20, 40, 50]);
    assert_eq!(
        full_sweep(&proxy),
        reference,
        "rebuild_sorted re-derived the permutation over the new inner contents \
         (a skipped rebuild leaves the stale [1,2,3]-shaped order)"
    );
    assert_eq!(proxy.len(), 4, "the view tracks the new inner length");
}

/// A second inner `Reset` over the SAME-length but reordered contents — pins that
/// the rebuild re-sorts even when `len()` is unchanged (a length-only band-aid
/// cannot fake this).
#[test]
fn inner_reset_resorts_even_when_length_unchanged() {
    let driver = Shared::from(vec![1, 2, 3, 4]);
    let proxy: SortedListModel<Shared> = SortedListModel::new(driver.clone(), asc);
    assert_eq!(full_sweep(&proxy), vec![1, 2, 3, 4]);

    let (buf, _sub) = capture(&proxy);

    // Same length (4), but values replaced with a set that sorts differently.
    driver.emit_reset(vec![9, 7, 8, 6]);

    assert_eq!(*buf.borrow(), vec![ListChange::Reset]);
    assert_eq!(
        full_sweep(&proxy),
        ref_sorted(&[9u32, 7, 8, 6], asc),
        "the rebuild re-sorts the new same-length contents to [6,7,8,9]"
    );
    assert_eq!(full_sweep(&proxy), vec![6, 7, 8, 9]);
}

// ===========================================================================
// GAP #4 — inner `Moved` → on_inner_reset (the SAME wildcard arm, separately
// reachable). The Moved downgrades to a single outer Reset, NOT a passthrough
// outer Moved.
// ===========================================================================
//
// Kills any change that makes the wildcard arm handle Moved distinctly (e.g. an
// explicit `ListChange::Moved => passthrough` arm would emit an outer Moved
// instead of Reset — the `[Reset]` buffer assertion catches it). Together with
// the Reset witness above, this pins that the wildcard catches EVERY
// non-{Inserted,Removed,Updated} variant including future #[non_exhaustive]
// additions.

/// An inner `Moved` downgrades to EXACTLY one outer `Reset` (NOT a passthrough
/// `Moved`), and the proxy re-derives the sorted permutation from the reordered
/// inner.
#[test]
fn inner_moved_downgrades_to_exactly_one_outer_reset() {
    // Seed [30, 10, 20] sorts to [10, 20, 30].
    let driver = Shared::from(vec![30, 10, 20]);
    let proxy: SortedListModel<Shared> = SortedListModel::new(driver.clone(), asc);
    assert_eq!(full_sweep(&proxy), vec![10, 20, 30], "initial sorted view");

    let (buf, _sub) = capture(&proxy);

    // Move inner row 0 (value 30) to inner position 2: backing becomes
    // [10, 20, 30]. The SORTED view is unchanged ([10,20,30]) — but the proxy must
    // STILL emit one outer Reset (the downgrade is unconditional), not a Moved and
    // not silence.
    driver.emit_moved(0, 2);

    // ORACLE 1 — exactly one outer Reset, NOT a passthrough Moved.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "an inner Moved downgrades to EXACTLY one outer Reset (a passthrough-Moved \
         arm would emit a Moved; this catches it)"
    );

    // ORACLE 2 — the rebuilt view is the from-scratch stable sort of the reordered
    // inner.
    assert_eq!(
        full_sweep(&proxy),
        ref_sorted(&[10u32, 20, 30], asc),
        "rebuild_sorted re-derived the permutation over the moved inner contents"
    );
    assert_eq!(full_sweep(&proxy), vec![10, 20, 30]);
}

/// An inner `Moved` that genuinely changes the sorted view's contents-order
/// relationship (so a stale, non-rebuilt sweep would diverge) — moving a value to
/// a new inner slot while the comparator still re-sorts on value, pinning the
/// rebuild path independently of the Moved's positional no-op above.
#[test]
fn inner_moved_rebuild_reflects_post_move_inner_via_resort() {
    // Seed [10, 20, 30, 40]. Move inner row 3 (value 40) to inner position 0:
    // backing becomes [40, 10, 20, 30]. The comparator re-sorts on value, so the
    // sorted view is [10, 20, 30, 40] — but the rebuild must re-derive the
    // indirection [1,2,3,0] from scratch. A no-op arm would leave the old identity
    // indirection [0,1,2,3], which now points at [40,10,20,30] -> a mis-sorted
    // sweep.
    let driver = Shared::from(vec![10, 20, 30, 40]);
    let proxy: SortedListModel<Shared> = SortedListModel::new(driver.clone(), asc);
    assert_eq!(full_sweep(&proxy), vec![10, 20, 30, 40]);

    let (buf, _sub) = capture(&proxy);

    driver.emit_moved(3, 0); // backing -> [40, 10, 20, 30]

    assert_eq!(*buf.borrow(), vec![ListChange::Reset]);
    // If the rebuild were skipped, the stale identity indirection would render the
    // raw backing order [40, 10, 20, 30]; the rebuild re-sorts to [10,20,30,40].
    assert_eq!(
        full_sweep(&proxy),
        vec![10, 20, 30, 40],
        "the rebuild re-sorts the moved inner; a skipped rebuild would render the \
         raw backing order [40,10,20,30]"
    );
}
