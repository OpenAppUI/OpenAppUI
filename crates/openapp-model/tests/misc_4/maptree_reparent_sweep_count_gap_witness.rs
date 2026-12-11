//! GAP WITNESS 1 (focused fixture) — the EXACT Stage-A proposed witness for the
//! `insert_child` re-parent path (`src/map_tree_model.rs:197-264`): re-parenting
//! an already-parented key under a freshly-added sibling must leave the key under
//! EXACTLY ONE parent, with the back-index agreeing.
//!
//! While `tests/maptree_insert_child_reparent_and_phantom_parent.rs` covers the
//! re-parent detach broadly, this pins the audit's precise scenario and its
//! sweep-COUNT oracle: build root 0 with child 1 (`children[0] = [1]`), add a
//! sibling 5 under 0, then `insert_child(5, 1, moved)`. A buffer-captured listener
//! records the emitted `Inserted { parent: 5, .. }` (and the preceding `Removed`
//! at the old parent); then a sweep of the children of 0 and 5 (via the public
//! `child()` / `child_count()`) asserts key 1 appears under EXACTLY ONE parent
//! (physical occurrence count == 1) AND `parent(1)` agrees with whichever vec
//! lists it. An oracle over real stored state + the captured change buffer —
//! never a bool.
//!
//! Kills (per the gap-map):
//! - the absence of the detach-key-from-old-parent fix (the old shipped behavior
//!   survives as a mutant — key left under TWO parents): the occurrence-count
//!   oracle reads 2, failing the `== 1` assertion.
//! - `entry(key).or_default() -> insert(key, vec![])` (would wipe an existing
//!   node's children on re-insert): the moved key's own child survives here.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{MapTreeModel, Subscription, TreeChange, TreeModel};

#[derive(Debug, PartialEq, Clone)]
enum Observed {
    Inserted {
        parent: u64,
        start: usize,
        len: usize,
    },
    Removed {
        parent: u64,
        start: usize,
        len: usize,
    },
    Other,
}

fn capture(tree: &MapTreeModel<u64, String>) -> (Rc<RefCell<Vec<Observed>>>, Subscription) {
    let buf: Rc<RefCell<Vec<Observed>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = buf.clone();
    let sub = tree.subscribe(move |c: &TreeChange| {
        let obs = match c {
            TreeChange::Inserted { parent, start, len } => Observed::Inserted {
                parent: parent.downcast_ref::<u64>().copied().expect("u64 parent"),
                start: *start,
                len: *len,
            },
            TreeChange::Removed { parent, start, len } => Observed::Removed {
                parent: parent.downcast_ref::<u64>().copied().expect("u64 parent"),
                start: *start,
                len: *len,
            },
            _ => Observed::Other,
        };
        sink.borrow_mut().push(obs);
    });
    (buf, sub)
}

/// Count how many of the candidate parents' child-vecs physically list `key`
/// (via the public `child()` surface). A correct re-parent leaves this at 1.
fn occurrence_count(tree: &MapTreeModel<u64, String>, key: u64, candidates: &[u64]) -> usize {
    let mut n = 0;
    for &p in candidates {
        for i in 0..tree.child_count(p) {
            if tree.child(p, i) == Some(key) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn reparent_under_a_new_sibling_leaves_key_under_exactly_one_parent() {
    // Build root 0 with child 1 (children[0] = [1]); 1 has its own child 100.
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "one".into()).unwrap();
    tree.insert_child(1, 100, "one.child".into()).unwrap();
    // Add a sibling 5 under 0 (children[0] = [1, 5]).
    tree.insert_child(0, 5, "five".into()).unwrap();

    // Pre-state: 1 is under 0 exactly once.
    assert_eq!(
        occurrence_count(&tree, 1, &[0, 5]),
        1,
        "1 starts under exactly one parent"
    );
    assert_eq!(tree.parent(1), Some(0), "1's back-edge points at 0");

    let (buf, _sub) = capture(&tree);

    // === Re-parent 1 (currently under 0) under its new sibling 5. ===
    tree.insert_child(5, 1, "moved".into()).unwrap();

    // OBSERVABLE 1 — the sweep-count oracle: key 1 appears under EXACTLY ONE of
    // {0, 5}. The old (un-fixed) behavior leaves 1 in BOTH children[0] and
    // children[5] → count 2 → fails. The fix detaches from 0 → count 1.
    assert_eq!(
        occurrence_count(&tree, 1, &[0, 5]),
        1,
        "after the re-parent, key 1 must appear in EXACTLY one parent's child vec"
    );

    // OBSERVABLE 2 — the back-index agrees with whichever vec lists 1: it is 5,
    // and 1 is physically present under 5 (not under 0).
    assert_eq!(
        tree.parent(1),
        Some(5),
        "1's back-edge now names the new parent 5"
    );
    assert_eq!(occurrence_count(&tree, 1, &[5]), 1, "1 is listed under 5");
    assert_eq!(
        occurrence_count(&tree, 1, &[0]),
        0,
        "1 is no longer listed under 0"
    );

    // OBSERVABLE 3 — the emitted change buffer: Removed at old parent 0 (index 0,
    // where 1 sat) then Inserted at new parent 5 (index 0, 5's first child).
    assert_eq!(
        *buf.borrow(),
        vec![
            Observed::Removed {
                parent: 0,
                start: 0,
                len: 1
            },
            Observed::Inserted {
                parent: 5,
                start: 0,
                len: 1
            },
        ],
        "the re-parent emits Removed@0 then Inserted@5"
    );

    // OBSERVABLE 4 — the moved key's OWN subtree survived (its child 100 was not
    // wiped by an `insert(key, vec![])` mutant on re-insert).
    assert_eq!(
        tree.child_count(1),
        1,
        "1 keeps its own child after the move"
    );
    assert_eq!(
        tree.child(1, 0),
        Some(100),
        "1's child 100 travelled with it"
    );
    assert_eq!(tree.parent(100), Some(1), "100's back-edge still names 1");

    // OBSERVABLE 5 — post-structure: root 0 now lists only [5]; 5 lists [1].
    assert_eq!(tree.child_count(0), 1, "root now has only the sibling 5");
    assert_eq!(tree.child(0, 0), Some(5));
    assert_eq!(tree.child_count(5), 1, "5 now parents the moved 1");
    assert_eq!(tree.child(5, 0), Some(1));
}

use openapp_model::TreeNavigation as _;
