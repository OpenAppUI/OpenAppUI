//! W-31.2 — `NodeId` stable across an unrelated-subtree mutation **and** the
//! emitted change names the right parent (card p5m-31 §4).
//!
//! Two coupled, band-aid-immune facts:
//!
//! 1. **Stable resolve.** Capture a `NodeId` (a key `a` deep in subtree **A**)
//!    and snapshot `item(a)` / `parent(a)` / `child_count(a)` **before**
//!    mutating. Then mutate an **unrelated subtree B** (under a different child
//!    of root). **After** the B mutation, those three reads are all **unchanged**
//!    — the captured key still resolves to the same node with the same
//!    item/parent/child-count. This can only hold if identity is the stable key
//!    `K` (DD-A), not a position/path.
//!
//! 2. **The change names B, not A.** A real `subscribe(|c| …)` `FnMut` listener
//!    captures every `TreeChange` into an `Rc<RefCell<Vec<_>>>`. After the B
//!    mutation, the last `Inserted` / `Removed` change's `parent` field —
//!    recovered via `downcast_ref::<K>()` — equals the **B-side parent key**, and
//!    is **never** `a`'s ancestor in A.
//!
//! **is_red = true (conceptual):** GREEN against stable-key storage + the
//! back-index + DD-C's parent-naming; RED under positional-path identity (a
//! sibling insert in B shifts A's path, so the captured "NodeId" no longer
//! resolves — fact 1 fails) and/or a mutator that emits a coarse `Reset` or
//! names the wrong parent (fact 2 fails).

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{MapTreeModel, TreeChange, TreeModel};

/// A 1-byte-per-field copy of the change facts the listener observes. The
/// `FnMut` listener-owned buffer holds these so the assertions read REAL emitted
/// payloads (parent key recovered through `downcast_ref`), not a bool or a
/// return value.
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

/// Build a two-armed tree so subtree A and subtree B are under DIFFERENT
/// children of the root:
/// ```text
/// 0 (root)
/// ├── 1  (A's arm)
/// │   └── 10 (= "a", the captured deep node)
/// │        └── 100
/// └── 2  (B's arm)
///     └── 20 (= b_parent)
///         └── 200 (= b_old, removable)
/// ```
fn build_two_armed_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    // A's arm.
    t.insert_child(0, 1, "A".into()).unwrap();
    t.insert_child(1, 10, "a".into()).unwrap(); // <- captured node `a`
    t.insert_child(10, 100, "a.child".into()).unwrap();
    // B's arm.
    t.insert_child(0, 2, "B".into()).unwrap();
    t.insert_child(2, 20, "b_parent".into()).unwrap();
    t.insert_child(20, 200, "b_old".into()).unwrap();
    t
}

