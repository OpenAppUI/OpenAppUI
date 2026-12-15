//! GAP WITNESSES for `MapTreeModel::set_item` (`src/map_tree_model.rs:351`) and
//! the LIVE-state `start` of `insert_child` (`src/map_tree_model.rs:236`) — three
//! holes the Stage-A audit pinned that the existing `set_item_*` /
//! `insert_child_*` tests never exercise:
//!
//! - **GAP 6 — set_item on a NON-leaf / structural node.** The existing
//!   `set_item` test mutates only the LEAF `1`. Setting the item of a node WITH
//!   children (the root, or an interior node) must preserve the structure
//!   byte-for-byte (child count, child ordering, parent edges) and change ONLY
//!   the item, emitting exactly one `Updated { node }` naming that node — no
//!   `Inserted` / `Removed` / `SubtreeReset`. Kills `set_item` mutants that also
//!   touch `children`/`parent_index`, that emit the wrong variant, and (paired
//!   with a leaf `set_item`) `NodeIdAny::new(node) -> new(self.root)` mis-naming.
//!
//! - **GAP 7 — root re-set + repeated set on the same key.** No existing test
//!   sets the ROOT's item (exercising the `items.contains_key` guard's TRUE
//!   branch for the root), and none asserts that a SECOND `set_item` on the same
//!   key emits a SECOND `Updated`. Kills inverting the guard
//!   (`if !contains -> if contains`, which rejects the root), and any dedup /
//!   suppression of a repeated `Updated`.
//!
//! - **GAP 8 — `start` from LIVE state across an interleaved remove.** `start =
//!   children[parent].len()` is read from LIVE state BEFORE the push. Pin that it
//!   tracks the live length across a remove-then-insert (vs a monotonic
//!   per-parent counter): insert A,B (starts 0,1), remove A, insert C — C's start
//!   must be 1, not 2. No existing test interleaves a removal between inserts.
//!   Kills `start = ....len() -> a monotonic counter`, `-> siblings.len()+1`, and
//!   `-> hard-coded 0`.
//!
//! **Band-aid-immune observables (never a bare bool/return):**
//! - GAP 6/7: the captured `TreeChange` BUFFER (exact `Updated` payloads,
//!   recovered through `downcast_ref::<u64>()`) PLUS the actual stored item read
//!   back through `item()` and the structure read back through
//!   `child()`/`child_count()`/`parent()`.
//! - GAP 8: the captured sequence of emitted `Inserted` `start` values — pinned
//!   to `[0, 1, 1]` (the third insert lands at the LIVE length after a removal),
//!   which only the live-len semantics produce.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{MapTreeModel, Subscription, TreeChange, TreeModel};

/// A 1-field-per-variant copy of the change facts a listener observes.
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
// GAP 6 — set_item on a NON-leaf / structural node.
// ===========================================================================

/// `set_item` on the ROOT (which has children) changes ONLY the item; the whole
/// child structure and every parent edge are preserved, and exactly one `Updated`
/// naming the root is emitted (no Inserted/Removed/Reset).
#[test]
fn set_item_on_root_preserves_structure_and_emits_one_updated_naming_root() {
    // root 0 with children [1, 2, 3].
    let mut tree = MapTreeModel::<u64, String>::new(0, "root-old".into());
    tree.insert_child(0, 1, "c1".into()).unwrap();
    tree.insert_child(0, 2, "c2".into()).unwrap();
    tree.insert_child(0, 3, "c3".into()).unwrap();

    let (buf, _sub) = capture(&tree);

    // === Set the item of the structural ROOT node. ===
    tree.set_item(0, "root-new".into()).unwrap();

    // OBSERVABLE 1 — the item changed.
    assert_eq!(tree.item(0), Some("root-new".into()), "root's item updated");

    // OBSERVABLE 2 — the structure is byte-for-byte preserved: same count, same
    // ordering, same parent edges. A mutant that clobbered children survives a
    // leaf-only test but dies here.
    assert_eq!(tree.child_count(0), 3, "root keeps all three children");
    assert_eq!(tree.child(0, 0), Some(1), "child order preserved at 0");
    assert_eq!(tree.child(0, 1), Some(2), "child order preserved at 1");
    assert_eq!(tree.child(0, 2), Some(3), "child order preserved at 2");
    assert_eq!(tree.parent(1), Some(0), "parent edge for 1 preserved");
    assert_eq!(tree.parent(2), Some(0), "parent edge for 2 preserved");
    assert_eq!(tree.parent(3), Some(0), "parent edge for 3 preserved");
    // The children's own items are untouched.
    assert_eq!(tree.item(1), Some("c1".into()));
    assert_eq!(tree.item(2), Some("c2".into()));
    assert_eq!(tree.item(3), Some("c3".into()));

    // OBSERVABLE 3 — exactly ONE Updated naming the ROOT (0). Not Inserted,
    // not Removed, not SubtreeReset/Reset (which would surface as `Other`), and
    // not naming a different node.
    assert_eq!(
        *buf.borrow(),
        vec![Observed::Updated { node: 0 }],
        "set_item on the root emits exactly one Updated naming node 0"
    );
}

