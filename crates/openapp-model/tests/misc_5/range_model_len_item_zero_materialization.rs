//! W-32.1 — `RangeModel` `len`/`item` correctness over a 1M range **plus** the
//! zero-materialization per-index compute spy.
//!
//! Card: `docs/build/phase5.0-Model/p5m-32-rangemodel.md` §4 / INDEX W-32.1.
//!
//! Two coupled, band-aid-immune checks:
//!
//! 1. **Correctness (behavioral value capture over a 1M range).** `len()`,
//!    `item(i) == Some(start + i)` for a spread of indices, `item(len) == None`
//!    (upper bound exclusive, DD-3), and a non-zero base. Captured *values*, not
//!    a `bool`/return-proxy.
//!
//! 2. **Zero-materialization (the core).** A real per-index compute spy that
//!    observes the **production** arithmetic compute site, not an outer call
//!    count. The card's **option (a)**: a `#[doc(hidden)]` __test-support
//!    `RangeModel::item_with_spy(&self, index, &Cell<usize>)` shim that the
//!    public `item()` shares its single arithmetic compute site with. (It is
//!    `#[doc(hidden)]`, not `#[cfg(test)]`: this integration test compiles
//!    against the crate's normal build, where a `#[cfg(test)]` item would be
//!    invisible — same convention as `ListSubstrate`.) The cell is bumped
//!    **once per row value actually produced inside production**, so an impl
//!    that produces values in bulk drives the counter to the range size, not to
//!    the test loop's call count.
//!
//! Why band-aid-immune / what RED looks like (card §4) — and why option (a),
//! not (b): a test-local newtype wrapper (option (b)) that bumps a cell *then*
//! delegates to `inner.item()` counts the number of OUTER calls into the
//! wrapper (the test loop runs N), NOT any per-index work inside production.
//! An eager `Vec`-backed `item()` or a per-call full-range bulk fill is then
//! completely invisible to such a counter — it is a proxy/return-count, a
//! tautology of the test loop. Option (a) fixes this by putting the counter
//! *inside* the production compute path:
//! - Against an **eager** `RangeModel { items: Vec<usize> }` that `(0..n)
//!   .collect()`s in `new`: the construction probe below (`new` over a
//!   `usize::MAX/2`-sized range must return cheaply and not OOM/hang) cannot be
//!   satisfied — an eager collect of ~9.2e18 elements cannot allocate. **RED.**
//! - Against a **lazy-but-bulk** impl whose `item(i)` produces the whole range
//!   on first/each access: each produced value routes through the counted
//!   compute site, so a single query drives the counter to the range size
//!   instead of 1. **RED.**
//! - Against the correct arithmetic impl (`(i < len()).then(|| start + i)`,
//!   `len() = end - start`, **no collection field**): the construction probe
//!   returns instantly, and exactly one value is computed per query — the
//!   counter is exactly 30 after 30 distinct queries, 31 after one more.
//!   **GREEN.**

use openapp_model::ModelChannels;
use std::cell::Cell;
use std::rc::Rc;

use openapp_model::{ListModel, RangeModel};

