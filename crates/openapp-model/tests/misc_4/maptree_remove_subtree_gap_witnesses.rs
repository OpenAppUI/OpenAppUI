//! GAP WITNESSES for `MapTreeModel::remove_subtree` (`src/map_tree_model.rs:287`)
//! — the three remove-side holes the Stage-A audit pinned that the existing
//! `maptree_*` / `cross_check_*` tests never exercise:
//!
//! - **GAP 3 — middle-child index + sibling re-index.** Existing tests only
//!   remove an index-0 child. Removing a MIDDLE child (not first, not last) must
//!   emit `Removed { start }` equal to the EXACT pre-removal position, and the
//!   surviving later siblings must shift down by one. Kills
//!   `siblings.remove(pos) -> remove(0)`, `position(...) -> Some(0)`, and any
//!   off-by-one on `start` (`pos+1` / `pos-1`).
//!
//! - **GAP 4 — re-removing an already-removed node.** Existing no-op tests cover
//!   only a never-inserted key (`999`) and the root. Removing `x` TWICE must hit
//!   the `None => return` arm (line 299-302) on the second call — distinct from
//!   the never-existed path — emitting NOTHING the second time. Kills mutating
//!   the `None => return` arm so a stale-key removal re-emits or falls through to
//!   the `.expect(...)` panic on the absent node.
//!
//! - **GAP 5 — deep multi-branch descendant DFS.** `cross_check_still_holds`
//!   removes only a single-ish chain `{10, 11, 100}`. The DFS stack-gather
//!   (`src/map_tree_model.rs:306-313`) over a WIDE, multi-branch subtree must
//!   purge EVERY descendant from all three maps. A `stack.extend` that processed
//!   only the first child would orphan the other branches. Kills
//!   `stack.extend(kids.iter().copied()) -> push(kids[0])` (orphans later
//!   branches) and `to_remove.push(n) -> no-op` (leaves the popped node's own
//!   entries).
//!
//! **Band-aid-immune observables (never a bare bool/return):**
//! - GAP 3: the captured `Removed` PAYLOAD (parent + `start` + `len` recovered
//!   through `downcast_ref::<u64>()`) PLUS the post-removal child-vec read back
//!   through `child()`/`child_count()`.
//! - GAP 4: an emission-COUNT spy (`Rc<Cell<usize>>`) — the second removal must
//!   leave the count exactly where the first left it.
//! - GAP 5: a stored-state oracle over the WHOLE removed set — `item`/`parent`/
//!   `child_count` for every descendant, plus a sweep of every surviving
//!   child-vec proving no removed key dangles in any of them.

use openapp_model::ModelChannels;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use openapp_model::{MapTreeModel, RemoveSubtreeError, Subscription, TreeChange, TreeModel};

/// A 1-field-per-variant copy of the change facts a listener observes, so the
/// assertions read the REAL emitted payloads (parent/node key recovered through
/// `downcast_ref`), never a bool or a return value.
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
    Updated {
        node: u64,
    },
    Other,
}

/// Subscribe a real `FnMut` listener recording every change into a shared buffer.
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
            TreeChange::Updated { node } => Observed::Updated {
                node: node.downcast_ref::<u64>().copied().expect("u64 node"),
            },
            _ => Observed::Other,
        };
        sink.borrow_mut().push(obs);
    });
    (buf, sub)
}

// ===========================================================================
// GAP 3 — middle-child removal: exact start index + sibling re-index.
// ===========================================================================

