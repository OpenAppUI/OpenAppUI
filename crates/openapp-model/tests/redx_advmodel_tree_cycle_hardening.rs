//! RED witnesses — `MapTreeModel::insert_child` accepts structure-destroying
//! inputs, and the damage is **unrecoverable through the public API**.
//!
//! `insert_child(parent, key, value)` re-parents `key` under `parent` with no
//! ancestry check of any kind. It already knows how to reject a bad input — case
//! 3 no-ops on a `parent` with no `items` entry — so rejecting a cycle is the
//! same shape, not a new mechanism.
//!
//! Three inputs, all accepted:
//!
//! | call | result |
//! |---|---|
//! | `insert_child(1, 1, _)` | node 1 becomes its own parent AND its own child |
//! | `insert_child(2, 1, _)` where 2 is 1's descendant | a 2-cycle |
//! | `insert_child(1, 0, _)` where 0 is the root | the **root** gains a parent |
//!
//! Consequences, measured:
//!
//! * `remove_subtree` on any of the three **never returns** — its DFS
//!   (`map_tree_model.rs:308`) pushes into an unbounded `to_remove` with no
//!   visited set, so it is an infinite loop with unbounded allocation. All three
//!   subprocess probes hit a 12 s timeout.
//! * The canonical tree-view ancestor walk (`while let Some(p) = t.parent(cur)`,
//!   used to compute indent depth) exceeded 1e8 steps without terminating.
//! * The root case additionally breaks an invariant that carries **no** caller
//!   carve-out: `MapTreeModel::new` documents "The root key has **no**
//!   `parent_index` entry, so `parent(root)` is `None`". After the call
//!   `parent(root) == Some(1)`, `child(1, 0) == Some(root)`, and `items[root]` is
//!   silently overwritten. Only one `Inserted` is emitted (no paired `Removed`,
//!   since the root had no old parent), so a view is told "the root was inserted
//!   under node 1" while still rendering it as the root — it renders the root
//!   twice.
//! * `remove_subtree(root)` early-returns on `node == self.root`
//!   (`map_tree_model.rs:293`), so **there is no public call that can detach the
//!   root again**. The tree is permanently corrupt.
//!
//! The module doc acknowledges one of these ("this method does not defend against
//! a caller creating a cycle by re-parenting a node under its own descendant —
//! that is a caller contract"). Per owner direction, a documented caller contract
//! does not discharge the obligation: a public entry point must be hardened
//! against bad input. And the self-parent and root cases are not that documented
//! case at all.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

// Port to sniff: tree navigation (root / child / child_count) moved onto the
// shared `TreeNavigation` trait (45762288c).
use openapp_model::{InsertChildError, MapTreeModel, TreeChange, TreeModel, TreeNavigation};

// ───────────────────────────── child-probe plumbing ──────────────────────────

