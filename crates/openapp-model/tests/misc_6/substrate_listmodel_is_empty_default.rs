//! SUBSTRATE GAP WITNESS — `ListModel::is_empty` TRAIT DEFAULT body at the
//! `{0, 1}` length boundary.
//!
//! Gap: list.rs:130-132 (`fn is_empty(&self) -> bool { self.len() == 0 }`).
//! The default is asserted on `VecModel` (a concrete impl), but NOT through the
//! `ListModel` trait default on a fixture that does NOT override it, at the
//! `len ∈ {0, 1}` boundary. The `== 0` discrimination on the un-overridden
//! default is only indirectly covered.
//!
//! Kills:
//!   - `self.len() == 0` -> `self.len() <= 1` (calls a 1-element model empty)
//!   - `self.len() == 0` -> `self.len() != 0` (inverts)
//!
//! Band-aid-immune observable: the ACTUAL bool returned by the trait default at
//! the boundary on a fixture that does NOT override `is_empty` (so we are
//! reading the substrate-trait default itself, not a concrete override). The
//! fixture's `len` is settable, so we drive `len` through `0 -> 1 -> 0` and pin
//! the default's answer at each step.

use std::cell::Cell;

use openapp_model::{ListChange, ListModel, Notifier};

/// A minimal `ListModel` whose length is a settable `Cell<usize>` and which
/// does **NOT** override `is_empty` — so `is_empty()` resolves to the trait
/// default body. `item` is a stub (never read by this witness); `subscribe`
/// routes into a real `ListSubstrate` so the impl is a faithful `ListModel`.
struct LenOnlyModel {
    len: Cell<usize>,
    notifier: Notifier<ListChange>,
}

impl LenOnlyModel {
    fn new() -> Self {
        LenOnlyModel {
            len: Cell::new(0),
            notifier: Notifier::<ListChange>::new(),
        }
    }
    fn set_len(&self, n: usize) {
        self.len.set(n);
    }
}

impl ListModel for LenOnlyModel {
    type Item = i32;

    fn len_untracked(&self) -> usize {
        self.len.get()
    }

    fn item_untracked(&self, index: usize) -> Option<i32> {
        // A trivial materialization for any in-range index; not exercised by the
        // is_empty witness, but kept faithful.
        if index < self.len.get() {
            Some(index as i32)
        } else {
            None
        }
    }

    // NOTE: `is_empty` is DELIBERATELY NOT overridden — this witness pins the
    // trait DEFAULT body (`self.len() == 0`).
}

impl openapp_model::ModelPublisher for LenOnlyModel {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

#[test]
fn is_empty_default_pins_the_len_eq_0_boundary() {
    let model = LenOnlyModel::new();

    // len == 0 → empty. Distinguishes `== 0` from `!= 0` (which would be false).
    model.set_len(0);
    assert!(
        model.is_empty(),
        "the trait default `len() == 0` reports empty at len 0 \
         (a `!= 0` mutant would report false here)"
    );

    // len == 1 → NOT empty. This is the load-bearing discrimination:
    //   - `== 0`  → false  (correct)
    //   - `<= 1`  → true   (mutant: wrongly calls a 1-element model empty)
    //   - `!= 0`  → true   (mutant: inverted)
    model.set_len(1);
    assert!(
        !model.is_empty(),
        "the trait default reports NON-empty at len 1 \
         (a `<= 1` mutant wrongly returns true; a `!= 0` mutant also wrongly returns true)"
    );

    // len == 2 → NOT empty (a second non-empty point, away from the {0,1} edge).
    model.set_len(2);
    assert!(!model.is_empty(), "non-empty at len 2");

    // Drain back to 0 → empty again, proving the default re-reads live `len`.
    model.set_len(0);
    assert!(
        model.is_empty(),
        "the trait default re-reads live len and reports empty again after draining to 0"
    );
}