/// Removing a MIDDLE child emits `Removed { start = the middle index }` (NOT 0),
/// and the trailing siblings shift down by one. The observable is the captured
/// `Removed` payload + the read-back child vec.
#[test]
fn remove_middle_child_emits_exact_index_and_reindexes_trailing_siblings() {
    // root 0 with children [10, 20, 30]; 20 sits at index 1 (the MIDDLE).
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 10, "c0".into()).unwrap();
    tree.insert_child(0, 20, "c1-middle".into()).unwrap();
    tree.insert_child(0, 30, "c2".into()).unwrap();
    assert_eq!(
        tree.child(0, 1),
        Some(20),
        "20 is the middle child at index 1"
    );

    let (buf, _sub) = capture(&tree);

    // === Remove the MIDDLE child (index 1). ===
    tree.remove_subtree(20).unwrap();

    // OBSERVABLE 1 — the captured Removed names parent 0 at the EXACT pre-removal
    // index 1 (not 0). A `remove(0)` / `Some(0)` mutant emits start:0 here.
    assert_eq!(
        *buf.borrow(),
        vec![Observed::Removed {
            parent: 0,
            start: 1,
            len: 1
        }],
        "removing the middle child must emit Removed at its exact index (1), not 0"
    );

    // OBSERVABLE 2 — the surviving siblings shift down: [10, 30], with 30 now at
    // index 1 (it slid down from index 2). A `remove(0)` mutant would have
    // removed 10 instead, leaving [20, 30].
    assert_eq!(tree.child_count(0), 2, "two children survive");
    assert_eq!(tree.child(0, 0), Some(10), "10 stays at index 0");
    assert_eq!(tree.child(0, 1), Some(30), "30 slid down to index 1");
    assert_eq!(tree.child(0, 2), None, "no third child remains");

    // OBSERVABLE 3 — 20 is gone everywhere; 10 and 30 keep their back-edges.
    assert_eq!(tree.item(20), None, "20 is removed");
    assert_eq!(tree.parent(20), None, "20 has no back-index");
    assert_eq!(tree.parent(10), Some(0), "10 still points at root");
    assert_eq!(tree.parent(30), Some(0), "30 still points at root");
}

/// Removing the LAST child (the highest index) also emits its exact index and
/// leaves the earlier siblings untouched. Pairs with the middle case so an
/// `off-by-one` on `start` is caught at a second, different index.
#[test]
fn remove_last_child_emits_its_high_index_and_keeps_earlier_siblings() {
    // children [10, 20, 30]; remove the LAST (index 2).
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 10, "c0".into()).unwrap();
    tree.insert_child(0, 20, "c1".into()).unwrap();
    tree.insert_child(0, 30, "c2-last".into()).unwrap();

    let (buf, _sub) = capture(&tree);
    tree.remove_subtree(30).unwrap();

    assert_eq!(
        *buf.borrow(),
        vec![Observed::Removed {
            parent: 0,
            start: 2,
            len: 1
        }],
        "removing the last child must emit Removed at index 2"
    );
    assert_eq!(tree.child_count(0), 2);
    assert_eq!(tree.child(0, 0), Some(10), "10 untouched at index 0");
    assert_eq!(tree.child(0, 1), Some(20), "20 untouched at index 1");
    assert_eq!(tree.child(0, 2), None, "the removed last child is gone");
}

// ===========================================================================
// GAP 4 — re-removing an already-removed node (the None => return arm).
// ===========================================================================

/// Removing the same key TWICE: the second call has no `parent_index` entry, so
/// it must hit `None => return` and emit NOTHING. The observable is an emission
/// COUNT spy — the second removal leaves the count exactly where the first did.
#[test]
fn re_removing_an_already_removed_node_is_a_silent_noop() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "child".into()).unwrap();

    // Emission-count spy across ALL changes.
    let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let c = count.clone();
    let _sub = tree.subscribe(move |_| c.set(c.get() + 1));

    // First removal — 1 detaches from root; the spy ticks to exactly 1.
    tree.remove_subtree(1).unwrap();
    assert_eq!(count.get(), 1, "the first removal emits exactly one change");
    assert_eq!(tree.item(1), None, "1 is removed after the first call");

    // Second removal of the SAME (now stale) key — `parent_index.get(&1)` is
    // None, so the call returns at the `None => return` arm WITHOUT touching the
    // `position(...).expect(...)` panic path and WITHOUT emitting.
    assert_eq!(
        tree.remove_subtree(1),
        Err(RemoveSubtreeError::UnknownNode),
        "re-removing an already-removed key reports UnknownNode"
    );
    assert_eq!(
        count.get(),
        1,
        "re-removing the already-removed key emits NOTHING (count unchanged)"
    );

    // The tree is just the root; root has no children.
    assert_eq!(
        tree.child_count(0),
        0,
        "root has no children after the removal"
    );
}

