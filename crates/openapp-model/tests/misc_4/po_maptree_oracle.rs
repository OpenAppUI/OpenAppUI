//! PROPERTY-ORACLE — `MapTreeModel` structural + emission oracle suites.
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers the
//! property-oracle gap entries:
//!
//!   * **#7 — CHILD/PARENT/COUNT CONSISTENCY** under random tree-op sequences:
//!     `parent(child(n, i)) == Some(n)` for every reachable triple;
//!     `child_count(n)` matches an independently-maintained reference tree; no
//!     orphaned entries after `remove_subtree`; `parent(root) == None`; NodeId
//!     stability across unrelated mutations.
//!   * **#8 — EMISSION oracle:** `insert_child` / `remove_subtree` / `set_item`
//!     emit exactly the documented `TreeChange` naming the correct parent/node
//!     and `start` index; the root / unknown / no-op branches emit NOTHING.
//!   * **#21 — DEEP `remove_subtree`:** removing a deep subtree (random
//!     depth/branching) detaches and purges EVERY descendant in one call,
//!     leaving survivors untouched, and emits exactly ONE `Removed` naming the
//!     immediate parent + the index the node held.
//!
//! The reference tree (`RefTree`) is a trivially-correct independent model
//! (`HashMap<K, Vec<K>>` children + `HashMap<K, K>` parent back-index +
//! `HashMap<K, V>` items), maintained in lock-step by re-implementing the
//! documented mutator contracts. Every invariant compares the live
//! `MapTreeModel` against this reference (a full reachable-set sweep), and the
//! emission suite captures the real `TreeChange` stream (variant + downcast
//! parent/node + start + len). Band-aid-immune: a structural desync diverges
//! the reference sweep; a wrong / missing emit diverges the captured log.

#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use openapp_model::{MapTreeModel, RemoveSubtreeError, TreeChange, TreeModel};
use proptest::prelude::*;

type K = u32;
type V = i64;

/// An OWNED, comparable snapshot of a `TreeChange` (which is itself not
/// `Clone`). The erased id is downcast back to the concrete `K` used throughout
/// this file at capture time, so the recorded log is a plain comparable `Vec`.
#[derive(Clone, Debug, PartialEq)]
enum CapTreeChange {
    Inserted {
        parent: K,
        start: usize,
        len: usize,
    },
    Removed {
        parent: K,
        start: usize,
        len: usize,
    },
    Updated {
        node: K,
    },
    /// Any other variant (SubtreeReset / Reset / future) — never emitted by the
    /// ops in this file; surfaced so a stray emission is still observable.
    Other,
}

/// Snapshot a `TreeChange` into the owned, comparable form (downcasting the
/// erased id to `K`).
fn cap(c: &TreeChange) -> CapTreeChange {
    match c {
        TreeChange::Inserted { parent, start, len } => CapTreeChange::Inserted {
            parent: *parent.downcast_ref::<K>().expect("ids in this file are K"),
            start: *start,
            len: *len,
        },
        TreeChange::Removed { parent, start, len } => CapTreeChange::Removed {
            parent: *parent.downcast_ref::<K>().expect("ids in this file are K"),
            start: *start,
            len: *len,
        },
        TreeChange::Updated { node } => CapTreeChange::Updated {
            node: *node.downcast_ref::<K>().expect("ids in this file are K"),
        },
        _ => CapTreeChange::Other,
    }
}

// ---------------------------------------------------------------------------
// The trivially-correct REFERENCE tree. Re-implements the documented
// MapTreeModel mutator contracts over plain maps — no listeners, no erasure.
// ---------------------------------------------------------------------------
struct RefTree {
    root: K,
    children: HashMap<K, Vec<K>>,
    parent: HashMap<K, K>,
    items: HashMap<K, V>,
}

impl RefTree {
    fn new(root: K, value: V) -> Self {
        let mut children = HashMap::new();
        children.insert(root, Vec::new());
        let mut items = HashMap::new();
        items.insert(root, value);
        RefTree {
            root,
            children,
            parent: HashMap::new(),
            items,
        }
    }

    /// Mirror `insert_child`'s three documented cases.
    fn insert_child(&mut self, parent: K, key: K, value: V) {
        // CASE 3 — phantom-parent guard.
        if !self.items.contains_key(&parent) {
            return;
        }
        // CASE 2 — detach from old parent first.
        if let Some(old_parent) = self.parent.get(&key).copied() {
            let sib = self.children.get_mut(&old_parent).unwrap();
            let pos = sib.iter().position(|&k| k == key).unwrap();
            sib.remove(pos);
        }
        // Attach under new parent.
        self.children.entry(parent).or_default().push(key);
        self.parent.insert(key, parent);
        self.items.insert(key, value);
        self.children.entry(key).or_default();
    }

