//! **The stock tree model moves, and never closes a cycle** (card `w6-07a`).
//!
//! `MapTreeModel` implements the opt-in `MovableTreeModel`: `move_node(node,
//! parent, index)` detaches `node` WITH its subtree and attaches it as child
//! number `index` (its final position) of `parent`, emitting `Removed` at the
//! old parent and then `Inserted` at the new one through its one publisher —
//! so the tracked reads are invalidated by the same call. `can_move` refuses
//! exactly what `move_node` would not commit (the root, an unknown node or
//! parent, a cycle, an index past the end); a refused or same-slot move
//! changes nothing and emits nothing.
//!
//! w7-19: `move_node` returns `Result<(), MoveRefused>` naming the rule a
//! refused move broke (Root, UnknownNode, UnknownParent, Cycle, IndexPastEnd);
//! a same-slot move is `Ok(())`.
//!
//! The same cycle rule now hardens `insert_child`'s re-parent path, which used
//! to leave it to the caller ("a caller contract"): re-parenting a node under
//! itself or its own descendant, or the root under anything, is refused with a
//! typed `InsertChildError` and changes nothing. Before w6-07a both closed a
//! cycle.
//!
//! The all-pairs invariant (`parent(child(n, i)) == Some(n)` for every
//! reachable node, and every node in exactly one child vec) is swept after
//! every call.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use openapp_model::{
    InsertChildError, MapTreeModel, MovableTreeModel, MoveRefused, Subscription, TreeChange,
    TreeModel, TreeNavigation,
};

#[derive(Debug, PartialEq, Clone)]
enum Seen {
    Inserted { parent: u64, start: usize },
    Removed { parent: u64, start: usize },
    Other,
}

fn record(tree: &MapTreeModel<u64, &'static str>) -> (Rc<RefCell<Vec<Seen>>>, Subscription) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&log);
    let sub = tree.subscribe(move |c: &TreeChange| {
        let seen = match c {
            TreeChange::Inserted {
                parent,
                start,
                len: 1,
            } => Seen::Inserted {
                parent: *parent.downcast_ref::<u64>().expect("u64 id"),
                start: *start,
            },
            TreeChange::Removed {
                parent,
                start,
                len: 1,
            } => Seen::Removed {
                parent: *parent.downcast_ref::<u64>().expect("u64 id"),
                start: *start,
            },
            _ => Seen::Other,
        };
        sink.borrow_mut().push(seen);
    });
    (log, sub)
}

/// root 0 → [1, 2, 3]; 1 → [10, 11]; 10 → [100].
fn fixture() -> MapTreeModel<u64, &'static str> {
    let mut t = MapTreeModel::new(0, "root");
    for (parent, key, label) in [
        (0, 1, "a"),
        (0, 2, "b"),
        (0, 3, "c"),
        (1, 10, "a0"),
        (1, 11, "a1"),
        (10, 100, "a00"),
    ] {
        t.insert_child(parent, key, label)
            .expect("the fixture inserts fresh keys under known parents");
    }
    t
}

fn children(t: &MapTreeModel<u64, &'static str>, n: u64) -> Vec<u64> {
    (0..t.child_count(n))
        .filter_map(|i| t.child(n, i))
        .collect()
}