/// Re-exec this binary with `OA_TREE_PROBE=<name>`, killing it after `timeout`.
/// Returns `true` when the child ran to completion.
fn child_completes(name: &str, timeout: Duration) -> bool {
    let exe = std::env::current_exe().expect("current_exe");
    let mut child = Command::new(exe)
        .args(["cycle_probe_child", "--exact", "--nocapture"])
        .env("OA_TREE_PROBE", name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn child probe");
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("try_wait") {
            return status.success();
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The child half. A no-op unless `OA_TREE_PROBE` is set. It probes SURVIVAL
/// only (the bad call returns instead of looping or aborting); each call's
/// outcome is irrelevant here — D-1 .. D-3 below pin the exact refusals — so
/// the probe discards the Results.
#[test]
fn cycle_probe_child() {
    let Ok(which) = std::env::var("OA_TREE_PROBE") else {
        return;
    };
    let mut t: MapTreeModel<u64, &str> = MapTreeModel::new(0, "root");
    t.insert_child(0, 1, "a").unwrap();
    match which.as_str() {
        "self_parent" => {
            let _ = t.insert_child(1, 1, "a-self");
            let _ = t.remove_subtree(1);
        }
        "descendant_cycle" => {
            let _ = t.insert_child(1, 2, "b");
            let _ = t.insert_child(2, 1, "a-moved");
            let _ = t.remove_subtree(2);
        }
        "root_reparent" => {
            let _ = t.insert_child(1, 0, "root-moved");
            let _ = t.remove_subtree(1);
        }
        other => panic!("unknown probe {other}"),
    }
    println!("SURVIVED {which}");
}

// ───────── D-1 .. D-3: the bad input must be rejected at the door ────────────

/// **RED (D-1).** A node cannot be its own parent. `insert_child(1, 1, _)` must
/// be a no-op (the shape case 3 already uses for a bad `parent`).
#[test]
fn d1_self_parent_must_be_rejected() {
    let mut t: MapTreeModel<u64, &str> = MapTreeModel::new(0, "root");
    t.insert_child(0, 1, "a").unwrap();

    let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let l2 = Rc::clone(&log);
    let _sub = t.subscribe(move |c: &TreeChange| {
        l2.borrow_mut().push(format!("{c:?}"));
    });

    assert_eq!(
        t.insert_child(1, 1, "a-self"),
        Err(InsertChildError::SelfParent),
        "a self-parent insert must be rejected as SelfParent"
    );

    assert_eq!(
        t.parent(1),
        Some(0),
        "node 1 must still be parented by the root, not by itself"
    );
    assert_eq!(
        t.child_count(1),
        0,
        "node 1 must not have become its own child (child(1,0) = {:?})",
        t.child(1, 0)
    );
    assert_eq!(
        t.child_count(0),
        1,
        "the root must not have lost node 1 to a self-parent"
    );
    assert!(
        log.borrow().is_empty(),
        "a rejected input must emit nothing; emitted {:?}",
        log.borrow()
    );
}

/// **RED (D-2).** Re-parenting a node under its own descendant must be rejected.
#[test]
fn d2_reparent_under_own_descendant_must_be_rejected() {
    let mut t: MapTreeModel<u64, &str> = MapTreeModel::new(0, "root");
    t.insert_child(0, 1, "a").unwrap();
    t.insert_child(1, 2, "b").unwrap();

    assert_eq!(
        t.insert_child(2, 1, "a-moved"), // 2 is 1's own child
        Err(InsertChildError::AncestorCycle),
        "re-parenting a node under its own descendant must be rejected as AncestorCycle"
    );

    assert_eq!(
        t.parent(1),
        Some(0),
        "node 1 must still hang off the root, not off its own descendant 2"
    );
    assert_eq!(t.parent(2), Some(1), "node 2 must still hang off node 1");
    // Prove acyclicity by walking to the root from every node in bounded steps.
    for start in [0u64, 1, 2] {
        let mut cur = start;
        let mut steps = 0usize;
        while let Some(p) = t.parent(cur) {
            cur = p;
            steps += 1;
            assert!(
                steps <= 8,
                "the ancestor walk from {start} did not reach the root in 8 steps \
                 — the tree contains a cycle"
            );
        }
        assert_eq!(cur, t.root(), "every node must walk up to the root");
    }
}

/// **RED (D-3).** The root must not be re-parentable — `new` documents
/// `parent(root) == None`, and `remove_subtree(root)` early-returns, so accepting
/// this leaves no public way to undo it.
#[test]
fn d3_root_must_not_be_reparentable() {
    let mut t: MapTreeModel<u64, &str> = MapTreeModel::new(0, "root");
    t.insert_child(0, 1, "a").unwrap();

    let log: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let l2 = Rc::clone(&log);
    let _sub = t.subscribe(move |c: &TreeChange| {
        l2.borrow_mut().push(format!("{c:?}"));
    });

    assert_eq!(
        t.insert_child(1, 0, "root-moved"),
        Err(InsertChildError::RootReparent),
        "re-parenting the root must be rejected as RootReparent"
    );

    assert_eq!(
        t.parent(t.root()),
        None,
        "MapTreeModel::new documents that the root has no parent_index entry, so \
         parent(root) is None; emitted {:?}",
        log.borrow()
    );
    assert_eq!(
        t.child_count(1),
        0,
        "the root must not appear as a child of node 1 (child(1,0) = {:?}) — a \
         view would render the root twice",
        t.child(1, 0)
    );
    assert_eq!(
        t.item(0),
        Some("root"),
        "a rejected insert must not silently overwrite the root's item"
    );
}

// ───────── D-4: defense in depth — the DFS must terminate regardless ──────────

/// **RED (D-4).** Even if a cycle exists, `remove_subtree`'s DFS must terminate.
/// It has no visited set, so it loops forever pushing into `to_remove`.
///
/// Each case runs in a child process killed after 12 s, so a hang cannot wedge
/// the suite. At HEAD all three time out.
#[test]
fn d4_remove_subtree_must_terminate_on_a_cyclic_tree() {
    let timeout = Duration::from_secs(12);
    let mut hung = Vec::new();
    for name in ["self_parent", "descendant_cycle", "root_reparent"] {
        if !child_completes(name, timeout) {
            hung.push(name);
        }
    }
    assert!(
        hung.is_empty(),
        "remove_subtree never returned for {hung:?} — the DFS at \
         map_tree_model.rs:308 has no visited set, so a cyclic tree is an \
         infinite loop with unbounded Vec growth (hang, then OOM)"
    );
}

/// **RED (D-5).** The canonical tree-view ancestor walk must terminate. This is
/// the consumer-side consequence: every tree view computes indent depth this way.
#[test]
fn d5_ancestor_walk_must_terminate() {
    let mut t: MapTreeModel<u64, &str> = MapTreeModel::new(0, "root");
    t.insert_child(0, 1, "a").unwrap();
    t.insert_child(1, 2, "b").unwrap();
    assert_eq!(
        t.insert_child(2, 1, "a-moved"),
        Err(InsertChildError::AncestorCycle),
        "the cycle-building re-parent is rejected, so the ancestor walk stays finite"
    );

    let mut depth = 0usize;
    let mut cur = 2u64;
    while let Some(p) = t.parent(cur) {
        cur = p;
        depth += 1;
        if depth > 10_000 {
            panic!(
                "the indent-depth walk from node 2 exceeded 10_000 steps without \
                 reaching the root — insert_child built a cycle, so every tree \
                 view that computes depth by chasing parent() hangs"
            );
        }
    }
    assert_eq!(cur, t.root(), "the walk must land on the root");
}
