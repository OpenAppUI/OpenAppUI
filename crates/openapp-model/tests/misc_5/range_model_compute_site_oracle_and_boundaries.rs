//! GAP — `RangeModel`'s shared arithmetic compute site
//! (`range_model.rs:100-117` `compute_item`, `:183-189` public `item`,
//! `:138-141` `item_with_spy`) is under-pinned at five specific points the
//! existing W-32.1 witness leaves open:
//!
//!   3. **Shared-compute-site oracle.** No test asserts the public `item(i)` and
//!      `item_with_spy(i, &spy)` return the SAME value for the same index over a
//!      NON-ZERO base (where value != index). The DD-1 claim "the spy cannot
//!      observe a different code path than the one users hit" is asserted only by
//!      construction, never pinned. A mutant that diverges the two paths (e.g.
//!      `item` returns `Some(index)` ignoring `start`, or drops the bounds guard)
//!      survives the existing tests because the spy test only drives
//!      `item_with_spy` and the 0-base correctness test masks a start-ignore.
//!
//!   4. **Empty-range compute-spy (no value => no bump).** The existing spy runs
//!      only against NON-empty ranges. The `else { None }` arm of `compute_item`
//!      (no bump) is never exercised by the spy on an EMPTY range.
//!
//!   5. **Single-element off-by-one boundary.** No `len == 1` range probes the
//!      tightest off-by-one (`item(0) == Some`, `item(1) == None`). Existing
//!      tests jump from empty (len 0) straight to 1M.
//!
//!   6. **Non-zero-base spy VALUE capture.** The spy is driven only over a
//!      0-base range (value == index), so a `compute_item` mutated to
//!      `Some(index)` (dropping `start`) is INVISIBLE to the spy. The non-zero
//!      base is checked only through public `item()`, never the spied site.
//!
//!   8. **`usize::MAX` end boundary.** `len()` is exercised at `usize::MAX/2` but
//!      never at the true numeric MAX (`0..usize::MAX`, `len == usize::MAX`), nor
//!      `item` at the saturated index boundary.
//!
//! ## Why band-aid-immune
//!
//! Every observable is a CAPTURED VALUE or a SPY COUNTER read, never a bare
//! `bool`/return-proxy:
//!   * the oracle asserts `item(i) == item_with_spy(i, &spy)` (two captured
//!     returns, equal), so a path-divergence mutant fails;
//!   * the spy-counter (`Cell<usize>`) is read for `== 0` / `== exact-N`, fused
//!     to real per-value production inside `compute_item`;
//!   * the boundary cases capture the actual `Some(start+index)` / `None` values
//!     at the off-by-one and at the saturated numeric extreme.

use std::cell::Cell;

use openapp_model::{ListModel, RangeModel};

// ===========================================================================
// GAP 3 — public `item()` and `item_with_spy()` share the compute site
// (oracle equivalence over a NON-ZERO base, so value != index).
// ===========================================================================

#[test]
fn public_item_and_spy_share_the_compute_site_over_a_non_zero_base() {
    // Non-zero base so `value (= start + index) != index`. A mutant that routes
    // `item()` around `compute_item` — e.g. `Some(self.range.start + index)`
    // dropping the bounds guard, or `Some(index)` ignoring `start`, or
    // `Some(self.range.end + index)` (wrong endpoint) — diverges from
    // `item_with_spy` (which stays on the real site) and is caught here.
    let m = RangeModel::new(100..200);
    let spy = Cell::new(0usize);

    // Probe across the full shape: in-range (incl. base and last), the exclusive
    // upper bound (index == len), and well past the end. Capture BOTH returns and
    // assert equality — including the `None` cases.
    for i in [0usize, 1, 50, 99, 100, 150, usize::MAX] {
        let via_public = m.item(i);
        let via_spy = m.item_with_spy(i, &spy);
        assert_eq!(
            via_public, via_spy,
            "public item({i}) and item_with_spy({i}) must return the same value — \
             both route through the single compute_item site (DD-1)"
        );
    }

    // Sanity on the captured values themselves (so the equality above is over
    // *correct* answers, not two matched-wrong returns): the in-range probes are
    // start + index, the out-of-range probes are None.
    assert_eq!(m.item(0), Some(100), "item(0) over 100..200 is start");
    assert_eq!(m.item(99), Some(199), "item(99) is start + 99 == last");
    assert_eq!(
        m.item(100),
        None,
        "item(100) == item(len) is None (exclusive)"
    );
}

