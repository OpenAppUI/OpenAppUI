//! W-31.1 — exhaustive child↔parent↔count cross-check over a real
//! `MapTreeModel<u64, String>` (card p5m-31 §4).
//!
//! **Band-aid-immune observable:** build a non-trivial multi-level tree, then —
//! walking **every reachable node N** from `root()` (BFS over `child_count` /
//! `child`) — assert for **every `i in 0..child_count(N)`** that
//! `child(N, i).is_some()` AND `parent(child(N, i).unwrap()) == Some(N)`. The
//! observable is the *set of real structural facts read back out of the maps* —
//! every parent/child/count triple mutually consistent. This is not a single
//! boolean: the sweep covers the entire reachable graph and fails on the first
//! inconsistent triple.
//!
//! **is_red = true (conceptual):** GREEN against the correct lock-step
//! `parent_index` back-index (DD-B); goes RED under the named wrong-fix — a
//! `parent()` implemented as a linear scan over `children` returning the first
//! container it finds, or a stale back-index not updated in lock-step with
//! `children` on mutation — either makes `parent(child(N, i)) == Some(N)` fail
//! for some reachable N.
//!
//! **Greening mechanism:** DD-B's `parent_index: HashMap<K, K>` is written in
//! lock-step with `children` inside every mutator; `parent(node)` reads it in
//! O(1); `child(N, i)` reads `children[N]`. Both maps written together ⇒ the
//! cross-check holds for every reachable triple.

use std::collections::HashSet;

use openapp_model::{MapTreeModel, TreeModel};

/// Build a non-trivial multi-level tree: a root with several children, each with
/// grandchildren, plus at least one node with zero children (a leaf).
///
/// Shape (keys are stable `u64`s):
/// ```text
/// 0 (root)
/// ├── 1
/// │   ├── 10
/// │   │   └── 100         (deepest leaf)
/// │   └── 11              (leaf)
/// ├── 2
/// │   ├── 20              (leaf)
/// │   ├── 21              (leaf)
/// │   └── 22              (leaf)
/// └── 3                   (leaf — a node with ZERO children)
/// ```
fn build_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    // Level 1.
    t.insert_child(0, 1, "n1".into()).unwrap();
    t.insert_child(0, 2, "n2".into()).unwrap();
    t.insert_child(0, 3, "n3-leaf".into()).unwrap(); // zero children
                                                     // Under 1.
    t.insert_child(1, 10, "n1.0".into()).unwrap();
    t.insert_child(1, 11, "n1.1-leaf".into()).unwrap();
    // Under 10.
    t.insert_child(10, 100, "n1.0.0-leaf".into()).unwrap();
    // Under 2.
    t.insert_child(2, 20, "n2.0-leaf".into()).unwrap();
    t.insert_child(2, 21, "n2.1-leaf".into()).unwrap();
    t.insert_child(2, 22, "n2.2-leaf".into()).unwrap();
    t
}

#[test]
fn every_reachable_child_parent_count_triple_is_consistent() {
    let tree = build_tree();

    // BFS over the WHOLE reachable graph from root(), using only the public
    // navigation surface (child_count / child / parent). A `visited` set guards
    // against revisiting (and would surface an accidental cycle as a hang we
    // bound below).
    let mut visited: HashSet<u64> = HashSet::new();
    let mut queue: Vec<u64> = vec![tree.root()];
    let mut reachable_count = 0usize;

    while let Some(n) = queue.pop() {
        if !visited.insert(n) {
            continue; // already swept this node
        }
        reachable_count += 1;

        let cc = tree.child_count(n);
        for i in 0..cc {
            // FACT 1: a child index strictly below child_count always resolves.
            let child = tree.child(n, i);
            assert!(
                child.is_some(),
                "child(N={n}, i={i}) is None despite i < child_count(N)={cc} \
                 — children vec / count out of sync"
            );
            let c = child.unwrap();

            // FACT 2: the back-index points the child straight back at N — O(1),
            // exact, NOT a linear scan that could land in the wrong container.
            assert_eq!(
                tree.parent(c),
                Some(n),
                "parent(child(N={n}, i={i})={c}) != Some(N) \
                 — parent back-index inconsistent with children"
            );

            queue.push(c);
        }

        // One-past-the-end is always None (boundary fact, not a panic/wrap).
        assert_eq!(
            tree.child(n, cc),
            None,
            "child(N={n}, child_count={cc}) (one past the end) must be None"
        );
    }

    // The tree we built has 10 nodes; the sweep must have reached all of them
    // (proves the graph is fully connected through the consistent maps, so the
    // cross-check above actually covered every node — not a vacuous pass).
    assert_eq!(
        reachable_count, 10,
        "the BFS must reach every node in the 10-node fixture tree"
    );

    // The single leaf with zero children is reachable and reports zero children
    // (the explicitly-required zero-child node).
    assert!(
        visited.contains(&3),
        "the zero-child leaf (3) must be reachable"
    );
    assert_eq!(tree.child_count(3), 0, "node 3 is a leaf");
    assert!(
        !tree.is_expandable(3),
        "a zero-child leaf is not expandable"
    );
}

#[test]
fn cross_check_still_holds_after_a_removal_rebalances_indices() {
    // The lock-step invariant must survive a structural mutation: after removing
    // an interior subtree, every surviving reachable triple is STILL consistent
    // (DD-F removes the whole descendant set, so no orphaned parent_index entry
    // dangles pointing at a removed node).
    let mut tree = build_tree();

    // Remove subtree rooted at 1 (its descendants 10, 11, 100 go with it).
    tree.remove_subtree(1).unwrap();

    // Re-sweep the whole surviving graph; every triple must still be consistent.
    let mut visited: HashSet<u64> = HashSet::new();
    let mut queue: Vec<u64> = vec![tree.root()];
    while let Some(n) = queue.pop() {
        if !visited.insert(n) {
            continue;
        }
        let cc = tree.child_count(n);
        for i in 0..cc {
            let c = tree
                .child(n, i)
                .unwrap_or_else(|| panic!("child(N={n}, i={i}) None despite i < {cc}"));
            assert_eq!(
                tree.parent(c),
                Some(n),
                "post-removal: parent(child(N={n}, i={i})={c}) != Some(N)"
            );
            queue.push(c);
        }
    }

    // The removed subtree's nodes are gone everywhere — no dangling back-index
    // entry survives (the precise band-aid DD-F closes).
    for gone in [1u64, 10, 11, 100] {
        assert_eq!(
            tree.parent(gone),
            None,
            "removed node {gone} has no back-index"
        );
        assert_eq!(
            tree.child_count(gone),
            0,
            "removed node {gone} has no children"
        );
        assert_eq!(tree.item(gone), None, "removed node {gone} has no item");
    }

    // Surviving structure: root now has children {2, 3}; 2 keeps its three kids.
    assert_eq!(tree.child_count(0), 2, "root lost child 1, keeps 2 and 3");
    assert_eq!(
        tree.child_count(2),
        3,
        "subtree 2 is untouched by removing 1"
    );
    assert_eq!(visited.len(), 6, "6 nodes survive: 0, 2, 20, 21, 22, 3");
}

use openapp_model::TreeNavigation as _;