#[test]
fn range_model_len_item_correct_over_one_million_and_non_zero_base() {
    // --- Check (1): correctness — behavioral value capture over a 1M range. ---
    let model = RangeModel::new(0..1_000_000);

    // `len` is the exact span (O(1) subtraction).
    assert_eq!(model.len(), 1_000_000, "len() must be end - start");
    assert!(!model.is_empty(), "a 1M range is not empty");

    // `item(i) == Some(i)` for `0..n` across a spread of indices (DD-3).
    for i in [0usize, 1, 499_999, 999_999] {
        assert_eq!(
            model.item(i),
            Some(i),
            "item({i}) over 0..1_000_000 must equal Some({i})"
        );
    }

    // Upper bound is **exclusive**: `item(len) == None` (DD-3).
    assert_eq!(
        model.item(1_000_000),
        None,
        "item(len) must be None — upper bound exclusive"
    );
    // And anything past the end is `None` too.
    assert_eq!(model.item(2_000_000), None, "item past the end is None");
    assert_eq!(model.item(usize::MAX), None, "item(usize::MAX) is None");

    // --- Non-zero base: value == start + index (DD-3). ---
    let based = RangeModel::new(100..1_000_100);
    assert_eq!(based.len(), 1_000_000, "non-zero-base len() == end - start");
    assert_eq!(
        based.item(0),
        Some(100),
        "item(0) over 100..1_000_100 must equal Some(100) == start + 0"
    );
    assert_eq!(
        based.item(999_999),
        Some(1_000_099),
        "item(999_999) over 100..1_000_100 must equal Some(1_000_099) == start + 999_999"
    );
    assert_eq!(
        based.item(1_000_000),
        None,
        "item(len) over a non-zero base is None — upper bound exclusive"
    );

    // Empty range: degenerate but must hold the same arithmetic.
    let empty = RangeModel::new(5..5);
    assert_eq!(empty.len(), 0, "5..5 has len 0");
    assert!(empty.is_empty(), "5..5 is empty (is_empty default)");
    assert_eq!(empty.item(0), None, "item(0) of an empty range is None");
}

#[test]
fn range_model_zero_materialization_compute_spy_counts_one_per_query() {
    // --- Check (2): zero-materialization per-index compute spy (the core). ---
    //
    // The counter is bumped by `RangeModel::item_with_spy` — the `#[cfg(test)]`
    // shim that delegates to the *single arithmetic production compute site*
    // (`compute_item`), the very site the public `item()` also routes through.
    // The cell therefore counts **row values actually produced inside
    // production**, NOT the number of outer calls the test loop makes. A
    // bulk-producing impl routes each produced value through this counted site
    // and so drives the counter to the range size, not to the loop count.
    let compute_count = Cell::new(0usize);

    let model = RangeModel::new(0..1_000_000);

    // A `len()`/`is_empty()` probe must NOT drive the per-index compute counter
    // (DD-4: `len` is O(1) subtraction, not iteration). These do not touch the
    // compute site at all.
    assert_eq!(model.len(), 1_000_000, "len() delegates to end - start");
    assert!(!model.is_empty(), "is_empty() rides on len(), not item()");
    assert_eq!(
        compute_count.get(),
        0,
        "len()/is_empty() must not drive the per-index compute counter"
    );

    // 30 distinct index queries. Each must compute exactly its one value via the
    // production compute path the spy sits on.
    let queries: Vec<usize> = (0..30).map(|k| k * 33_333).collect();
    assert_eq!(queries.len(), 30, "exactly 30 distinct query indices");
    for &i in &queries {
        // Capture the value too — proves the compute returned the right answer,
        // so the count is over *real* work, not no-ops.
        assert_eq!(
            model.item_with_spy(i, &compute_count),
            Some(i),
            "item_with_spy({i}) must compute Some({i}) over 0..1_000_000"
        );
    }

    // The counter is **exactly 30** — one real production compute per query —
    // and crucially **never 1_000_000**. A bulk/eager `item()` would route every
    // produced value through this counted compute site and trip it to the range
    // size; an eager fill in `new` is caught by the construction probe below.
    assert_eq!(
        compute_count.get(),
        30,
        "30 distinct item() queries must compute exactly 30 values, never 1_000_000"
    );
    assert_ne!(
        compute_count.get(),
        1_000_000,
        "the spy must never trip to the full range size — that is the bulk-fill RED state"
    );

    // One more distinct query: the counter advances by exactly one, confirming
    // the per-call increment is 1, not a hidden batch.
    assert_eq!(
        model.item_with_spy(123_456, &compute_count),
        Some(123_456),
        "an extra query computes its one value"
    );
    assert_eq!(
        compute_count.get(),
        31,
        "an additional distinct query increments the compute counter by exactly one"
    );

    // An out-of-range query computes NO value (the guard returns None before the
    // arithmetic), so the counter does NOT advance — the bump is fused to a real
    // value production, not to the call.
    assert_eq!(
        model.item_with_spy(1_000_000, &compute_count),
        None,
        "item_with_spy(len) is None — upper bound exclusive"
    );
    assert_eq!(
        compute_count.get(),
        31,
        "an out-of-range query produces no value and so does not bump the counter"
    );
}