#[test]
fn spy_path_equals_public_path_over_an_empty_range_too() {
    // The shared-site oracle must hold on an empty range as well: both paths
    // return None for every index, and (separately, GAP 4) the spy does not bump.
    let empty = RangeModel::new(5..5);
    let spy = Cell::new(0usize);
    for i in [0usize, 1, 4, 5, 100, usize::MAX] {
        assert_eq!(
            empty.item(i),
            empty.item_with_spy(i, &spy),
            "on an empty range, public item({i}) and the spy both yield None"
        );
        assert_eq!(empty.item(i), None);
    }
}

// ===========================================================================
// GAP 4 — empty-range compute-spy: the `else { None }` arm produces no value
// and so NEVER bumps the counter.
// ===========================================================================

#[test]
fn empty_range_produces_no_value_and_never_bumps_the_compute_counter() {
    // The existing spy test only runs against non-empty ranges, so the
    // "no value produced => no bump" fusion on an EMPTY range is unpinned.
    // Here `len() == 0`, so EVERY index falls into the `else { None }` arm:
    // the spy must return None AND leave the counter at 0.
    let empty = RangeModel::new(5..5);
    let c = Cell::new(0usize);

    assert_eq!(
        empty.item_with_spy(0, &c),
        None,
        "item_with_spy(0) on an empty range is None (index 0 is out of 0..0)"
    );
    assert_eq!(
        empty.item_with_spy(usize::MAX, &c),
        None,
        "item_with_spy(usize::MAX) on an empty range is None"
    );

    assert_eq!(
        c.get(),
        0,
        "an empty range produces NO value, so the compute counter never bumps — \
         kills `index < len()` -> `<=` (which would let index 0 on 5..5 fall \
         into the bump arm) and kills moving the bump above the guard"
    );
}

// ===========================================================================
// GAP 5 — single-element (len == 1) off-by-one boundary: the tightest case.
// ===========================================================================

#[test]
fn single_element_range_pins_the_off_by_one_boundary() {
    // The tightest off-by-one: a len==1 model probed at exactly index 0 (Some)
    // and index 1 (None). Use a NON-ZERO base (42..43) so a start-dropping mutant
    // is *also* exposed at this boundary.
    let one = RangeModel::new(42..43);

    assert_eq!(one.len(), 1, "42..43 has exactly one element");
    assert!(!one.is_empty(), "a single-element range is not empty");

    // Public item() at the boundary.
    assert_eq!(
        one.item(0),
        Some(42),
        "item(0) of 42..43 is Some(42) == start"
    );
    assert_eq!(
        one.item(1),
        None,
        "item(1) of 42..43 is None — index == len == 1 is out of range \
         (kills `index < len()` -> `<=`, which would give Some(43))"
    );

    // And through the spied site, with the counter pinning that exactly ONE
    // in-range value was computed (index 0), and the out-of-range index 1
    // produced nothing.
    let c = Cell::new(0usize);
    assert_eq!(one.item_with_spy(0, &c), Some(42));
    assert_eq!(one.item_with_spy(1, &c), None);
    assert_eq!(
        c.get(),
        1,
        "exactly one in-range value computed (index 0); the out-of-range \
         index 1 produced no value and did not bump"
    );

    // A 0-based single-element range as a second instance of the boundary, so
    // the witness is not specific to one base.
    let zero_based = RangeModel::new(0..1);
    assert_eq!(zero_based.item(0), Some(0));
    assert_eq!(zero_based.item(1), None, "item(1) of 0..1 is None");
}

// ===========================================================================
// GAP 6 — non-zero-base spy VALUE capture: drive the spy where value != index,
// so a `start`-dropping mutant inside the spied site is caught.
// ===========================================================================