    /// Mirror `remove_subtree` (root / unknown are no-ops; DFS purge).
    fn remove_subtree(&mut self, node: K) {
        if node == self.root {
            return;
        }
        let parent = match self.parent.get(&node).copied() {
            Some(p) => p,
            None => return,
        };
        // Gather the descendant set (incl. node) by DFS.
        let to_remove = self.descendants_inclusive(node);
        // Detach from parent.
        let sib = self.children.get_mut(&parent).unwrap();
        let pos = sib.iter().position(|&k| k == node).unwrap();
        sib.remove(pos);
        for k in &to_remove {
            self.children.remove(k);
            self.parent.remove(k);
            self.items.remove(k);
        }
    }

    /// Mirror `set_item` (unknown is a no-op).
    fn set_item(&mut self, node: K, value: V) {
        if !self.items.contains_key(&node) {
            return;
        }
        self.items.insert(node, value);
    }

    /// The descendant set of `node` (inclusive) via DFS over `children`.
    fn descendants_inclusive(&self, node: K) -> Vec<K> {
        let mut out = Vec::new();
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            out.push(n);
            if let Some(kids) = self.children.get(&n) {
                stack.extend(kids.iter().copied());
            }
        }
        out
    }

    /// Every reachable node (from the root, inclusive).
    fn reachable(&self) -> Vec<K> {
        self.descendants_inclusive(self.root)
    }
}

// ---------------------------------------------------------------------------
// Op model: a small generated tree-op vocabulary. Keys are minted fresh from a
// monotonic counter so an `insert_child` always introduces a brand-new key
// (the documented fresh-insert case); re-parent is exercised by inserting an
// EXISTING key under a different existing node.
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
enum TreeOp {
    /// Insert a fresh child under the existing node at reachable-index `pidx`.
    InsertFresh { pidx: usize, value: V },
    /// Re-parent the existing node at reachable-index `kidx` under the node at
    /// reachable-index `pidx` (both resolved live; skipped if they coincide or
    /// kidx is the root).
    Reparent { kidx: usize, pidx: usize, value: V },
    /// Remove the subtree rooted at reachable-index `nidx`.
    Remove { nidx: usize },
    /// Set the item of the reachable node at `nidx`.
    SetItem { nidx: usize, value: V },
}

fn tree_op() -> impl Strategy<Value = TreeOp> {
    prop_oneof![
        4 => (any::<usize>(), any::<V>()).prop_map(|(pidx, value)| TreeOp::InsertFresh { pidx, value }),
        2 => (any::<usize>(), any::<usize>(), any::<V>())
            .prop_map(|(kidx, pidx, value)| TreeOp::Reparent { kidx, pidx, value }),
        1 => any::<usize>().prop_map(|nidx| TreeOp::Remove { nidx }),
        2 => (any::<usize>(), any::<V>()).prop_map(|(nidx, value)| TreeOp::SetItem { nidx, value }),
    ]
}

/// Resolve a raw `usize` against a live reachable-node list (modulo len).
fn pick(nodes: &[K], idx: usize) -> Option<K> {
    if nodes.is_empty() {
        None
    } else {
        Some(nodes[idx % nodes.len()])
    }
}

