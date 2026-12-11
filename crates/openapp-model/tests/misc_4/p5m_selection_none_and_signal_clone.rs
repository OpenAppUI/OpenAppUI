//! W-50.5 — `None`-mode no-op + `Clone` fidelity
//! [zero cardinality after mutation + deep-copy equality].
//!
//! Two coupled checks, both band-aid-immune:
//!
//! (a) **None no-op (DD-B):** in [`SelectionMode::None`], three mutating calls
//! (`click(2); modifier_click(5); shift_click(7)`) leave the set empty —
//! `len() == 0` read off the backing BitSet popcount. Any transition that
//! mutates in `None` mode (a forgotten `None` arm) makes `len()` non-zero.
//!
//! (b) **Clone fidelity:** a `Selection` holding `{3}` with `anchor == Some(3)`,
//! when `.clone()`d, yields an independent, faithful deep copy:
//! `s2.contains(&3) && s2.len() == 1 && s2.anchor().copied() == s1.anchor().copied()`. This is
//! exactly the fidelity the documented cross-view `Signal<Selection<I>>` sync
//! requires (DD-D). A `Clone` that shares/aliases or drops the `anchor` fails.
//!
//! Greened by: (a) the `None`-mode early-return in every transition (DD-B);
//! (b) `#[derive(Clone)]` on `Selection<I>` resting on `BitSet: Clone`
//! (`Vec<u64>` clones its words) + `I: Clone` (via `Copy`).

use openapp_model::{Selection, SelectionMode};

#[test]
fn none_mode_is_a_no_op_across_every_transition() {
    let mut sel = Selection::<usize>::new(SelectionMode::None);

    sel.click(2);
    sel.modifier_click(5);
    sel.shift_click(7, 0..usize::MAX);

    assert_eq!(
        sel.len(),
        0,
        "None mode: three mutating calls leave the selection empty"
    );
    assert!(!sel.contains(&2));
    assert!(!sel.contains(&5));
    assert!(!sel.contains(&7));
    assert_eq!(
        sel.anchor().copied(),
        None,
        "None mode never records an anchor"
    );
}

#[test]
fn clone_is_a_faithful_independent_deep_copy() {
    let mut s1 = Selection::<usize>::new(SelectionMode::Multiple);
    s1.click(3);
    assert!(s1.contains(&3) && s1.len() == 1 && s1.anchor().copied() == Some(3));

    let s2 = s1.clone();

    // The clone faithfully copies BOTH the BitSet membership and the anchor.
    assert!(s2.contains(&3), "clone copied the selected bit");
    assert_eq!(s2.len(), 1, "clone copied the cardinality");
    assert_eq!(
        s2.anchor().copied(),
        s1.anchor().copied(),
        "clone copied the anchor (not reset to None)"
    );

    // And the copy is INDEPENDENT — mutating the clone does not touch s1.
    let mut s2 = s2;
    s2.click(8);
    assert!(s2.contains(&8), "clone mutated independently");
    assert!(!s1.contains(&8), "original is unaffected by clone mutation");
    assert_eq!(s1.len(), 1, "original cardinality unchanged");
}