/// A stronger re-removal: remove an INTERIOR node (with descendants), then
/// re-remove the same interior key AND one of its now-gone descendants — both
/// second-time calls are silent no-ops via the `None => return` arm.
#[test]
fn re_removing_an_interior_node_and_its_gone_descendant_are_both_silent() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "a".into()).unwrap();
    tree.insert_child(1, 10, "a.0".into()).unwrap();
    tree.insert_child(10, 100, "a.0.0".into()).unwrap();

    let count: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let c = count.clone();
    let _sub = tree.subscribe(move |_| c.set(c.get() + 1));

    tree.remove_subtree(1).unwrap(); // removes {1, 10, 100}; emits one Removed
    assert_eq!(
        count.get(),
        1,
        "the interior removal emits exactly one change"
    );

    // Re-remove the interior node and a removed descendant — both stale keys.
    assert_eq!(tree.remove_subtree(1), Err(RemoveSubtreeError::UnknownNode));
    assert_eq!(
        tree.remove_subtree(100),
        Err(RemoveSubtreeError::UnknownNode)
    );
    assert_eq!(
        tree.remove_subtree(10),
        Err(RemoveSubtreeError::UnknownNode)
    );
    assert_eq!(
        count.get(),
        1,
        "re-removing the interior node and its gone descendants emit nothing"
    );
}

// ===========================================================================
// GAP 5 — deep multi-branch descendant DFS purges the WHOLE subtree.
// ===========================================================================

/// Sweep every surviving child-vec reachable from `root()` and return the set of
/// every key found IN some child-vec (i.e. every parented key still listed).
fn all_listed_children(tree: &MapTreeModel<u64, String>) -> HashSet<u64> {
    let mut listed: HashSet<u64> = HashSet::new();
    let mut visited: HashSet<u64> = HashSet::new();
    let mut queue: Vec<u64> = vec![tree.root()];
    while let Some(n) = queue.pop() {
        if !visited.insert(n) {
            continue;
        }
        let cc = tree.child_count(n);
        for i in 0..cc {
            let child = tree.child(n, i).expect("in-range child resolves");
            listed.insert(child);
            queue.push(child);
        }
    }
    listed
}

