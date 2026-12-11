//! BUG-FIX witnesses for `MapTreeModel::insert_child` — two real defects in the
//! re-parent and phantom-parent paths (card `mtb/bf-maptree`).
//!
//! `insert_child` updates `children` / `parent_index` / `items` and emits the
//! documented [`TreeChange`]. The W-31.1 contract (see
//! `tests/maptree_child_parent_count_consistency.rs`) is the **all-pairs
//! invariant**: for EVERY reachable node `N` and EVERY `i in 0..child_count(N)`,
//! `parent(child(N, i)) == Some(N)`, and conversely every node that has a parent
//! appears exactly once in that parent's child vec. Two `insert_child` inputs
//! break it on today's code:
//!
//! ## DEFECT 1 — re-parent corruption
//!
//! `insert_child(parentB, key, …)` on a `key` that is **already parented** under
//! `parentA` overwrites `parent_index[key] = parentB` and pushes `key` onto
//! `children[parentB]`, but **leaves `key` in `children[parentA]`**. Now `key`
//! is in *two* child vecs while `parent(key) == Some(parentB)`. The all-pairs
//! sweep finds `key` under `parentA` with `parent(key) != Some(parentA)` — the
//! child↔parent↔count invariant is corrupt. The **owner-approved fix** is to
//! support re-parenting *correctly*: detach `key` from its OLD parent's child
//! vec before attaching it to the new parent (and emit the documented `Removed`
//! at the old parent + `Inserted` at the new parent so views can track the
//! move).
//!
//! ## DEFECT 2 — phantom parent
//!
//! `insert_child(ghost, key, …)` where `ghost` has **no `items` entry** (it was
//! never a real node) silently `or_default()`s a fresh `children[ghost]` vec,
//! fabricating a phantom parent that has children but no item and no
//! parent-back-edge. The **owner-approved fix** is to make this a **documented
//! no-op/rejection** — inserting under a non-existent parent never fabricates a
//! node and emits nothing.
//!
//! **Band-aid-immune observables (never a bare bool/return):**
//! - DEFECT 1 RED witness: a captured **all-pairs invariant sweep** over the
//!   whole reachable graph (the exact W-31.1 cross-check) PLUS a count of how
//!   many child vecs each key physically appears in — fails the instant a key is
//!   double-parented. Re-parent observability is a **captured `TreeChange`
//!   buffer** (`Removed` at old parent then `Inserted` at new parent), recovered
//!   through `downcast_ref::<u64>()`.
//! - DEFECT 2 RED witness: the **actual stored state** read back through the
//!   public surface — `item(ghost)`, `parent(grandchild)`, `child_count(ghost)`
//!   — plus a captured-change buffer proving silence. A fabricated phantom
//!   surfaces as `child_count(ghost) != 0` while `item(ghost) == None`.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use openapp_model::{InsertChildError, MapTreeModel, TreeChange, TreeModel};

/// A 1-field-per-variant copy of the change facts a listener observes, so the
/// assertions read REAL emitted payloads (parent/node key recovered through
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

