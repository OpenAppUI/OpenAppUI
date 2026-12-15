//! Card `w5-170` (RED-first) — a range selection is stored as a RUN, not as
//! one key per row.
//!
//! w5-24 keyed the selection by the model's stable keys, so one selected row
//! costs the same at index 10 and at index 1e9. A shift-extended RANGE still
//! materialised every key: `shift_click(10 → 1_000_000)` stored 999,991 keys
//! (67 MB, 45 ms on sniff a7289158f) and walked the view's order once per row.
//!
//! The ruled shape (coordinator, 2026-10-09): a range is stored as (anchor,
//! extent, the view's order snapshot live at the click) — O(1) key storage;
//! `contains` asks the snapshot for the key's position once and searches the
//! sorted, merged runs (O(log runs)); iteration walks the snapshot lazily.
//!
//! Witnesses (this binary carries the counting `#[global_allocator]`; nextest
//! runs one test per process):
//! 1. a 10⁶-row shift-click allocates O(1) bytes and probes the order O(1)
//!    times — the RED;
//! 2. `contains` for a key inside the range probes the order once, also after
//!    toggles split the range into many runs;
//! 3. iterating the first keys of a 10⁶-row range allocates O(1) bytes.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_model::{KeyOrder, OrderSnapshot, Selection, SelectionMode};