/// Removing a WIDE, multi-branch subtree must purge EVERY descendant across all
/// three maps — not just the first branch. The observable is a stored-state
/// oracle over the whole removed set plus a sweep proving no removed key dangles
/// in any surviving child-vec.
#[test]
fn remove_wide_multi_branch_subtree_purges_every_descendant() {
    // 0 (root)
    // ├── X (the subtree to remove)
    // │   ├── A
    // │   │   ├── A1
    // │   │   └── A2
    // │   ├── B
    // │   │   └── B1
    // │   └── C            (a leaf branch — must NOT be orphaned)
    // └── KEEP             (an unrelated sibling that must survive untouched)
    //     └── KEEP_CHILD
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "X".into()).unwrap(); // X = 1
    tree.insert_child(0, 9, "KEEP".into()).unwrap(); // KEEP = 9
    tree.insert_child(9, 90, "KEEP_CHILD".into()).unwrap();
    // X's three branches A, B, C.
    tree.insert_child(1, 10, "A".into()).unwrap(); // A = 10
    tree.insert_child(1, 20, "B".into()).unwrap(); // B = 20
    tree.insert_child(1, 30, "C".into()).unwrap(); // C = 30 (leaf branch)
                                                   // A's two grandchildren.
    tree.insert_child(10, 11, "A1".into()).unwrap(); // A1 = 11
    tree.insert_child(10, 12, "A2".into()).unwrap(); // A2 = 12
                                                     // B's one grandchild.
    tree.insert_child(20, 21, "B1".into()).unwrap(); // B1 = 21

    let (buf, _sub) = capture(&tree);

    // === Remove the wide subtree X. ===
    tree.remove_subtree(1).unwrap();

    // OBSERVABLE 1 — emission: exactly one Removed naming root 0 at index 0
    // (X was root's first child). The removal of X's interior is silent.
    assert_eq!(
        *buf.borrow(),
        vec![Observed::Removed {
            parent: 0,
            start: 0,
            len: 1
        }],
        "the subtree removal emits exactly one Removed naming root at X's index (0)"
    );

    // OBSERVABLE 2 — EVERY descendant of X (across all three branches and both
    // depths) is purged from all three maps. A `push(kids[0])` mutant would
    // orphan B, C, A2, B1.
    let removed_set = [1u64, 10, 20, 30, 11, 12, 21];
    for gone in removed_set {
        assert_eq!(tree.item(gone), None, "item({gone}) purged");
        assert_eq!(tree.parent(gone), None, "parent({gone}) purged");
        assert_eq!(
            tree.child_count(gone),
            0,
            "child_count({gone}) purged to zero"
        );
    }

    // OBSERVABLE 3 — no removed key dangles in ANY surviving child-vec.
    let listed = all_listed_children(&tree);
    for gone in removed_set {
        assert!(
            !listed.contains(&gone),
            "removed key {gone} must not appear in any surviving child-vec"
        );
    }

    // OBSERVABLE 4 — the unrelated KEEP arm is byte-for-byte untouched, and root
    // now has only KEEP as its single child.
    assert_eq!(tree.child_count(0), 1, "root keeps only the KEEP arm");
    assert_eq!(
        tree.child(0, 0),
        Some(9),
        "KEEP is root's only surviving child"
    );
    assert_eq!(tree.parent(9), Some(0), "KEEP still points at root");
    assert_eq!(tree.child(9, 0), Some(90), "KEEP_CHILD intact under KEEP");
    assert_eq!(tree.parent(90), Some(9), "KEEP_CHILD back-edge intact");
    assert_eq!(
        listed,
        HashSet::from([9, 90]),
        "exactly KEEP and KEEP_CHILD remain listed after the wide removal"
    );
}

/// A second wide-removal shape where the removed root is itself a MIDDLE child,
/// combining GAP 3 (middle index) with GAP 5 (deep purge): the emitted index is
/// exact AND every descendant of every branch is gone.
#[test]
fn remove_wide_subtree_rooted_at_a_middle_child_combines_index_and_deep_purge() {
    // root 0 children [A_arm=1, MID=2, Z_arm=3]; remove MID (index 1), which has
    // a wide subtree.
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "A_arm".into()).unwrap();
    tree.insert_child(0, 2, "MID".into()).unwrap();
    tree.insert_child(0, 3, "Z_arm".into()).unwrap();
    // MID's wide subtree.
    tree.insert_child(2, 20, "m0".into()).unwrap();
    tree.insert_child(2, 21, "m1".into()).unwrap();
    tree.insert_child(20, 200, "m0.0".into()).unwrap();
    tree.insert_child(21, 210, "m1.0".into()).unwrap();
    tree.insert_child(21, 211, "m1.1".into()).unwrap();

    let (buf, _sub) = capture(&tree);
    tree.remove_subtree(2).unwrap();

    // Exact middle index (1) emitted once.
    assert_eq!(
        *buf.borrow(),
        vec![Observed::Removed {
            parent: 0,
            start: 1,
            len: 1
        }],
        "removing the middle subtree emits Removed at index 1"
    );

    // Whole MID subtree purged.
    for gone in [2u64, 20, 21, 200, 210, 211] {
        assert_eq!(tree.item(gone), None, "item({gone}) purged");
        assert_eq!(tree.parent(gone), None, "parent({gone}) purged");
    }

    // The two surviving arms slid: root is now [A_arm=1, Z_arm=3].
    assert_eq!(tree.child_count(0), 2);
    assert_eq!(tree.child(0, 0), Some(1), "A_arm stays at index 0");
    assert_eq!(tree.child(0, 1), Some(3), "Z_arm slid down to index 1");
    assert_eq!(
        all_listed_children(&tree),
        HashSet::from([1, 3]),
        "only the two surviving arms remain listed"
    );
}

use openapp_model::TreeNavigation as _;