/// Subscribe a real `FnMut` listener that records every change into a shared
/// buffer, returning the buffer handle and the held subscription.
fn capture(
    tree: &MapTreeModel<u64, String>,
) -> (Rc<RefCell<Vec<Observed>>>, openapp_model::Subscription) {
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

/// The all-pairs structural facts read back out of the maps, as a single sweep
/// over the whole reachable graph from `root()`. Returns the set of reachable
/// nodes. Panics on the FIRST inconsistent triple (the W-31.1 cross-check), so
/// it is the captured-invariant observable, not a bare bool.
///
/// This walks ONLY the public navigation surface (`root`/`child_count`/`child`/
/// `parent`), exactly like `tests/maptree_child_parent_count_consistency.rs`.
fn assert_all_pairs_invariant(tree: &MapTreeModel<u64, String>) -> HashSet<u64> {
    let mut visited: HashSet<u64> = HashSet::new();
    let mut queue: Vec<u64> = vec![tree.root()];
    // Count how many DISTINCT parents each key is found under during the sweep.
    // A correct tree visits each non-root node under exactly one parent; a
    // double-parented key (DEFECT 1) is reached under two parents.
    let mut parents_seen_for: HashMap<u64, HashSet<u64>> = HashMap::new();

    while let Some(n) = queue.pop() {
        if !visited.insert(n) {
            continue;
        }
        let cc = tree.child_count(n);
        for i in 0..cc {
            let child = tree
                .child(n, i)
                .unwrap_or_else(|| panic!("child(N={n}, i={i}) None despite i < child_count={cc}"));
            // FACT: the back-index points the child straight back at N.
            assert_eq!(
                tree.parent(child),
                Some(n),
                "all-pairs invariant: parent(child(N={n}, i={i})={child}) != Some(N) \
                 — child appears under N but its parent back-edge points elsewhere"
            );
            parents_seen_for.entry(child).or_default().insert(n);
            // Re-queue even if already visited so a child reachable under TWO
            // parents records both (without re-sweeping its subtree).
            if !visited.contains(&child) {
                queue.push(child);
            }
        }
        assert_eq!(
            tree.child(n, cc),
            None,
            "child(N={n}, child_count={cc}) (one past the end) must be None"
        );
    }

    // No node may be reachable under more than one parent (no double-parenting).
    for (key, parents) in &parents_seen_for {
        assert_eq!(
            parents.len(),
            1,
            "node {key} is reachable under {} distinct parents {:?} — it is \
             double-parented (left in an old parent's child vec on re-parent)",
            parents.len(),
            parents
        );
    }

    visited
}

// ===========================================================================
// DEFECT 1 — re-parent corruption (and the owner-approved correct re-parent).
// ===========================================================================

/// RED-then-GREEN witness: re-parenting an already-parented key must preserve
/// the all-pairs invariant (key removed from its OLD parent), NOT leave it
/// double-parented.
///
/// Today's code overwrites `parent_index[key]` and pushes onto the new parent's
/// child vec but never removes `key` from the old parent's vec — so the
/// all-pairs sweep finds `key` under BOTH parents. This test is RED on today's
/// code (the sweep panics on the double-parented key) and GREEN after the fix.
#[test]
fn reparent_an_already_parented_key_preserves_all_pairs_invariant() {
    // 0 (root)
    // ├── 1 (parentA)
    // │   └── 10 (the moved key)
    // │        └── 100 (10's own child — must travel WITH 10)
    // └── 2 (parentB)
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "A".into()).unwrap();
    tree.insert_child(0, 2, "B".into()).unwrap();
    tree.insert_child(1, 10, "moved".into()).unwrap();
    tree.insert_child(10, 100, "grandchild".into()).unwrap();

    // Sanity: invariant holds before the re-parent.
    assert_all_pairs_invariant(&tree);
    assert_eq!(tree.parent(10), Some(1), "10 starts under parentA (1)");
    assert_eq!(tree.child_count(1), 1, "parentA has exactly 10");
    assert_eq!(tree.child_count(2), 0, "parentB is empty");

    // === Re-parent: insert key 10 (already under 1) under 2. ===
    tree.insert_child(2, 10, "moved".into()).unwrap();

    // OBSERVABLE 1: the all-pairs invariant must STILL hold — no key is
    // double-parented. On today's code 10 is in both children[1] and
    // children[2], so this sweep panics → RED.
    let reachable = assert_all_pairs_invariant(&tree);

    // OBSERVABLE 2: actual stored state — 10 now lives ONLY under parentB.
    assert_eq!(
        tree.parent(10),
        Some(2),
        "10's parent back-edge is now parentB (2)"
    );
    assert_eq!(tree.child_count(1), 0, "parentA (1) no longer lists 10");
    assert_eq!(tree.child(1, 0), None, "parentA has no child at index 0");
    assert_eq!(tree.child_count(2), 1, "parentB (2) now lists 10");
    assert_eq!(tree.child(2, 0), Some(10), "10 is parentB's only child");

    // OBSERVABLE 3: 10's own subtree travelled with it — its grandchild 100 is
    // intact and still resolves up to 10 (then up to the NEW parent 2).
    assert_eq!(tree.child(10, 0), Some(100), "10 keeps its child 100");
    assert_eq!(tree.parent(100), Some(10), "100's parent is still 10");
    assert_eq!(tree.child_count(10), 1, "10 keeps exactly its one child");
    assert!(
        reachable.contains(&100),
        "100 is reachable through the moved subtree"
    );

    // OBSERVABLE 4: every node reachable exactly once; the graph is {0,1,2,10,100}.
    assert_eq!(
        reachable.len(),
        5,
        "exactly five nodes are reachable after the move"
    );
}