static ALLOCATED: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: every method forwards to `System` unchanged; the only added work is a
// relaxed counter bump, which cannot affect allocator correctness.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCATED.fetch_add(l.size(), Ordering::Relaxed);
        // SAFETY: forwards this method's own contract to `System` unchanged.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        ALLOCATED.fetch_add(l.size(), Ordering::Relaxed);
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        if new > l.size() {
            ALLOCATED.fetch_add(new - l.size(), Ordering::Relaxed);
        }
        // SAFETY: as above.
        unsafe { System.realloc(p, l, new) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn bytes_for<R>(f: impl FnOnce() -> R) -> (usize, R) {
    let before = ALLOCATED.load(Ordering::Relaxed);
    let r = f();
    (ALLOCATED.load(Ordering::Relaxed).saturating_sub(before), r)
}

/// `0..n` keyed by position, counting every order query (clones share the
/// count: the selection keeps its own handle on the order).
#[derive(Clone)]
struct Probed {
    n: usize,
    probes: Arc<AtomicUsize>,
}

impl Probed {
    fn new(n: usize) -> Self {
        Self {
            n,
            probes: Arc::new(AtomicUsize::new(0)),
        }
    }
    fn take(&self) -> usize {
        self.probes.swap(0, Ordering::Relaxed)
    }
}

// The sealed `KeyOrder`'s `__test-support` door (API heat 3 lane T).
impl openapp_model::KeyOrderSealForTest for Probed {}
impl KeyOrder<usize> for Probed {
    fn position(&self, key: &usize) -> Option<usize> {
        self.probes.fetch_add(1, Ordering::Relaxed);
        (*key < self.n).then_some(*key)
    }
    fn key_at(&self, position: usize) -> Option<usize> {
        self.probes.fetch_add(1, Ordering::Relaxed);
        (position < self.n).then_some(position)
    }
}

const ROWS: usize = 2_000_000;
const LAST: usize = 1_000_000;

/// The view hands its order to the shift-extend verb (the one call site the
/// fix re-points).
fn shift(sel: &mut Selection<usize>, key: usize, order: &Probed) {
    sel.shift_click(key, order.clone());
}

fn anchored_at_10(mode: SelectionMode) -> Selection<usize> {
    let mut sel = Selection::new(mode);
    sel.click(10);
    sel
}

/// **RED until w5-170.** Shift-extending from row 10 to row 1,000,000 stores
/// a run: O(1) bytes and O(1) order queries, whatever the span.
#[test]
fn a_million_row_shift_click_allocates_and_probes_o1() {
    let order = Probed::new(ROWS);
    let mut warm = anchored_at_10(SelectionMode::MultipleWithModifier);
    shift(&mut warm, 12, &order);
    order.take();

    let mut sel = anchored_at_10(SelectionMode::MultipleWithModifier);
    let (bytes, ()) = bytes_for(|| shift(&mut sel, LAST, &order));
    let probes = order.take();
    assert_eq!(
        sel.len(),
        LAST - 10 + 1,
        "every row from the anchor to the click is selected"
    );
    assert!(
        bytes <= 4096,
        "a {}-row shift-click allocated {bytes} bytes — the range is stored one key per row, \
         not as a run (w5-170)",
        LAST - 10 + 1
    );
    assert!(
        probes <= 4,
        "a {}-row shift-click queried the view's order {probes} times — the range walks its \
         rows instead of storing its endpoints (w5-170)",
        LAST - 10 + 1
    );
}

/// `contains` for a key inside a range asks the order once — also after
/// toggles have split the range into many runs (a binary search over runs,
/// never a walk).
#[test]
fn contains_inside_a_range_probes_the_order_once_even_after_splits() {
    let order = Probed::new(ROWS);
    let mut sel = anchored_at_10(SelectionMode::MultipleWithModifier);
    shift(&mut sel, LAST, &order);
    // Split the range into 101 runs by toggling 100 rows out of it.
    for k in (20_000..=LAST - 20_000).step_by(9_600).take(100) {
        sel.modifier_click(k);
        assert!(!sel.contains(&k), "a toggled row leaves the range");
    }
    order.take();
    for key in [10, 11, 500_001, LAST] {
        assert!(sel.contains(&key), "row {key} is inside the range");
    }
    assert!(
        !sel.contains(&(LAST + 1)) && !sel.contains(&9),
        "rows outside the range are not selected"
    );
    let probes = order.take();
    assert!(
        probes <= 6,
        "six membership questions over a 101-run range queried the order {probes} times (w5-170: \
         at most one position query each)"
    );
    assert_eq!(sel.len(), LAST - 10 + 1 - 100);
}

/// Iterating a range walks its order lazily: the first keys of a 10⁶-row range
/// cost O(1) bytes.
#[test]
fn iterating_the_first_keys_of_a_range_is_lazy() {
    let order = Probed::new(ROWS);
    let mut sel = anchored_at_10(SelectionMode::MultipleWithModifier);
    shift(&mut sel, LAST, &order);
    let (bytes, first) = bytes_for(|| {
        sel.iter()
            .take(3)
            .map(|k| k.to_owned())
            .collect::<Vec<usize>>()
    });
    assert_eq!(first, vec![10, 11, 12]);
    assert!(
        bytes <= 4096,
        "the first three keys of a range cost {bytes} bytes"
    );
}

/// A key that vanishes from the model while inside a range leaves the
/// selection (the one vanished-key drop splits the run): no phantom, no
/// retarget, the neighbours stay.
#[test]
fn a_vanished_key_inside_a_range_splits_it() {
    let mut sel = anchored_at_10(SelectionMode::MultipleWithModifier);
    shift(&mut sel, 20, &Probed::new(100));
    let shared = openapp_signals::Signal::new(sel);
    assert!(Selection::retain_present(&shared, |k: &usize| *k != 15));
    let sel = shared.peek();
    assert!(!sel.contains(&15), "the vanished key left the range");
    assert!(sel.contains(&14) && sel.contains(&16) && sel.contains(&10) && sel.contains(&20));
    assert_eq!(sel.len(), 10);
    assert_eq!(
        sel.iter().collect::<Vec<_>>(),
        vec![10, 11, 12, 13, 14, 16, 17, 18, 19, 20]
    );
    assert!(
        !Selection::retain_present(&shared, |k: &usize| *k != 15),
        "nothing more to drop — no write"
    );
}

/// Ranges taken over two different order snapshots may share keys; the
/// selection counts and yields each key once. (A second shift-click from the
/// SAME anchor replaces the first range — D-03 — so the second range comes
/// from a new anchor: Cmd+click 12 out, then Shift 15 over a new snapshot.)
#[test]
fn ranges_over_two_snapshots_count_each_key_once() {
    let mut sel = anchored_at_10(SelectionMode::MultipleWithModifier);
    shift(&mut sel, 20, &Probed::new(100));
    sel.modifier_click(12);
    assert_eq!(sel.len(), 10, "row 12 toggled out of the first range");
    sel.shift_click(15, Probed::new(100));
    assert_eq!(
        sel.len(),
        11,
        "rows 10..=20: the second range (12..=15) overlaps the first's 13..=15"
    );
    assert_eq!(sel.iter().count(), 11);
}

/// Equal membership, mode, anchor and navigation endpoint compare equal across
/// range/explicit representations. A different endpoint is observable state.
#[test]
fn a_range_equals_the_same_keys_clicked_one_by_one() {
    let mut ranged = anchored_at_10(SelectionMode::MultipleWithModifier);
    shift(&mut ranged, 12, &Probed::new(100));
    let mut clicked = anchored_at_10(SelectionMode::MultipleWithModifier);
    clicked.modifier_click(12);
    clicked.modifier_click(11);
    clicked.modifier_click(10);
    clicked.modifier_click(10);
    // Same anchor (10) — the third modifier-click re-anchors on 10 twice.
    assert_eq!(clicked.anchor(), Some(&10));
    assert_ne!(ranged.current(), clicked.current());
    assert_ne!(ranged, clicked);
    clicked.set_current(ranged.current().cloned());
    assert_eq!(ranged, clicked);
    clicked.modifier_click(11);
    clicked.modifier_click(10);
    assert_ne!(ranged, clicked);
}

/// **The per-frame cost (coordinator's condition).** The one vanished-key
/// drop runs on every prepare: a frame whose rows did not change does ZERO
/// order queries over a range — whether the range was taken over the live
/// order itself, or over an older one already found present in it. A new
/// snapshot (a model change) walks the range once.
#[test]
fn an_unchanged_snapshot_costs_zero_order_queries_per_frame() {
    let probed = Probed::new(ROWS);
    let live = OrderSnapshot::shared(std::sync::Arc::new(probed.clone()));
    let mut sel = anchored_at_10(SelectionMode::MultipleWithModifier);
    sel.shift_click(LAST, live.clone());
    let shared = openapp_signals::Signal::new(sel);
    probed.take();
    for _frame in 0..3 {
        assert!(!Selection::retain_present(&shared, live.clone()));
    }
    assert_eq!(
        probed.take(),
        0,
        "three frames over the range's own order asked the order nothing"
    );

    // A model change: a new snapshot with the same rows. The first frame
    // walks the range once and finds every row; later frames are free again.
    let newer = Probed::new(ROWS);
    let next = OrderSnapshot::shared(std::sync::Arc::new(newer.clone()));
    assert!(!Selection::retain_present(&shared, next.clone()));
    assert!(
        newer.take() > LAST - 10,
        "the first frame on a new snapshot walks the range"
    );
    probed.take();
    for _frame in 0..3 {
        assert!(!Selection::retain_present(&shared, next.clone()));
    }
    assert_eq!(
        newer.take() + probed.take(),
        0,
        "frames after the walk ask nothing"
    );
}