/// `set_item` on an INTERIOR node (one that has both a parent and children)
/// changes only its item; its parent edge, its child list, and its descendants
/// are all preserved, and exactly one `Updated` naming THAT interior node fires.
/// Pairs with the leaf `set_item` test so a `new(node) -> new(self.root)`
/// mis-naming mutant dies (here the named node is the interior key, NOT root).
#[test]
fn set_item_on_interior_node_preserves_subtree_and_names_the_interior_node() {
    // 0 -> 1 (interior) -> {10, 11}; 10 -> 100.
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "interior-old".into()).unwrap();
    tree.insert_child(1, 10, "10".into()).unwrap();
    tree.insert_child(1, 11, "11".into()).unwrap();
    tree.insert_child(10, 100, "100".into()).unwrap();

    let (buf, _sub) = capture(&tree);

    tree.set_item(1, "interior-new".into()).unwrap();

    // Item changed; structure intact at, above, and below the interior node.
    assert_eq!(tree.item(1), Some("interior-new".into()));
    assert_eq!(
        tree.parent(1),
        Some(0),
        "interior node keeps its parent edge"
    );
    assert_eq!(tree.child_count(1), 2, "interior node keeps both children");
    assert_eq!(tree.child(1, 0), Some(10));
    assert_eq!(tree.child(1, 1), Some(11));
    assert_eq!(tree.parent(10), Some(1));
    assert_eq!(tree.parent(11), Some(1));
    assert_eq!(tree.child(10, 0), Some(100), "deep descendant preserved");
    assert_eq!(tree.parent(100), Some(10));

    // Exactly one Updated naming the INTERIOR node 1 (NOT root 0).
    assert_eq!(
        *buf.borrow(),
        vec![Observed::Updated { node: 1 }],
        "set_item on an interior node names that interior node, not the root"
    );
}

// ===========================================================================
// GAP 7 — root re-set after construction + repeated set on the same key.
// ===========================================================================

/// `set_item(root, …)` right after construction exercises the guard's TRUE branch
/// for the root (the root IS in `items`), and TWO `set_item`s on the same key
/// emit TWO `Updated` in order. Kills inverting the guard (root rejected) and any
/// dedup/suppress of a repeated `Updated`.
#[test]
fn set_item_root_then_repeated_set_on_same_key_emits_two_updated_in_order() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "a".into());

    let (buf, _sub) = capture(&tree);

    // Two set_items on the SAME key (the root, right after construction).
    tree.set_item(0, "b".into()).unwrap();
    tree.set_item(0, "c".into()).unwrap();

    // The latest value wins; the first set was NOT rejected by an inverted guard.
    assert_eq!(
        tree.item(0),
        Some("c".into()),
        "the second set_item value wins"
    );

    // TWO Updated, in order — a dedup/suppress mutant collapses these to one.
    assert_eq!(
        *buf.borrow(),
        vec![Observed::Updated { node: 0 }, Observed::Updated { node: 0 }],
        "two set_items on the same key emit two Updated{{0}} in order"
    );
}

/// A repeated set on a NON-root key also emits twice (so the "two emissions"
/// fact is not root-specific), and the structure is untouched between the two
/// sets.
#[test]
fn repeated_set_item_on_a_child_emits_twice_and_keeps_structure() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
    tree.insert_child(0, 1, "v0".into()).unwrap();
    tree.insert_child(1, 10, "child".into()).unwrap();

    let (buf, _sub) = capture(&tree);

    tree.set_item(1, "v1".into()).unwrap();
    tree.set_item(1, "v2".into()).unwrap();

    assert_eq!(tree.item(1), Some("v2".into()));
    // Structure around 1 untouched through both sets.
    assert_eq!(tree.child_count(1), 1);
    assert_eq!(tree.child(1, 0), Some(10));
    assert_eq!(tree.parent(1), Some(0));
    assert_eq!(
        *buf.borrow(),
        vec![Observed::Updated { node: 1 }, Observed::Updated { node: 1 }],
        "two set_items on a child emit two Updated{{1}} in order"
    );
}