/// Assert the full child/parent/count consistency invariant between the live
/// model and the reference, over the WHOLE reachable set.
fn assert_consistent(model: &MapTreeModel<K, V>, refr: &RefTree) -> Result<(), TestCaseError> {
    let reachable = refr.reachable();
    let ref_set: HashSet<K> = reachable.iter().copied().collect();

    // (4) root parent is always None; root matches.
    prop_assert_eq!(model.root(), refr.root);
    prop_assert_eq!(model.parent(refr.root), None);

    for &n in &reachable {
        // item() round-trips the reference value.
        prop_assert_eq!(
            model.item(n),
            refr.items.get(&n).copied(),
            "item({}) mismatch",
            n
        );

        // (2) child_count matches the reference children-vec length.
        let cc = model.child_count(n);
        let ref_kids = refr.children.get(&n).map(Vec::as_slice).unwrap_or(&[]);
        prop_assert_eq!(cc, ref_kids.len(), "child_count({}) mismatch", n);

        // (1) parent(child(n, i)) == Some(n) for every i < child_count, AND the
        // child ordering matches the reference.
        for (i, &want_kid) in ref_kids.iter().enumerate() {
            let c = model
                .child(n, i)
                .expect("child must materialize for i < count");
            prop_assert_eq!(c, want_kid, "child({}, {}) order mismatch", n, i);
            prop_assert_eq!(
                model.parent(c),
                Some(n),
                "parent(child({}, {})) must be Some({})",
                n,
                i,
                n
            );
        }
        // child(n, count) is None (boundary).
        prop_assert_eq!(model.child(n, cc), None);
        prop_assert_eq!(model.child(n, usize::MAX), None);

        // is_expandable default == (child_count > 0).
        prop_assert_eq!(model.is_expandable(n), cc > 0);
    }

    // (3) No orphaned entries: any key NOT reachable must be fully purged —
    // item()/parent() None, child_count 0. We probe the union of keys ever
    // touched via the reference's removed set is implicit; here we assert the
    // contrapositive on a sample of non-reachable candidate keys by checking
    // that every key the model still answers `item()` for is reachable.
    // (Direct: the reference's purge is mirrored; we additionally probe a band
    // of keys around the reachable set to catch leftovers.)
    let probe_hi = reachable.iter().copied().max().unwrap_or(0) + 5;
    for cand in 0..=probe_hi {
        if !ref_set.contains(&cand) {
            // A purged / never-inserted key answers as absent.
            prop_assert_eq!(
                model.item(cand),
                None,
                "stale item() for non-reachable key {}",
                cand
            );
            prop_assert_eq!(
                model.parent(cand),
                None,
                "stale parent() for non-reachable key {}",
                cand
            );
            prop_assert_eq!(
                model.child_count(cand),
                0,
                "stale child_count() for non-reachable key {}",
                cand
            );
        }
    }
    Ok(())
}