#[test]
fn spy_captures_start_plus_index_over_a_non_zero_base() {
    // The existing spy test runs only over a 0-base range, where the returned
    // value equals the index — so `compute_item` mutated to `Some(index)`
    // (dropping `start`) is INVISIBLE to the spy. Drive the spy over a non-zero
    // base (100..150) so `value = start + index != index`, and capture the
    // actual values through the SPIED site specifically.
    let based = RangeModel::new(100..150);
    let c = Cell::new(0usize);

    assert_eq!(
        based.item_with_spy(0, &c),
        Some(100),
        "item_with_spy(0) over 100..150 is Some(100) == start + 0 — \
         kills `start + index` -> `index` inside the spied compute site"
    );
    assert_eq!(
        based.item_with_spy(49, &c),
        Some(149),
        "item_with_spy(49) is Some(149) == start + 49 == last in-range value"
    );
    assert_eq!(
        based.item_with_spy(50, &c),
        None,
        "item_with_spy(50) == item_with_spy(len) is None (upper bound exclusive)"
    );

    assert_eq!(
        c.get(),
        2,
        "exactly two in-range values produced (indices 0 and 49); index 50 was \
         out of range and produced nothing"
    );

    // Mid-range value too, to pin the arithmetic isn't only right at the ends.
    let c2 = Cell::new(0usize);
    assert_eq!(
        based.item_with_spy(25, &c2),
        Some(125),
        "item_with_spy(25) is Some(125) == start + 25"
    );
    assert_eq!(c2.get(), 1);
}

// ===========================================================================
// GAP 8 — the true `usize::MAX` end boundary: `0..usize::MAX` (len == MAX) and
// `item` at the saturated index boundary. O(1) arithmetic, so it stays instant.
// ===========================================================================

#[test]
fn len_and_item_at_the_usize_max_end_boundary() {
    // `len()` is exercised elsewhere only up to usize::MAX/2. Pin the true
    // numeric extreme: `0..usize::MAX` has `len == usize::MAX`. Pure arithmetic,
    // so this is instant — it does NOT iterate (DD-4).
    let m = RangeModel::new(0..usize::MAX);

    assert_eq!(
        m.len(),
        usize::MAX,
        "len() of 0..usize::MAX is exactly usize::MAX (end - start at the extreme) — \
         kills an `end - start` -> `± 1` off-by-one that smaller ranges tolerate \
         as noise but is exact here"
    );
    assert!(!m.is_empty(), "0..usize::MAX is non-empty");

    let c = Cell::new(0usize);

    // The largest in-range index is `usize::MAX - 1` (== len - 1); it computes
    // its one value via the spied site.
    assert_eq!(
        m.item_with_spy(usize::MAX - 1, &c),
        Some(usize::MAX - 1),
        "item_with_spy(usize::MAX - 1) is Some(usize::MAX - 1) == start + (len - 1)"
    );

    // The saturated boundary itself: index == len == usize::MAX is OUT of range.
    // Note `<=` here would admit usize::MAX and try to compute `start + usize::MAX`
    // (0 + usize::MAX == usize::MAX, but `<=` admitting it is still semantically
    // wrong — index == len must be exclusive). The `<` guard rejects it.
    assert_eq!(
        m.item_with_spy(usize::MAX, &c),
        None,
        "item_with_spy(usize::MAX) == item_with_spy(len) is None — \
         index == len == usize::MAX is out of range (kills `<` -> `<=` at the \
         saturated boundary)"
    );

    assert_eq!(
        c.get(),
        1,
        "exactly one in-range value produced at the extreme; the boundary index \
         produced nothing — no walk of the ~1.8e19-element range"
    );

    // Public item() agrees with the spy at the boundary (shared-site oracle at
    // the extreme).
    assert_eq!(m.item(usize::MAX - 1), Some(usize::MAX - 1));
    assert_eq!(m.item(usize::MAX), None);
}

#[test]
fn len_at_one_offset_from_max_end() {
    // `1..usize::MAX`: end is the numeric extreme but start is 1, so
    // len == usize::MAX - 1 and item(0) == Some(1). Pins the end==usize::MAX
    // endpoint together with a non-zero base at the extreme.
    let m = RangeModel::new(1..usize::MAX);
    assert_eq!(
        m.len(),
        usize::MAX - 1,
        "len() of 1..usize::MAX is usize::MAX - 1 == end - start"
    );
    assert_eq!(
        m.item(0),
        Some(1),
        "item(0) of 1..usize::MAX is Some(1) == start"
    );

    let c = Cell::new(0usize);
    // Last in-range index is len - 1 == usize::MAX - 2, value == start + (len-1)
    // == 1 + (usize::MAX - 2) == usize::MAX - 1.
    assert_eq!(
        m.item_with_spy(usize::MAX - 2, &c),
        Some(usize::MAX - 1),
        "item_with_spy(len - 1) is Some(usize::MAX - 1) == start + (len - 1)"
    );
    assert_eq!(
        m.item_with_spy(usize::MAX - 1, &c),
        None,
        "item_with_spy(len) is None at the offset-from-max boundary"
    );
    assert_eq!(c.get(), 1, "one in-range value, none out of range");
}