// ===========================================================================
// GAP 8 — insert_child `start` from LIVE state across an interleaved remove.
// ===========================================================================

/// `start` tracks the LIVE `children[parent].len()` — NOT a monotonic counter.
/// Insert A,B (starts 0,1), remove A, then insert C: C's `start` must be 1 (the
/// live length after A left), never 2. Only the interleaved-removal scenario
/// separates live-len from a naive counter.
#[test]
fn insert_start_tracks_live_length_across_an_interleaved_remove() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());

    let (buf, _sub) = capture(&tree);

    // Insert A (key 1) — start 0.
    tree.insert_child(0, 1, "A".into()).unwrap();
    // Insert B (key 2) — start 1 (live length is now 1).
    tree.insert_child(0, 2, "B".into()).unwrap();
    // Remove A — root's child vec drops back to [2], live length 1. Emits a
    // Removed at index 0 (A's position).
    tree.remove_subtree(1).unwrap();
    // Insert C (key 3) — live length is 1, so start MUST be 1 (after B), not 2.
    tree.insert_child(0, 3, "C".into()).unwrap();

    // The captured stream, with the Inserted `start` values pinned to the LIVE
    // lengths: 0, 1, then (after the removal) 1 — never 2.
    assert_eq!(
        *buf.borrow(),
        vec![
            Observed::Inserted {
                parent: 0,
                start: 0,
                len: 1
            }, // A at live len 0
            Observed::Inserted {
                parent: 0,
                start: 1,
                len: 1
            }, // B at live len 1
            Observed::Removed {
                parent: 0,
                start: 0,
                len: 1
            }, // A removed at index 0
            Observed::Inserted {
                parent: 0,
                start: 1,
                len: 1
            }, // C at LIVE len 1 (not 2)
        ],
        "C's start must be the LIVE child-vec length (1) after A's removal, not a \
         monotonic counter value (2)"
    );

    // Post-state: root's children are [2, 3] (B then C), back-edges intact.
    assert_eq!(tree.child_count(0), 2);
    assert_eq!(tree.child(0, 0), Some(2), "B at index 0");
    assert_eq!(
        tree.child(0, 1),
        Some(3),
        "C at index 1 (the live position)"
    );
    assert_eq!(tree.parent(2), Some(0));
    assert_eq!(tree.parent(3), Some(0));
}

/// A deeper interleave: grow to three, remove the MIDDLE, then insert — the new
/// child's `start` is the live length (2), again separating live-len from any
/// counter (which would say 3) or a `len()+1` (which would say 3) or hard-0.
#[test]
fn insert_start_after_a_middle_removal_is_the_live_length() {
    let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());

    // Build [1, 2, 3].
    tree.insert_child(0, 1, "a".into()).unwrap();
    tree.insert_child(0, 2, "b".into()).unwrap();
    tree.insert_child(0, 3, "c".into()).unwrap();

    // Subscribe AFTER the build so only the remove+insert window is captured.
    let (buf, _sub) = capture(&tree);

    // Remove the MIDDLE (key 2 at index 1) → live length drops to 2 ([1, 3]).
    tree.remove_subtree(2).unwrap();
    // Insert a new child → start must be the LIVE length 2 (after [1, 3]).
    tree.insert_child(0, 4, "d".into()).unwrap();

    assert_eq!(
        *buf.borrow(),
        vec![
            Observed::Removed {
                parent: 0,
                start: 1,
                len: 1
            }, // middle removed
            Observed::Inserted {
                parent: 0,
                start: 2,
                len: 1
            }, // new child at live len 2
        ],
        "after removing the middle child, the next insert's start is the live length (2)"
    );

    // Post-state: [1, 3, 4].
    assert_eq!(tree.child_count(0), 3);
    assert_eq!(tree.child(0, 0), Some(1));
    assert_eq!(tree.child(0, 1), Some(3));
    assert_eq!(tree.child(0, 2), Some(4));
}

use openapp_model::TreeNavigation as _;