#[test]
fn range_model_construction_materializes_nothing_even_over_an_astronomical_range() {
    // --- Check (2b): the structural zero-materialization pin (band-aid-immune
    // against eager-fill-in-`new`). ---
    //
    // The compute-counter on `item_with_spy` cannot, by construction, ever
    // observe work done *inside* `new` (the spy cell is created by the test and
    // only `item_with_spy` bumps it). So a counter assertion proves nothing
    // about `new`. The *real* observable that distinguishes "stores two usize"
    // from "(0..n).collect() in new" is RESOURCE COST: constructing a
    // `RangeModel` over a range with ~9.2e18 elements is instant and free for
    // the arithmetic impl, and impossible (OOM / effectively-infinite hang) for
    // any impl that eagerly walks or collects the range in `new`.
    //
    // `usize::MAX / 2` elements * 8 bytes ≈ 3.7e19 bytes — no machine can
    // allocate it. If `new` returns at all (it does, instantly), `new` did not
    // materialize the range. This is the construction half of DD-1, pinned by a
    // band-aid-immune structural/performance observable rather than a vacuous
    // counter read.
    let huge = RangeModel::new(0..(usize::MAX / 2));

    // `len()` is still O(1) subtraction over the astronomical span — it does not
    // iterate (DD-4).
    assert_eq!(
        huge.len(),
        usize::MAX / 2,
        "len() over an astronomical range is end - start, computed instantly"
    );
    assert!(!huge.is_empty(), "the astronomical range is non-empty");

    // And a single arithmetic query into it still computes exactly one value —
    // verified through the compute spy: one bump, not 9.2e18.
    let compute_count = Cell::new(0usize);
    assert_eq!(
        huge.item_with_spy(7, &compute_count),
        Some(7),
        "item_with_spy(7) over the astronomical range computes its one value"
    );
    assert_eq!(
        huge.item_with_spy(usize::MAX / 2 - 1, &compute_count),
        Some(usize::MAX / 2 - 1),
        "item_with_spy(len-1) computes the last value arithmetically"
    );
    assert_eq!(
        compute_count.get(),
        2,
        "exactly two values were produced — no bulk walk of the 9.2e18-element range"
    );

    // A non-zero astronomical base also holds the arithmetic.
    let based = RangeModel::new((usize::MAX / 4)..(usize::MAX / 2));
    assert_eq!(
        based.len(),
        usize::MAX / 2 - usize::MAX / 4,
        "non-zero-base astronomical len() is end - start"
    );
    assert_eq!(
        based.item(0),
        Some(usize::MAX / 4),
        "item(0) of the astronomical non-zero base is Some(start)"
    );
}

#[test]
fn range_model_subscribe_yields_a_droppable_subscription_never_notified() {
    // DD-2: a `RangeModel` is immutable-after-construction, so `subscribe`
    // returns a genuine `Subscription` that is valid to hold and drop but is
    // never notified. Band-aid-immune observable: a listener-owned fire counter
    // that stays at **0** for the subscription's whole life (there is no mutator
    // that could fire it), and dropping the handle is clean.
    let fired = Rc::new(Cell::new(0usize));
    let model = RangeModel::new(0..10);

    let fired_in = fired.clone();
    let sub = model.subscribe(move |_change| {
        fired_in.set(fired_in.get() + 1);
    });

    // No mutator exists on `RangeModel`, so nothing can ever notify. The
    // listener never fires.
    assert_eq!(
        fired.get(),
        0,
        "an immutable RangeModel never notifies its subscriber"
    );

    // The handle drops cleanly (RAII unregister, DD3) — no panic, no leak.
    drop(sub);
    assert_eq!(
        fired.get(),
        0,
        "dropping the subscription does not fire the listener either"
    );
}
