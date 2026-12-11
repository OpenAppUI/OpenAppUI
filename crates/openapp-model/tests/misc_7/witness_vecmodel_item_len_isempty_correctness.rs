//! W-03.2 WITNESS — `item` / `len` / `is_empty` return the ACTUAL stored values
//! at exact boundaries.
//! Card: p5m-03 (docs/build/phase5.0-Model/p5m-03-vecmodel.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-03.2).
//!
//! Observable (band-aid-immune, AP#15): on `VecModel::from(vec![10, 20, 30])`,
//! the ACTUAL stored content at exact boundaries — concrete `Some(10)` /
//! `Some(30)` / `None` values and exact length/emptiness, NOT a constant, NOT a
//! default, NOT a proxy flag:
//!   - `item(0) == Some(10)` and `item(2) == Some(30)` — the REAL stored value
//!   - `item(3) == None` — one-past-the-end boundary
//!   - `item(usize::MAX) == None` — extreme out-of-bounds (no panic, no wrap)
//!   - `len() == 3`
//!   - `is_empty() == false`
//!
//! then after `clear()`:
//!   - `len() == 0`, `is_empty() == true`, `item(0) == None`
//!
//! Wrong-fixes this catches (per the card §4 is_red matrix):
//!   (a) `item` returning `Some(T::default())` or a constant instead of the
//!       stored value -> the `Some(10)` / `Some(30)` assertions fail.
//!   (b) A constant / stale `len` that doesn't track mutation -> the post-clear
//!       `len() == 0` assertion fails.
//!   (c) A `>=`-vs-`>` boundary bug in `item` -> `item(3)` returning
//!       `Some(...)` instead of `None`, or `item(usize::MAX)` panicking /
//!       wrapping.
//!   (d) An overridden `is_empty` that desyncs from `len` after `clear`.
//!
//! is_red = true (conceptual) — GREEN against the correct wiring
//! (`item(i) = get(i).cloned()`, `len() = Vec::len`, default `is_empty`), RED
//! under each named wrong-fix.
//!
//! Greening mechanism (traced end-to-end to the observable):
//!   - `item(i)` borrows `items` and returns `.get(i).cloned()`: `Vec::get`
//!     returns `None` for any `i >= len` (handles both the `3` and `usize::MAX`
//!     boundaries with no panic), `cloned()` yields the actual stored `T`.
//!   - `len()` returns `items.borrow().len()`.
//!   - `is_empty()` is the trait DEFAULT `len() == 0` (DD-03c, not overridden).
//!   - `clear()` (DD-03b) empties `items`, so the post-clear borrows observe
//!     `len() == 0` -> `is_empty() == true` -> `item(0) == None`.

use openapp_model::{ListModel, VecModel};

#[test]
fn item_len_isempty_correct_at_exact_boundaries() {
    // Seed with KNOWN, NON-DEFAULT values so a `Some(default)` / constant
    // wrong-fix cannot coincidentally match. `i32::default()` is `0`; none of
    // the seeded values is `0`.
    let model: VecModel<i32> = VecModel::from(vec![10, 20, 30]);

    // ----- Actual stored values at exact boundaries (pre-clear) -----

    // In-bounds: the REAL stored value, not a default.
    assert_eq!(
        model.item(0),
        Some(10),
        "item(0) must be the stored value Some(10), not Some(default) / a constant"
    );
    assert_eq!(
        model.item(2),
        Some(30),
        "item(2) must be the stored value Some(30), not Some(default) / a constant"
    );

    // One-past-the-end: None (a `>=`-vs-`>` boundary bug returns Some here).
    assert_eq!(
        model.item(3),
        None,
        "item(3) is one past the end -> None (a >=/> boundary bug would return Some)"
    );

    // Extreme out-of-bounds: None, with NO panic and NO wrap.
    assert_eq!(
        model.item(usize::MAX),
        None,
        "item(usize::MAX) must be None with no panic / no wrap (Vec::get bounds)"
    );

    // Length + emptiness.
    assert_eq!(model.len(), 3, "len() tracks the live Vec length");
    assert!(
        !model.is_empty(),
        "is_empty() == false on a 3-element model (default len()==0)"
    );

    // ----- After clear(): len/emptiness/content all reflect the empty Vec -----
    model.clear();

    assert_eq!(
        model.len(),
        0,
        "after clear() len() must be 0 (a constant/stale len would fail here)"
    );
    assert!(
        model.is_empty(),
        "after clear() is_empty() must be true (default len()==0 stays in sync)"
    );
    assert_eq!(
        model.item(0),
        None,
        "after clear() item(0) must be None (the Vec is empty)"
    );
}

/// A second, narrower witness pinning that `len` / `item` / `is_empty` track
/// LIVE state across a mix of mutations (not just the clear boundary) — so a
/// constant-`len` or `Some(default)`-`item` wrong-fix that happened to match the
/// seed is caught when the contents change.
#[test]
fn item_and_len_track_live_state_across_mutations() {
    let model: VecModel<&'static str> = VecModel::from(vec!["a", "b", "c"]);
    assert_eq!(model.len(), 3);
    assert!(!model.is_empty());

    // push -> the new tail item reads back.
    model.push("d");
    assert_eq!(model.len(), 4);
    assert_eq!(
        model.item(3),
        Some("d"),
        "pushed value reads back at the tail"
    );

    // insert at 0 -> shifts the rest; item(0) is the inserted value.
    model.insert(0, "z");
    assert_eq!(model.len(), 5);
    assert_eq!(model.item(0), Some("z"), "inserted value at the head");
    assert_eq!(model.item(1), Some("a"), "prior head shifted up by one");

    // remove(2) -> "b" removed; later items shift down.
    let removed = model.remove(2);
    assert_eq!(removed, "b", "remove returns the removed value");
    assert_eq!(model.len(), 4);
    assert_eq!(
        model.item(2),
        Some("c"),
        "post-remove the index shifts down"
    );

    // update(0) -> replaces in place; len unchanged.
    model.update(0, "Z");
    assert_eq!(model.len(), 4);
    assert_eq!(
        model.item(0),
        Some("Z"),
        "updated value reads back in place"
    );

    // One-past-the-end after the mutations is None (live-tracked boundary).
    assert_eq!(
        model.item(4),
        None,
        "item(len) is None after the mutation mix"
    );
}