/// RED-then-GREEN witness: the correct re-parent emits the documented
/// structural changes — a `Removed` at the OLD parent followed by an `Inserted`
/// at the NEW parent — recovered from a captured `TreeChange` buffer.
///
/// Today's code emits only a single `Inserted` (no `Removed` at the old
/// parent), so this captured-change assertion fails → RED. After the fix it
/// emits both, in order.
#[test]
fn reparent_emits_removed_at_old_parent_then_inserted_at_new_parent() {
    // 0 (root)
    // ├── 1 (parentA): children [5, 10, 7]  (10 sits at index 1)
    // └── 2 (parentB): children [9]          (10 will land at index 1)
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "A".into()).unwrap();
    tree.insert_child(0, 2, "B".into()).unwrap();
    tree.insert_child(1, 5, "a0".into()).unwrap();
    tree.insert_child(1, 10, "moved".into()).unwrap(); // index 1 under parentA
    tree.insert_child(1, 7, "a2".into()).unwrap();
    tree.insert_child(2, 9, "b0".into()).unwrap();

    assert_eq!(tree.child(1, 1), Some(10), "10 is at index 1 under parentA");

    // Subscribe AFTER the build so only the re-parent's changes are captured.
    let (buf, _sub) = capture(&tree);

    // === Re-parent 10 from parentA (1) to parentB (2). ===
    tree.insert_child(2, 10, "moved".into()).unwrap();

    // OBSERVABLE: the captured change buffer is EXACTLY [Removed@1 idx1, Inserted@2 idx1].
    // - Removed names the OLD parent 1 at the index 10 occupied there (1).
    // - Inserted names the NEW parent 2 at the index 10 lands (1 — after 9).
    let observed = buf.borrow().clone();
    assert_eq!(
        observed,
        vec![
            Observed::Removed {
                parent: 1,
                start: 1,
                len: 1
            },
            Observed::Inserted {
                parent: 2,
                start: 1,
                len: 1
            },
        ],
        "re-parent must emit Removed at old parent (1@idx1) THEN Inserted at new parent (2@idx1)"
    );

    // And the structural detach actually happened at the old parent: parentA now
    // holds [5, 7] (10 gone, 7 slid down to index 1).
    assert_eq!(tree.child_count(1), 2, "parentA dropped to two children");
    assert_eq!(tree.child(1, 0), Some(5));
    assert_eq!(tree.child(1, 1), Some(7), "7 slid down after 10 left");
    assert_eq!(tree.child(2, 0), Some(9));
    assert_eq!(
        tree.child(2, 1),
        Some(10),
        "10 appended after 9 under parentB"
    );
}

/// RED-then-GREEN witness: re-parenting must leave the surviving tree fully
/// invariant-consistent under the full W-31.1 sweep even when the moved node is
/// an INTERIOR node with a multi-level subtree, and the old/new parents are at
/// different depths.
#[test]
fn reparent_interior_subtree_keeps_whole_graph_consistent() {
    // 0
    // ├── 1
    // │   └── 11
    // │        ├── 110
    // │        └── 111
    // │             └── 1110
    // └── 2
    //     └── 22
    // Move 11 (with 110, 111, 1110) from under 1 to under 22.
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "1".into()).unwrap();
    tree.insert_child(0, 2, "2".into()).unwrap();
    tree.insert_child(1, 11, "11".into()).unwrap();
    tree.insert_child(11, 110, "110".into()).unwrap();
    tree.insert_child(11, 111, "111".into()).unwrap();
    tree.insert_child(111, 1110, "1110".into()).unwrap();
    tree.insert_child(2, 22, "22".into()).unwrap();

    assert_all_pairs_invariant(&tree);

    tree.insert_child(22, 11, "11".into()).unwrap();

    let reachable = assert_all_pairs_invariant(&tree);

    // The whole moved subtree is intact and re-rooted under 22.
    assert_eq!(tree.parent(11), Some(22), "11 re-parented onto 22");
    assert_eq!(tree.child_count(1), 0, "old parent 1 emptied");
    assert_eq!(tree.child(22, 0), Some(11), "11 is 22's child");
    assert_eq!(tree.child_count(11), 2, "11 keeps both 110 and 111");
    assert_eq!(tree.parent(110), Some(11));
    assert_eq!(tree.parent(111), Some(11));
    assert_eq!(tree.parent(1110), Some(111), "deep edge 111->1110 intact");
    assert_eq!(
        reachable,
        HashSet::from([0, 1, 2, 22, 11, 110, 111, 1110]),
        "exactly the eight nodes are reachable, each under one parent"
    );
}

// ===========================================================================
// DEFECT 2 — phantom parent.
// ===========================================================================

