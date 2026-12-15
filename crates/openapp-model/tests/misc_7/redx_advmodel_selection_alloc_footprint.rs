//! RED witness — `Selection`'s membership store is O(highest selected index),
//! not O(selected count), so it violates design goal 2.
//!
//! `docs/MODEL_VIEW.md` §1 goal 2: "**Lazy by default.** Models do not require
//! materializing the full dataset. A `ListModel` over 10M rows is the same shape
//! as one over 10 rows." `RangeModel` honours that literally (its own suite pins
//! `0..usize::MAX`). `Selection` does not: `BitSet::insert(idx)` resizes its
//! backing `Vec<u64>` to `idx / 64 + 1` words, so selecting **one** row at
//! position `p` costs `p / 8` bytes of zeroed heap.
//!
//! Measured (this file, via the counting allocator below):
//!   click(1_000_000_000) -> len() == 1, ~125 MB allocated.
//!
//! A user scrolled to the end of a sanctioned 1e9-row `RangeModel` who clicks one
//! row pays 125 MB. `Selection::shift_click` compounds it: the range loop
//! `for i in lo..=hi { insert(i) }` is O(span) *and* allocates the same
//! footprint, so shift-clicking from row 0 to the end of that model burns ~8 s on
//! the main thread (measured) plus the 125 MB.
//!
//! The witness is a footprint bound, not a wall-clock bound, so it is
//! deterministic rather than timing-flaky. This file carries a `#[global_allocator]`
//! and therefore holds exactly one measuring test.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_model::{Selection, SelectionMode};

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

fn bytes_for(f: impl FnOnce()) -> usize {
    let before = ALLOCATED.load(Ordering::Relaxed);
    f();
    ALLOCATED.load(Ordering::Relaxed).saturating_sub(before)
}

/// **RED.** Selecting a single row must cost the same whether that row sits at
/// index 10 or index 1e9 (design goal 2). At HEAD the cost is linear in the index.
#[test]
fn selecting_one_row_must_not_cost_memory_proportional_to_its_index() {
    // Warm up so the measurement excludes one-time setup.
    {
        let mut warm: Selection<usize> = Selection::new(SelectionMode::Multiple);
        warm.click(1);
    }

    let near = bytes_for(|| {
        let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
        sel.click(10);
        assert_eq!(sel.len(), 1);
        assert!(sel.contains(&10));
        std::hint::black_box(&sel);
    });

    let far = bytes_for(|| {
        let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
        // The last row of a `RangeModel::new(0..1_000_000_000)` — a shape the
        // crate documents as legal and cheap.
        sel.click(999_999_999);
        assert_eq!(sel.len(), 1, "still exactly one selected row");
        assert!(sel.contains(&999_999_999));
        std::hint::black_box(&sel);
    });

    println!("one selected row: near-index {near} bytes, far-index {far} bytes");

    // Generous ceiling: a position-independent store would be within a small
    // constant factor. At HEAD `far` is ~125_000_000 and `near` is ~8.
    assert!(
        far <= near.max(4096) * 16,
        "selecting ONE row cost {far} bytes at index 1e9 vs {near} bytes at index \
         10 — the membership store is O(highest index), which contradicts \
         docs/MODEL_VIEW.md §1 goal 2 (a 10M-row model is the same shape as a \
         10-row one)"
    );
}

/// Scratch measurement for the model-branch landing report (not for landing):
/// the store size of a one-row selection at row 1_000_000 on sniff.
#[test]
fn measure_one_row_at_one_million() {
    for idx in [10usize, 1_000_000, 999_999_999] {
        let bytes = bytes_for(|| {
            let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
            sel.click(idx);
            assert_eq!(sel.len(), 1);
            std::hint::black_box(&sel);
        });
        println!("MEASURE one row at {idx}: {bytes} bytes allocated");
    }
    let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
    sel.click(10);
    let order = 0..2_000_000usize;
    let mut bytes = 0;
    let t = std::time::Instant::now();
    let b = bytes_for(|| {
        sel.shift_click(1_000_000, order.clone());
        bytes = sel.len();
    });
    println!(
        "MEASURE shift_click 10..=1_000_000: {:?}, {b} bytes, len {bytes}",
        t.elapsed()
    );
}