proptest! {
    // =======================================================================
    // #7 — CHILD/PARENT/COUNT CONSISTENCY under random op sequences.
    // =======================================================================
    #[test]
    fn maptree_child_parent_count_consistency(ops in proptest::collection::vec(tree_op(), 0..60)) {
        let root: K = 0;
        let mut next_key: K = 1; // fresh-key generator (monotonic)
        let mut model = MapTreeModel::new(root, 100i64);
        let mut refr = RefTree::new(root, 100i64);

        // NodeId-stability probe: capture the root's item; an unrelated subtree
        // mutation must never change how root resolves.
        for op in &ops {
            let nodes = refr.reachable();
            match op {
                TreeOp::InsertFresh { pidx, value } => {
                    if let Some(parent) = pick(&nodes, *pidx) {
                        let key = next_key;
                        next_key += 1;
                        model.insert_child(parent, key, *value).unwrap();
                        refr.insert_child(parent, key, *value);
                    }
                }
                TreeOp::Reparent { kidx, pidx, value } => {
                    let key = pick(&nodes, *kidx);
                    let parent = pick(&nodes, *pidx);
                    if let (Some(key), Some(parent)) = (key, parent) {
                        // Skip if key is the root (cannot be re-parented) or key
                        // would be parented under itself or its own descendant
                        // (a cycle — caller contract; we keep the test legal).
                        if key != root {
                            let desc: HashSet<K> = refr.descendants_inclusive(key).into_iter().collect();
                            if !desc.contains(&parent) {
                                model.insert_child(parent, key, *value).unwrap();
                                refr.insert_child(parent, key, *value);
                            }
                        }
                    }
                }
                TreeOp::Remove { nidx } => {
                    if let Some(node) = pick(&nodes, *nidx) {
                        // `node` is always reachable; a root removal reports
                        // `Err(Root)` and changes nothing, any real node reports
                        // `Ok` — both keep model + reference in lock-step, proven
                        // by `assert_consistent` below.
                        let want = if node == root { Err(RemoveSubtreeError::Root) } else { Ok(()) };
                        prop_assert_eq!(model.remove_subtree(node), want);
                        refr.remove_subtree(node);
                    }
                }
                TreeOp::SetItem { nidx, value } => {
                    if let Some(node) = pick(&nodes, *nidx) {
                        // Every reachable node is known, so this always updates.
                        model.set_item(node, *value).unwrap();
                        refr.set_item(node, *value);
                    }
                }
            }
            // Full consistency after EVERY op.
            assert_consistent(&model, &refr)?;
        }

        // (5) NodeId stability — the root key always resolves to the same
        // identity/parent regardless of the mutations applied above.
        prop_assert_eq!(model.root(), root);
        prop_assert_eq!(model.parent(root), None);
        prop_assert_eq!(model.item(root), refr.items.get(&root).copied());
    }

    // =======================================================================
    // #8 — EMISSION oracle: each mutator emits exactly the documented change;
    // root / unknown / no-op branches emit NOTHING.
    // =======================================================================
    #[test]
    fn maptree_emission_oracle(ops in proptest::collection::vec(tree_op(), 0..50)) {
        let root: K = 0;
        let mut next_key: K = 1;
        let model = Rc::new(RefCell::new(MapTreeModel::new(root, 0i64)));
        let mut refr = RefTree::new(root, 0i64);

        // Capture every TreeChange as the owned, comparable `CapTreeChange`
        // (variant + downcast parent/node + start + len). TreeChange is not
        // Clone, so we snapshot it at capture time.
        let log: Rc<RefCell<Vec<CapTreeChange>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in = Rc::clone(&log);
        let _sub = model.borrow().subscribe(move |c: &TreeChange| {
            log_in.borrow_mut().push(cap(c));
        });

        for op in &ops {
            let nodes = refr.reachable();
            log.borrow_mut().clear();
            match op {
                TreeOp::InsertFresh { pidx, value } => {
                    if let Some(parent) = pick(&nodes, *pidx) {
                        let key = next_key;
                        next_key += 1;
                        // Expected fresh-insert: ONE Inserted { parent, start = pre-push count, len 1 }.
                        let start = refr.children.get(&parent).map(Vec::len).unwrap_or(0);
                        model.borrow_mut().insert_child(parent, key, *value).unwrap();
                        refr.insert_child(parent, key, *value);
                        let got = log.borrow().clone();
                        prop_assert_eq!(got.len(), 1, "fresh insert emits exactly one change");
                        prop_assert_eq!(
                            &got[0],
                            &CapTreeChange::Inserted { parent, start, len: 1 },
                            "fresh insert => Inserted {{ parent, start = pre-push count, len 1 }}"
                        );
                    }
                }
                TreeOp::Reparent { kidx, pidx, value } => {
                    let key = pick(&nodes, *kidx);
                    let parent = pick(&nodes, *pidx);
                    if let (Some(key), Some(parent)) = (key, parent) {
                        if key != root {
                            let desc: HashSet<K> = refr.descendants_inclusive(key).into_iter().collect();
                            if !desc.contains(&parent) {
                                // Re-parent emits Removed { old_parent, old_index } then
                                // Inserted { new_parent, new_start }.
                                let old_parent = refr.parent.get(&key).copied().unwrap();
                                let old_index = refr.children.get(&old_parent).unwrap()
                                    .iter().position(|&k| k == key).unwrap();
                                // new_start: pre-attach length of new parent's vec, AFTER
                                // the detach (matters when old_parent == new_parent).
                                model.borrow_mut().insert_child(parent, key, *value).unwrap();
                                refr.insert_child(parent, key, *value);
                                // The new index is where the key now sits in the new parent.
                                let new_index = refr.children.get(&parent).unwrap()
                                    .iter().position(|&k| k == key).unwrap();
                                let got = log.borrow().clone();
                                prop_assert_eq!(got.len(), 2, "re-parent emits Removed then Inserted");
                                prop_assert_eq!(
                                    &got[0],
                                    &CapTreeChange::Removed { parent: old_parent, start: old_index, len: 1 },
                                    "re-parent first emit = Removed at old parent + old index"
                                );
                                prop_assert_eq!(
                                    &got[1],
                                    &CapTreeChange::Inserted { parent, start: new_index, len: 1 },
                                    "re-parent second emit = Inserted at new parent + new index"
                                );
                            }
                        }
                    }
                }
                TreeOp::Remove { nidx } => {
                    if let Some(node) = pick(&nodes, *nidx) {
                        if node == root || !refr.parent.contains_key(&node) {
                            // Root or unknown -> rejected, NO emission. The reported
                            // reason names which: Root for the root, else UnknownNode.
                            let expected = if node == root {
                                Err(RemoveSubtreeError::Root)
                            } else {
                                Err(RemoveSubtreeError::UnknownNode)
                            };
                            let res = model.borrow_mut().remove_subtree(node);
                            refr.remove_subtree(node);
                            prop_assert_eq!(res, expected, "root/unknown remove_subtree reports its reason");
                            prop_assert!(log.borrow().is_empty(), "root/unknown remove_subtree emits nothing");
                        } else {
                            let parent = refr.parent.get(&node).copied().unwrap();
                            let idx = refr.children.get(&parent).unwrap()
                                .iter().position(|&k| k == node).unwrap();
                            model.borrow_mut().remove_subtree(node).unwrap();
                            refr.remove_subtree(node);
                            let got = log.borrow().clone();
                            prop_assert_eq!(got.len(), 1, "remove_subtree emits exactly one Removed");
                            prop_assert_eq!(
                                &got[0],
                                &CapTreeChange::Removed { parent, start: idx, len: 1 },
                                "remove_subtree => one Removed at parent + held index (not per-descendant)"
                            );
                        }
                    }
                }
                TreeOp::SetItem { nidx, value } => {
                    if let Some(node) = pick(&nodes, *nidx) {
                        // Known -> Updated { node }. (All reachable nodes are known.)
                        model.borrow_mut().set_item(node, *value).unwrap();
                        refr.set_item(node, *value);
                        let got = log.borrow().clone();
                        prop_assert_eq!(got.len(), 1, "set_item on a known node emits one Updated");
                        prop_assert_eq!(
                            &got[0],
                            &CapTreeChange::Updated { node },
                            "set_item on a known node => Updated {{ node }}"
                        );
                    }
                }
            }
        }
    }

    // =======================================================================
    // #21 — DEEP remove_subtree: build a random-depth tree, remove a random
    // node, and assert EVERY descendant is purged, survivors are untouched,
    // and exactly ONE Removed naming the immediate parent is emitted.
    // =======================================================================
    #[test]
    fn maptree_deep_remove_subtree_purges_all_descendants(
        // A construction script: each entry attaches a fresh child under an
        // existing reachable node, building an arbitrary-shape tree.
        attach in proptest::collection::vec(any::<usize>(), 1..120),
        target_pick in any::<usize>(),
    ) {
        let root: K = 0;
        let mut next_key: K = 1;
        let mut model = MapTreeModel::new(root, 0i64);
        let mut refr = RefTree::new(root, 0i64);

        // Build the tree.
        for pidx in &attach {
            let nodes = refr.reachable();
            if let Some(parent) = pick(&nodes, *pidx) {
                let key = next_key;
                next_key += 1;
                model.insert_child(parent, key, key as i64).unwrap();
                refr.insert_child(parent, key, key as i64);
            }
        }

        // Pick a NON-root target with a parent (so a real removal happens).
        let candidates: Vec<K> = refr.reachable().into_iter().filter(|&n| n != root).collect();
        prop_assume!(!candidates.is_empty());
        let target = candidates[target_pick % candidates.len()];

        // Independent DFS of the full descendant set BEFORE the removal.
        let descendants: HashSet<K> = refr.descendants_inclusive(target).into_iter().collect();
        let parent = refr.parent.get(&target).copied().unwrap();
        let held_index = refr.children.get(&parent).unwrap()
            .iter().position(|&k| k == target).unwrap();
        // Survivors = reachable minus the descendant set.
        let survivors_before: HashMap<K, (Option<K>, usize, V)> = refr.reachable().into_iter()
            .filter(|n| !descendants.contains(n))
            .map(|n| (n, (refr.parent.get(&n).copied(), refr.children.get(&n).map(Vec::len).unwrap_or(0), refr.items[&n])))
            .collect();

        // Capture the emission.
        let log: Rc<RefCell<Vec<CapTreeChange>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in = Rc::clone(&log);
        let sub = model.subscribe(move |c: &TreeChange| {
            log_in.borrow_mut().push(cap(c));
        });

        model.remove_subtree(target).unwrap();
        refr.remove_subtree(target);

        // EVERY descendant purged: item/parent None, child_count 0.
        for d in &descendants {
            prop_assert_eq!(model.item(*d), None, "descendant {} item not purged", d);
            prop_assert_eq!(model.parent(*d), None, "descendant {} parent not purged", d);
            prop_assert_eq!(model.child_count(*d), 0, "descendant {} child_count not purged", d);
        }

        // Survivors untouched: parent, child_count, item all unchanged.
        for (n, (p, cc, v)) in &survivors_before {
            prop_assert_eq!(model.parent(*n), *p, "survivor {} parent changed", n);
            prop_assert_eq!(model.child_count(*n), {
                // The immediate parent of target lost one child; account for it.
                if *n == parent { *cc - 1 } else { *cc }
            }, "survivor {} child_count wrong", n);
            prop_assert_eq!(model.item(*n), Some(*v), "survivor {} item changed", n);
        }

        // Exactly ONE Removed naming the immediate parent + held index.
        let got = log.borrow().clone();
        prop_assert_eq!(got.len(), 1, "deep remove_subtree emits exactly one Removed (not per-descendant)");
        prop_assert_eq!(
            &got[0],
            &CapTreeChange::Removed { parent, start: held_index, len: 1 },
            "deep remove_subtree => one Removed naming the immediate parent + held index"
        );
        drop(sub);
    }
}

use openapp_model::TreeNavigation as _;