#[test]
fn captured_node_in_a_resolves_unchanged_after_b_insert_and_change_names_b() {
    let mut tree = build_two_armed_tree();

    // Capture `a`'s identity (the stable key) and snapshot its facts BEFORE the
    // B mutation.
    let a: u64 = 10;
    let item_before = tree.item(a);
    let parent_before = tree.parent(a);
    let cc_before = tree.child_count(a);
    assert_eq!(item_before, Some("a".into()));
    assert_eq!(parent_before, Some(1));
    assert_eq!(
        cc_before, 1,
        "`a` has one child (100) before the B mutation"
    );

    // Subscribe a real FnMut listener that captures every change into a buffer.
    let buf: Rc<RefCell<Vec<Observed>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = buf.clone();
    let _sub = tree.subscribe(move |c: &TreeChange| {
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

    // === Mutate the UNRELATED subtree B: insert a new child under b_parent (20). ===
    let b_parent: u64 = 20;
    tree.insert_child(b_parent, 201, "b_new".into()).unwrap();

    // FACT 1 — stable resolve: `a`'s captured key still resolves to the SAME
    // node, with the SAME item / parent / child-count. A positional-path identity
    // would have shifted `a` when B's sibling set changed.
    assert_eq!(
        tree.item(a),
        item_before,
        "item(a) unchanged after B insert"
    );
    assert_eq!(
        tree.parent(a),
        parent_before,
        "parent(a) unchanged after B insert"
    );
    assert_eq!(
        tree.child_count(a),
        cc_before,
        "child_count(a) unchanged after B insert"
    );
    // `a`'s child is still 100 (its own subtree is byte-for-byte untouched).
    assert_eq!(tree.child(a, 0), Some(100));

    // FACT 2 — the change names B, not A: the last emitted change is an
    // `Inserted` whose parent is `b_parent` (20), the B-side parent. It is NEVER
    // `a` (10), `a`'s parent (1), or any ancestor of `a` in A.
    let last = buf
        .borrow()
        .last()
        .cloned()
        .expect("the B insert emitted a change");
    assert_eq!(
        last,
        Observed::Inserted {
            parent: b_parent,
            start: 1, // 201 lands after the existing child 200
            len: 1
        },
        "the emitted Inserted names the B-side parent (20) at the new child's index"
    );
    // Defensively assert the change is NOT anywhere on A's ancestor chain.
    if let Observed::Inserted { parent, .. } = last {
        for a_ancestor in [a, 1u64, 0u64] {
            // root 0 IS a common ancestor, but the *named* parent must be the
            // direct B-side parent 20, never 10/1 (A's chain). (0 only fails the
            // equality if the mutator coarsely named root; it does not here.)
            if a_ancestor != 0 {
                assert_ne!(parent, a_ancestor, "change must not name an A-side node");
            }
        }
    }
}

#[test]
fn captured_node_in_a_resolves_unchanged_after_b_remove_and_change_names_b() {
    // The remove side of fact 1 + fact 2: removing a node in B must leave `a`'s
    // entries byte-for-byte unchanged, and the emitted `Removed` must name the
    // B-side parent.
    let mut tree = build_two_armed_tree();

    let a: u64 = 10;
    let item_before = tree.item(a);
    let parent_before = tree.parent(a);
    let cc_before = tree.child_count(a);
    let a_child_before = tree.child(a, 0);

    let buf: Rc<RefCell<Vec<Observed>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = buf.clone();
    let _sub = tree.subscribe(move |c: &TreeChange| {
        let obs = match c {
            TreeChange::Removed { parent, start, len } => Observed::Removed {
                parent: parent.downcast_ref::<u64>().copied().expect("u64 parent"),
                start: *start,
                len: *len,
            },
            TreeChange::Inserted { parent, start, len } => Observed::Inserted {
                parent: parent.downcast_ref::<u64>().copied().expect("u64 parent"),
                start: *start,
                len: *len,
            },
            _ => Observed::Other,
        };
        sink.borrow_mut().push(obs);
    });

    // === Mutate UNRELATED subtree B: remove b_old (200), under b_parent (20). ===
    tree.remove_subtree(200).unwrap();

    // FACT 1 — `a` is byte-for-byte unchanged.
    assert_eq!(
        tree.item(a),
        item_before,
        "item(a) unchanged after B remove"
    );
    assert_eq!(
        tree.parent(a),
        parent_before,
        "parent(a) unchanged after B remove"
    );
    assert_eq!(
        tree.child_count(a),
        cc_before,
        "child_count(a) unchanged after B remove"
    );
    assert_eq!(
        tree.child(a, 0),
        a_child_before,
        "a's child unchanged after B remove"
    );

    // B's subtree actually changed (200 is gone, detached from 20).
    assert_eq!(tree.item(200), None, "b_old (200) removed");
    assert_eq!(tree.child_count(20), 0, "b_parent (20) lost its child");

    // FACT 2 — the change names parent B (20), at the index 200 occupied (0).
    let last = buf
        .borrow()
        .last()
        .cloned()
        .expect("the B remove emitted a change");
    assert_eq!(
        last,
        Observed::Removed {
            parent: 20,
            start: 0,
            len: 1
        },
        "the emitted Removed names the B-side parent (20) at the removed index"
    );
    if let Observed::Removed { parent, .. } = last {
        assert_ne!(parent, a, "change must not name `a`");
        assert_ne!(parent, 1, "change must not name `a`'s parent (A's arm)");
    }
}

#[test]
fn deep_a_subtree_is_fully_preserved_across_repeated_b_churn() {
    // A stronger stability sweep: hammer B with several inserts AND a remove,
    // then verify EVERY node in A's subtree still resolves identically — the
    // stable-key storage means none of A's entries were ever aliased.
    let mut tree = build_two_armed_tree();

    // Snapshot A's whole subtree (10 -> 100) before churning B.
    let a_snapshot = vec![
        (10u64, tree.item(10), tree.parent(10), tree.child_count(10)),
        (
            100u64,
            tree.item(100),
            tree.parent(100),
            tree.child_count(100),
        ),
    ];

    // Churn B: insert two siblings under 20, then remove the original 200.
    tree.insert_child(20, 201, "b1".into()).unwrap();
    tree.insert_child(20, 202, "b2".into()).unwrap();
    tree.remove_subtree(200).unwrap();
    // And insert under root's B arm itself.
    tree.insert_child(2, 21, "B2".into()).unwrap();

    // A is byte-for-byte identical.
    for (key, item, parent, cc) in a_snapshot {
        assert_eq!(tree.item(key), item, "item({key}) preserved across B churn");
        assert_eq!(
            tree.parent(key),
            parent,
            "parent({key}) preserved across B churn"
        );
        assert_eq!(
            tree.child_count(key),
            cc,
            "child_count({key}) preserved across B churn"
        );
    }
    // The deep edge 10 -> 100 is intact.
    assert_eq!(tree.child(10, 0), Some(100));
    assert_eq!(tree.parent(100), Some(10));
}

use openapp_model::TreeNavigation as _;
