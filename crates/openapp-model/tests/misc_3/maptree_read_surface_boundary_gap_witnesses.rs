//! GAP WITNESSES for the `MapTreeModel` READ surface (`src/map_tree_model.rs`)
//! — two boundary holes the Stage-A audit pinned:
//!
//! - **GAP 12 — `is_expandable` across the live `child_count` transition.**
//!   `is_expandable` (the trait default `child_count(node) > 0`,
//!   `src/tree.rs:214-216`) is tested at 0 (leaf → false) and >0 (root → true),
//!   but NOT across a LIVE transition: a node that becomes expandable after an
//!   insert and non-expandable again after its last child is removed (the
//!   `>0 <-> ==0` boundary), nor on an UNKNOWN node (`child_count 0 → false`).
//!   Kills `child_count(node) > 0 -> >= 0` (always true), `-> < 0` / `-> != 0`,
//!   and a `child_count` that returns a stale value across mutation.
//!
//! - **GAP 13 — `child()` `usize::MAX` & missing-node `and_then` short-circuit.**
//!   `child(node, child_count(node))` (one-past-end → None) is swept, but
//!   `child(node, usize::MAX)` (the `Vec::get` huge-index path),
//!   `child(MISSING_node, 0)` (the `and_then` short-circuit when
//!   `children.get(&node)` is None — distinct from an in-range OOB), and
//!   `child(existing-but-empty, 0)` are not explicitly pinned. Kills
//!   `children.get(&node).and_then(|c| c.get(index)) -> a map/unwrap_or form`,
//!   `and_then -> and`, and any hand-rolled `index < len` bounds check that
//!   mishandles `usize::MAX` overflow vs the real `Vec::get`.
//!
//! **Band-aid-immune observables (never a bare bool/return):** the actual live
//! boolean from `is_expandable` read at each side of the `>0` boundary across REAL
//! insert/remove mutations, and the actual `Option<K>` from `child` at each
//! distinct branch (huge index / missing node / existing-but-empty).

use openapp_model::{MapTreeModel, TreeModel};

// ===========================================================================
// GAP 12 — is_expandable across the live child_count transition.
// ===========================================================================

/// `is_expandable` flips with the live child count: false at 0 children, true
/// after an insert, false again after the last child is removed. Reads the live
/// boolean across the exact `>0` boundary — a `>= 0` mutant (always true) fails
/// the leaf/post-removal reads; a `< 0` / `!= 0` mutant fails too.
#[test]
fn is_expandable_flips_across_the_live_child_count_boundary() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());

    // 0 children → NOT expandable (the `> 0` is false; a `>= 0` mutant wrongly
    // says true here).
    assert!(
        !tree.is_expandable(0),
        "a fresh root with zero children is not expandable"
    );
    assert_eq!(tree.child_count(0), 0, "precondition: zero children");

    // Insert a child → child_count 1 → expandable (crosses 0 -> 1).
    tree.insert_child(0, 1, "child".into()).unwrap();
    assert_eq!(tree.child_count(0), 1, "child_count is now 1");
    assert!(tree.is_expandable(0), "root with one child is expandable");

    // Remove the only child → child_count back to 0 → NOT expandable again
    // (crosses 1 -> 0). A stale `child_count` would keep reporting 1 here.
    tree.remove_subtree(1).unwrap();
    assert_eq!(
        tree.child_count(0),
        0,
        "child_count returned to 0 after removal"
    );
    assert!(
        !tree.is_expandable(0),
        "root is non-expandable again after its last child is removed"
    );

    // An UNKNOWN node: child_count 0 → not expandable.
    assert!(
        !tree.is_expandable(999),
        "an unknown node (zero children) is not expandable"
    );
}

/// The boundary also holds for a non-root INTERIOR node: a freshly-inserted leaf
/// becomes expandable when given a grandchild and non-expandable when that
/// grandchild is removed — so the `> 0` boundary is exercised away from the root
/// too.
#[test]
fn is_expandable_boundary_holds_for_an_interior_node() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "interior".into()).unwrap();

    // 1 is a leaf so far → not expandable.
    assert!(
        !tree.is_expandable(1),
        "a freshly-inserted leaf is not expandable"
    );

    // Give 1 a child → expandable.
    tree.insert_child(1, 10, "grandchild".into()).unwrap();
    assert!(tree.is_expandable(1), "node 1 with a child is expandable");

    // Remove the grandchild → 1 is a leaf again → not expandable.
    tree.remove_subtree(10).unwrap();
    assert!(
        !tree.is_expandable(1),
        "node 1 is non-expandable again after its only child is removed"
    );
}

// ===========================================================================
// GAP 13 — child() usize::MAX & missing-node / empty-vec short-circuit.
// ===========================================================================

/// `child` returns None at three distinct branches that the one-past-end sweep
/// does not cover: a HUGE index (`usize::MAX`, the `Vec::get` overflow path), a
/// MISSING node (the `and_then` short-circuit when `children.get` is None), and
/// an EXISTING-but-EMPTY node (the `and_then` runs but `Vec::get(0)` is None).
#[test]
fn child_returns_none_at_huge_index_missing_node_and_empty_vec() {
    // root 0 with one child 1.
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "child".into()).unwrap();

    // BRANCH 1 — huge index on an EXISTING node: `Vec::get(usize::MAX)` is None,
    // and must not panic / wrap / overflow. A hand-rolled `index < len` check
    // that mishandled `usize::MAX` would differ from `Vec::get` here.
    assert_eq!(
        tree.child(0, usize::MAX),
        None,
        "child(existing, usize::MAX) is None (Vec::get huge-index path, no overflow)"
    );

    // BRANCH 2 — MISSING node: `children.get(&999)` is None, so `and_then`
    // short-circuits to None WITHOUT evaluating the inner `Vec::get`. This is
    // distinct from an in-range OOB on a present node.
    assert_eq!(
        tree.child(999, 0),
        None,
        "child(missing_node, 0) is None via the and_then short-circuit"
    );
    // The missing node is also None at a huge index (both short-circuits at once).
    assert_eq!(tree.child(999, usize::MAX), None);

    // BRANCH 3 — EXISTING but EMPTY children vec: node 1 is a real node with an
    // empty `children` entry, so `children.get(&1)` is Some(&[]) and the inner
    // `Vec::get(0)` is None — the `and_then` body RUNS but yields None (distinct
    // from the missing-node short-circuit above).
    assert_eq!(
        tree.child(1, 0),
        None,
        "child(existing_but_empty, 0) is None (and_then runs, Vec::get(0) is None)"
    );
    assert_eq!(
        tree.child(1, usize::MAX),
        None,
        "empty node, huge index is None too"
    );

    // SANITY — the in-range child still resolves, so the None results above are
    // genuine boundaries, not a `child` that always returns None.
    assert_eq!(
        tree.child(0, 0),
        Some(1),
        "the in-range child resolves to Some"
    );
    // One-past-the-end on the populated root is None (the existing-covered case,
    // re-asserted here so the boundary set is complete in one place).
    assert_eq!(tree.child(0, 1), None, "one-past-the-end is None");
}

use openapp_model::TreeNavigation as _;