/// The all-pairs invariant, as a list of violations.
fn sweep(t: &MapTreeModel<u64, &'static str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: HashMap<u64, usize> = HashMap::new();
    let mut stack = vec![t.root()];
    let mut visited = HashSet::new();
    while let Some(n) = stack.pop() {
        if !visited.insert(n) {
            out.push(format!(
                "node {n} reached twice — a cycle or a double parent"
            ));
            continue;
        }
        for c in children(t, n) {
            *seen.entry(c).or_default() += 1;
            if t.parent(c) != Some(n) {
                out.push(format!("child {c} of {n} reports parent {:?}", t.parent(c)));
            }
            stack.push(c);
        }
    }
    for (k, n) in seen {
        if n != 1 {
            out.push(format!("node {k} sits in {n} child vecs"));
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=the stock model moves a node with its subtree to its final index and publishes Removed then Inserted through its one publisher
#[test]
fn a_map_tree_model_moves_a_node_with_its_subtree() {
    let mut t = fixture();
    let (log, _sub) = record(&t);
    let mut failures = Vec::new();

    // Into another parent, at a middle index: 10 (with 100) → between 2 and 3.
    let before = t.reactivity().revision();
    if let Err(e) = t.move_node(10, 0, 2) {
        failures.push(format!("10 → (0, 2) was refused: {e}"));
    }
    if children(&t, 0) != [1, 2, 10, 3] || children(&t, 1) != [11] || children(&t, 10) != [100] {
        failures.push(format!(
            "10 → (0, 2): root {:?}, 1 {:?}, 10 {:?}; want [1, 2, 10, 3], [11], [100]",
            children(&t, 0),
            children(&t, 1),
            children(&t, 10)
        ));
    }
    if *log.borrow()
        != [
            Seen::Removed {
                parent: 1,
                start: 0,
            },
            Seen::Inserted {
                parent: 0,
                start: 2,
            },
        ]
    {
        failures.push(format!("10 → (0, 2) emitted {:?}", log.borrow()));
    }
    if t.reactivity().revision() == before {
        failures.push("10 → (0, 2) did not invalidate the tracked reads".into());
    }

    // Within the same parent, later → earlier and earlier → later (final index).
    log.borrow_mut().clear();
    for (node, index) in [(3, 0), (1, 3)] {
        if let Err(e) = t.move_node(node, 0, index) {
            failures.push(format!("{node} → (0, {index}) was refused: {e}"));
        }
    }
    if children(&t, 0) != [3, 2, 10, 1] {
        failures.push(format!(
            "same-parent moves: root {:?}, want [3, 2, 10, 1]",
            children(&t, 0)
        ));
    }
    if log.borrow().len() != 4 {
        failures.push(format!("two same-parent moves emitted {:?}", log.borrow()));
    }
    failures.extend(sweep(&t));
    assert!(
        failures.is_empty(),
        "[w6-07a move]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=can_move refuses exactly what move_node would not commit; a refused or same-slot move emits nothing
#[test]
fn a_refused_move_changes_nothing_and_emits_nothing() {
    let mut t = fixture();
    let (log, _sub) = record(&t);
    let mut failures = Vec::new();
    for (node, parent, index, why, rule) in [
        (0, 1, 0, "the root", MoveRefused::Root),
        (1, 1, 0, "onto itself", MoveRefused::Cycle),
        (1, 10, 0, "into its own child", MoveRefused::Cycle),
        (1, 100, 0, "into its own grandchild", MoveRefused::Cycle),
        (99, 0, 0, "an unknown node", MoveRefused::UnknownNode),
        (2, 99, 0, "an unknown parent", MoveRefused::UnknownParent),
        (2, 1, 3, "an index past the end", MoveRefused::IndexPastEnd),
        (
            2,
            0,
            3,
            "past the end of its own parent once it has left",
            MoveRefused::IndexPastEnd,
        ),
    ] {
        if t.can_move(node, parent, index) {
            failures.push(format!(
                "can_move({node}, {parent}, {index}) is true for {why}"
            ));
        }
        let got = t.move_node(node, parent, index);
        if got != Err(rule.clone()) {
            failures.push(format!("move_node({node}, {parent}, {index}) for {why} returned {got:?}, want Err({rule:?})"));
        }
    }
    if !t.can_move(2, 1, 2) || !t.can_move(2, 0, 2) {
        failures.push("can_move refused a valid move (2 → (1, 2) / (0, 2))".into());
    }
    let revision = t.reactivity().revision();
    // the slot 2 already holds — Ok, and a no-op
    if let Err(e) = t.move_node(2, 0, 1) {
        failures.push(format!("a same-slot move was refused: {e}"));
    }
    if t.reactivity().revision() != revision {
        failures.push("a same-slot move invalidated the tracked reads".into());
    }
    if !log.borrow().is_empty() {
        failures.push(format!(
            "refused / same-slot moves emitted {:?}",
            log.borrow()
        ));
    }
    if children(&t, 0) != [1, 2, 3] || children(&t, 1) != [10, 11] {
        failures.push(format!(
            "the tree changed: root {:?}, 1 {:?}",
            children(&t, 0),
            children(&t, 1)
        ));
    }
    failures.extend(sweep(&t));
    assert!(
        failures.is_empty(),
        "[w6-07a refuse]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=insert_child's re-parent refuses a cycle and the root (hardened; it used to be a caller contract)
#[test]
fn insert_child_never_closes_a_cycle() {
    let mut t = fixture();
    let (log, _sub) = record(&t);
    let mut failures = Vec::new();
    for (parent, key, label, why, rule) in [
        (
            100,
            1,
            "a again",
            "1 under its own grandchild",
            InsertChildError::AncestorCycle,
        ),
        (
            1,
            1,
            "a again",
            "1 under itself",
            InsertChildError::SelfParent,
        ),
        (
            3,
            0,
            "root again",
            "the root under a child",
            InsertChildError::RootReparent,
        ),
    ] {
        let got = t.insert_child(parent, key, label);
        if got != Err(rule) {
            failures.push(format!(
                "insert_child({parent}, {key}) for {why} returned {got:?}, want Err({rule:?})"
            ));
        }
    }
    if !log.borrow().is_empty() {
        failures.push(format!("the cyclic re-parents emitted {:?}", log.borrow()));
    }
    if t.item(1) != Some("a") || t.item(0) != Some("root") {
        failures.push(format!(
            "a refused re-parent overwrote an item: 1 {:?}, 0 {:?}",
            t.item(1),
            t.item(0)
        ));
    }
    if t.parent(0).is_some() {
        failures.push(format!("the root gained a parent {:?}", t.parent(0)));
    }
    failures.extend(sweep(&t));
    assert!(
        failures.is_empty(),
        "[w6-07a cycle]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioural; mechanism=a direct move_node onto the node's own descendant returns Err(Cycle) and the model's one publisher stays silent (w7-19 model half)
#[test]
fn a_move_onto_its_own_descendant_reports_cycle_and_publishes_nothing() {
    let mut t = fixture();
    let (log, _sub) = record(&t);
    let revision = t.reactivity().revision();
    let got = t.move_node(1, 100, 0); // 1 into its own grandchild
    assert_eq!(
        got,
        Err(MoveRefused::Cycle),
        "a move into the node's own subtree must name the cycle rule"
    );
    assert!(
        log.borrow().is_empty(),
        "a refused move published {:?}",
        log.borrow()
    );
    assert_eq!(
        t.reactivity().revision(),
        revision,
        "a refused move invalidated the tracked reads"
    );
    assert_eq!(
        children(&t, 1),
        [10, 11],
        "the refused move changed node 1's children"
    );
    assert_eq!(t.parent(1), Some(0), "the refused move re-parented node 1");
    assert!(sweep(&t).is_empty(), "{:?}", sweep(&t));
}
