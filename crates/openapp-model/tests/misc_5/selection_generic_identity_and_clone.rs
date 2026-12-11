//! A selection is keyed by the MODEL's key (card `w5-24`), and its clone is
//! independent.
//!
//! - **Generic key**: a distinct newtype `SelId` (NOT `usize`, and in no
//!   numeric order) is stored verbatim — the anchor IS the clicked key — and a
//!   shift-extend spans the keys the VIEW shows between the anchor and the
//!   target, in the view's order, never a numeric range of the keys.
//! - **Clone independence**: cloning a selection and mutating each copy
//!   independently proves the key store was deep-copied, not shared.
//!
//! Kills: an anchor that is not the clicked key; a shift range computed from
//! the keys' own values instead of the view order; a `Clone` that shares the
//! backing store.

use openapp_model::{Selection, SelectionMode};

/// A newtype key distinct from `usize`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct SelId(usize);

/// The view shows its keys in THIS order — deliberately not numeric.
const VIEW: [SelId; 5] = [SelId(9), SelId(2), SelId(7), SelId(5), SelId(1)];

/// The anchor is the clicked key itself, and a shift-extend spans the view's
/// order between the anchor and the target.
#[test]
fn a_generic_key_is_stored_verbatim_and_shift_spans_the_view_order() {
    let mut sel = Selection::<SelId>::new(SelectionMode::Multiple);

    sel.click(SelId(2));
    assert_eq!(
        sel.anchor().copied(),
        Some(SelId(2)),
        "the anchor is the clicked key"
    );

    // From SelId(2) (view position 1) to SelId(5) (view position 3): the view
    // shows 2, 7, 5 in between — NOT the numeric range 2..=5.
    sel.shift_click(SelId(5), VIEW.to_vec());
    for key in [SelId(2), SelId(7), SelId(5)] {
        assert!(
            sel.contains(&key),
            "{key:?} lies between the anchor and the target in the view"
        );
    }
    assert_eq!(
        sel.len(),
        3,
        "{{2, 7, 5}}: the view's order, not a numeric range"
    );
    assert!(
        !sel.contains(&SelId(9)) && !sel.contains(&SelId(1)),
        "nothing outside the view range"
    );
    assert_eq!(
        sel.anchor().copied(),
        Some(SelId(2)),
        "anchor unchanged by shift, still SelId(2)"
    );
}

/// A second key proves the anchor tracks the clicked key, not a constant.
#[test]
fn a_generic_anchor_tracks_distinct_keys() {
    let mut sel = Selection::<SelId>::new(SelectionMode::Single);
    sel.click(SelId(41));
    assert_eq!(
        sel.anchor().copied(),
        Some(SelId(41)),
        "anchor is SelId(41), not a constant"
    );
    sel.click(SelId(7));
    assert_eq!(
        sel.anchor().copied(),
        Some(SelId(7)),
        "anchor moves to SelId(7) on the next click"
    );
    assert_eq!(
        sel.iter().collect::<Vec<_>>(),
        vec![SelId(7)],
        "single mode holds one key"
    );
}

/// Cloning a selection yields an INDEPENDENT deep copy: mutating the clone
/// does not touch the original, and vice versa.
#[test]
fn clone_deep_copies_multi_word_backing_store() {
    let mut s1 = Selection::<usize>::new(SelectionMode::Multiple);
    s1.click(0); // word 0
    s1.click(70); // word 1
    assert_eq!(s1.len(), 2, "s1 holds {{0,70}} across two words");

    let mut s2 = s1.clone();
    assert!(
        s2.contains(&0) && s2.contains(&70),
        "clone copied both words"
    );
    assert_eq!(s2.len(), 2, "clone copied the cardinality");

    // Mutate the clone in a FAR word (500, word 7) — must not appear in s1.
    s2.click(500);
    assert!(s2.contains(&500), "clone gained 500");
    assert!(
        !s1.contains(&500),
        "original did NOT gain 500 — backing Vec is not shared"
    );
    assert_eq!(
        s1.len(),
        2,
        "original cardinality unchanged by clone mutation"
    );
    assert_eq!(s2.len(), 3, "clone cardinality grew independently");

    // Mutate the ORIGINAL — must not appear in the clone.
    s1.click(0); // toggle 0 off in s1
    assert!(!s1.contains(&0), "s1 toggled 0 off");
    assert!(
        s2.contains(&0),
        "clone still has 0 — independent from s1's mutation"
    );
}