/// RED-then-GREEN witness: inserting under a parent that has NO item entry is a
/// documented no-op — it never fabricates a phantom parent, and emits nothing.
///
/// Today's code `or_default()`s `children[ghost]`, pushes `key`, and sets
/// `parent_index[key] = ghost` + `items[key] = value` — fabricating a `ghost`
/// node that has a child and an addressable grandchild but NO item of its own,
/// and emits an `Inserted` naming the phantom. This test reads the actual stored
/// state back through the public surface and asserts NONE of that happened →
/// RED today, GREEN after the guard.
#[test]
fn insert_under_nonexistent_parent_is_a_silent_noop() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "real".into()).unwrap();

    let (buf, _sub) = capture(&tree);

    // `999` is a ghost: it was never inserted, so it has no item entry.
    let ghost: u64 = 999;
    assert_eq!(tree.item(ghost), None, "precondition: ghost has no item");
    assert_eq!(
        tree.child_count(ghost),
        0,
        "precondition: ghost has no children"
    );

    // === Insert a child under the ghost. Owner-approved: this is rejected. ===
    assert_eq!(
        tree.insert_child(ghost, 1000, "phantom-child".into()),
        Err(InsertChildError::UnknownParent),
        "inserting under a non-existent parent reports UnknownParent"
    );

    // OBSERVABLE 1 — actual stored state: nothing was fabricated.
    assert_eq!(
        tree.item(ghost),
        None,
        "ghost still has no item — not fabricated"
    );
    assert_eq!(
        tree.child_count(ghost),
        0,
        "ghost has no children — no phantom child vec fabricated"
    );
    assert_eq!(tree.child(ghost, 0), None, "ghost has no child at index 0");

    // OBSERVABLE 2 — the would-be child was NOT created either: it has no item
    // and no parent back-edge, so it is unaddressable (a typo'd parent cannot
    // smuggle a parentless node into the tree).
    assert_eq!(tree.item(1000), None, "the rejected child has no item");
    assert_eq!(
        tree.parent(1000),
        None,
        "the rejected child has no parent back-edge"
    );
    assert_eq!(
        tree.child_count(1000),
        0,
        "the rejected child has no children entry"
    );

    // OBSERVABLE 3 — silence: the captured-change buffer is empty.
    assert!(
        buf.borrow().is_empty(),
        "inserting under a non-existent parent emits nothing; got {:?}",
        buf.borrow()
    );

    // OBSERVABLE 4 — the real tree is untouched and still all-pairs consistent.
    let reachable = assert_all_pairs_invariant(&tree);
    assert_eq!(
        reachable,
        HashSet::from([0, 1]),
        "only the real nodes 0 and 1 exist"
    );
}

/// RED-then-GREEN witness: a node that was REMOVED is also a ghost — re-inserting
/// a child under it must not resurrect it as a phantom. (Closes the variant
/// where `parent` had an item once but no longer does.)
#[test]
fn insert_under_a_removed_parent_is_also_a_silent_noop() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "a".into()).unwrap();
    tree.insert_child(1, 10, "a.0".into()).unwrap();
    // Remove subtree rooted at 1 — 1 and 10 are now gone everywhere.
    tree.remove_subtree(1).unwrap();
    assert_eq!(tree.item(1), None, "1 was removed");

    let (buf, _sub) = capture(&tree);

    // Try to attach a child under the now-removed node 1.
    assert_eq!(
        tree.insert_child(1, 11, "resurrect".into()),
        Err(InsertChildError::UnknownParent),
        "inserting under a removed parent reports UnknownParent"
    );

    // Nothing fabricated, nothing emitted.
    assert_eq!(tree.item(1), None, "removed parent 1 not resurrected");
    assert_eq!(
        tree.child_count(1),
        0,
        "removed parent 1 gained no children"
    );
    assert_eq!(tree.item(11), None, "the rejected child has no item");
    assert_eq!(tree.parent(11), None, "the rejected child has no parent");
    assert!(
        buf.borrow().is_empty(),
        "removed-parent insert emits nothing"
    );

    // The tree is just the root now.
    assert_eq!(assert_all_pairs_invariant(&tree), HashSet::from([0]));
}

/// GREEN guard: a NORMAL insert under a REAL parent still works exactly as before
/// (the phantom-parent guard must not reject legitimate inserts). Also covers
/// inserting under a freshly-inserted child (which gets a real `items` entry).
#[test]
fn normal_insert_under_real_parent_still_works() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());

    let (buf, _sub) = capture(&tree);

    tree.insert_child(0, 1, "a".into()).unwrap(); // under the real root
    tree.insert_child(1, 10, "a.0".into()).unwrap(); // under a freshly-inserted real child

    assert_eq!(tree.parent(1), Some(0));
    assert_eq!(tree.parent(10), Some(1));
    assert_eq!(tree.item(1), Some("a".into()));
    assert_eq!(tree.item(10), Some("a.0".into()));
    assert_eq!(tree.child(0, 0), Some(1));
    assert_eq!(tree.child(1, 0), Some(10));

    // Both emitted a normal `Inserted` naming the real parent.
    assert_eq!(
        *buf.borrow(),
        vec![
            Observed::Inserted {
                parent: 0,
                start: 0,
                len: 1
            },
            Observed::Inserted {
                parent: 1,
                start: 0,
                len: 1
            },
        ],
        "normal inserts under real parents emit a single Inserted each"
    );

    assert_eq!(assert_all_pairs_invariant(&tree), HashSet::from([0, 1, 10]));
}

use openapp_model::TreeNavigation as _;
