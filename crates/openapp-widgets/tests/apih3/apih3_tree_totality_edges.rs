//! api-harden Wave 3 — **`Tree` select/expand/toggle/collapse totality EDGES**
//! (fills AROUND the Wave-2 `apih_tree_totality.rs`, never over it).
//!
//! Wave-2 pinned the unknown-id panic path (`expand`/`toggle`/`select` on an id
//! absent from the forest is a total no-op) plus the valid-but-collapsed
//! discriminators. It did NOT exercise the remaining totality edges this
//! region owns:
//!
//! - **`collapse` of an unknown id** — a pure `HashSet::remove`, documented as
//!   always total; pinned here so a future "validate before collapse" refactor
//!   that made it partial (or fired a phantom) would RED.
//! - **`toggle` round-trip on a VALID id** — collapsed → expand (fires) →
//!   collapse (no fire) → expand (fires again): the expand/collapse state
//!   machine, and the `on_expand`-fires-only-on-the-collapsed→expanded-edge
//!   contract across repeated toggles.
//! - **already-expanded `expand`** — a no-op that must NOT double-fire.
//! - **root-id ops + a leaf-only (childless) root** — the minimal forest edge:
//!   `expand(root)` on a childless root is a VALID op (membership, not
//!   child-count, is the gate) and still fires + inserts.
//! - **`select(None)`** — always clears a prior valid selection.
//! - **a phantom/stale id pre-seeded into an EXTERNAL `.expanded(signal)` set**
//!   (the "stale id after a model swap" analog — the tree captures its model at
//!   construction, so the realistic stale-id vector is a caller-owned expanded
//!   `Signal` holding an id that names no live node): `walk_visible` must
//!   ignore it (never visit it, never panic) and the visible-row count must be
//!   exactly the live rows.
//!
//! Observables are REAL: the live `expanded_signal()` / `selected_signal()`
//! sets read back, a shared `on_*` fire counter, and the `walk_visible`
//! traversal output — never a source string. A panicking op FAILS the test
//! because `on_main` `resume_unwind`s a worker panic into the test thread.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use openapp_signals::{Signal, SignalRuntime};
use openapp_widgets::{Tree, TreeNode, TreeNodeId};

/// Owner ruling #1: expansion is STATE (`expanded_signal`). Log every
/// collapsed→expanded edge with an effect (registration run skipped) — the
/// reactive successor of the old `on_expand` fire counter.
fn watch_expands(
    expanded: &openapp_signals::ReadSignal<HashSet<TreeNodeId>>,
) -> Rc<RefCell<Vec<TreeNodeId>>> {
    let log: Rc<RefCell<Vec<TreeNodeId>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    let expanded = expanded.clone();
    let seen: RefCell<HashSet<TreeNodeId>> = RefCell::new(expanded.peek());
    openapp_signals::effect(move || {
        let now = expanded.get();
        for id in now.difference(&seen.borrow()) {
            sink.borrow_mut().push(*id);
        }
        *seen.borrow_mut() = now;
    });
    log
}

// ─── §43 forest:  root ── a ── a1 ;  root ── b ──────────────────────────────

struct SpecNode {
    name: String,
    kids: Vec<SpecNode>,
}
impl SpecNode {
    fn leaf(name: &str) -> Self {
        Self {
            name: name.into(),
            kids: vec![],
        }
    }
    fn branch(name: &str, kids: Vec<SpecNode>) -> Self {
        Self {
            name: name.into(),
            kids,
        }
    }
}
impl TreeNode for SpecNode {
    fn label(&self) -> &str {
        &self.name
    }
    fn children(&self) -> &[Self] {
        &self.kids
    }
    fn id(&self) -> TreeNodeId {
        TreeNodeId::from_hash(&self.name)
    }
}

fn forest() -> SpecNode {
    SpecNode::branch(
        "root",
        vec![
            SpecNode::branch("a", vec![SpecNode::leaf("a1")]),
            SpecNode::leaf("b"),
        ],
    )
}

fn nid(name: &str) -> TreeNodeId {
    TreeNodeId::from_hash(&name.to_string())
}

fn bogus() -> TreeNodeId {
    TreeNodeId::from_raw(9_999_999)
}

// ─────────────────────────────────────────────────────────────────────────
// collapse totality
// ─────────────────────────────────────────────────────────────────────────

/// `collapse` of an unknown id is a total no-op: it removes nothing, leaves the
/// expanded set unchanged, and cannot fire any handler (`collapse` has none).
#[test]
fn collapse_unknown_id_is_total_noop() {
    let (len_after, still_has_root) = on_main(|| {
        let t = Tree::from_root(forest());
        t.expand(nid("root")); // land a real expansion first
        SignalRuntime::flush();
        t.collapse(bogus()); // must not disturb it / must not panic
        SignalRuntime::flush();
        let set = t.expanded_signal().get();
        (set.len(), set.contains(&nid("root")))
    });
    assert_eq!(
        len_after, 1,
        "collapse(unknown) must remove nothing — the one real expansion stays"
    );
    assert!(
        still_has_root,
        "collapse(unknown) must leave the valid root expansion intact"
    );
}

/// `collapse` of a VALID expanded id removes exactly it.
#[test]
fn collapse_valid_id_removes_it() {
    let contains_root = on_main(|| {
        let t = Tree::from_root(forest());
        t.expand(nid("root"));
        SignalRuntime::flush();
        t.collapse(nid("root"));
        SignalRuntime::flush();
        t.expanded_signal().get().contains(&nid("root"))
    });
    assert!(
        !contains_root,
        "collapse(root) must remove root from the expanded set"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// toggle round-trip + fire-on-edge contract
// ─────────────────────────────────────────────────────────────────────────

/// A `toggle` round-trip on a valid id: expand (fires) → collapse (no fire) →
/// expand (fires again). `on_expand` fires ONLY on the collapsed→expanded edge,
/// so exactly two fires across two expand edges, and the membership flips each
/// toggle.
#[test]
fn toggle_round_trip_fires_only_on_expand_edges() {
    let (fires, memberships) = on_main(|| {
        let t = Tree::from_root(forest());
        let fired = watch_expands(&t.expanded_signal());
        let mut memberships = Vec::new();
        t.toggle(nid("a")); // collapsed → expanded (fire #1)
        SignalRuntime::flush();
        memberships.push(t.expanded_signal().get().contains(&nid("a")));
        t.toggle(nid("a")); // expanded → collapsed (NO fire)
        SignalRuntime::flush();
        memberships.push(t.expanded_signal().get().contains(&nid("a")));
        t.toggle(nid("a")); // collapsed → expanded (fire #2)
        SignalRuntime::flush();
        memberships.push(t.expanded_signal().get().contains(&nid("a")));
        let fires = fired.borrow().len() as u32;
        (fires, memberships)
    });
    assert_eq!(
        fires, 2,
        "on_expand fires only on the two collapsed→expanded edges, not the collapse"
    );
    assert_eq!(
        memberships,
        vec![true, false, true],
        "each toggle must flip the expanded-set membership"
    );
}

/// `expand` of an already-expanded id is a no-op that must NOT re-fire
/// `on_expand` (the transition already happened).
#[test]
fn expand_already_expanded_does_not_double_fire() {
    let fires = on_main(|| {
        let t = Tree::from_root(forest());
        let fired = watch_expands(&t.expanded_signal());
        t.expand(nid("a")); // fire
        SignalRuntime::flush();
        t.expand(nid("a")); // already expanded → no fire
        SignalRuntime::flush();
        t.expand(nid("a")); // still no fire
        SignalRuntime::flush();
        fired.borrow().len() as u32
    });
    assert_eq!(
        fires, 1,
        "expand fires once on the collapsed→expanded edge; repeats are inert"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// root-id + leaf-only-root edges
// ─────────────────────────────────────────────────────────────────────────

/// `expand(root)` fires once and inserts root into the expanded set.
#[test]
fn expand_root_fires_and_inserts() {
    let (fired_names, has_root) = on_main(|| {
        let t = Tree::from_root(forest());
        let names = watch_expands(&t.expanded_signal());
        t.expand(nid("root"));
        SignalRuntime::flush();
        let has = t.expanded_signal().get().contains(&nid("root"));
        let fired_names = names.borrow().clone();
        (fired_names, has)
    });
    assert_eq!(
        fired_names,
        vec![nid("root")],
        "expand(root) fires on_expand with the root node"
    );
    assert!(has_root, "expand(root) inserts root into the expanded set");
}

/// A leaf-only (childless) root is the minimal forest: `expand(root)` is a
/// VALID op — membership, not child-count, is the gate — so it still fires +
/// inserts. This is the "empty forest" totality edge (`from_root` always seeds
/// exactly one node, so a childless root is the smallest possible tree).
#[test]
fn expand_childless_root_is_valid_and_fires() {
    let (fired, has_solo) = on_main(|| {
        let t = Tree::from_root(SpecNode::leaf("solo"));
        let fired = watch_expands(&t.expanded_signal());
        t.expand(nid("solo"));
        SignalRuntime::flush();
        let fired_n = fired.borrow().len() as u32;
        let has_solo = t.expanded_signal().get().contains(&nid("solo"));
        (fired_n, has_solo)
    });
    assert_eq!(
        fired, 1,
        "expanding a childless root is valid (it is a real member) and fires"
    );
    assert!(
        has_solo,
        "a childless root still enters the expanded set on expand"
    );
}

/// `select(None)` always clears a prior valid selection (the documented
/// `select(None) always clears` contract).
#[test]
fn select_none_clears_prior_selection() {
    let cleared = on_main(|| {
        let t = Tree::from_root(forest());
        t.expand(nid("root"));
        SignalRuntime::flush();
        t.select(Some(nid("b")));
        SignalRuntime::flush();
        assert_eq!(t.selection_signal().get().first().copied(), Some(nid("b")));
        t.select(None);
        SignalRuntime::flush();
        t.selection_signal().get().first().copied().is_none()
    });
    assert!(cleared, "select(None) must clear the prior selection");
}

// ─────────────────────────────────────────────────────────────────────────
// stale/phantom id in an EXTERNAL expanded signal (model-swap analog)
// ─────────────────────────────────────────────────────────────────────────

/// A caller-owned `.expanded(signal)` set pre-seeded with a PHANTOM id (naming
/// no live node) plus the real root: `walk_visible` must ignore the phantom
/// (never visit it, never panic) and enumerate exactly the live visible rows
/// (root + its two children a, b — a1 stays hidden because `a` is collapsed).
#[test]
fn phantom_id_in_external_expanded_signal_is_ignored_by_walk() {
    let (visited, count) = on_main(|| {
        let mut seed: HashSet<TreeNodeId> = HashSet::new();
        seed.insert(nid("root"));
        seed.insert(bogus()); // stale/phantom — names no live node
        let expanded = Signal::new(seed);
        let t = Tree::from_root(forest()).expanded(expanded);

        let visited: Rc<RefCell<Vec<TreeNodeId>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = visited.clone();
        // walk_visible must not panic over the phantom-bearing expanded set.
        let count = t.walk_visible(|_depth, id| sink.borrow_mut().push(id));
        let visited_ids = visited.borrow().clone();
        (visited_ids, count)
    });

    assert!(
        !visited.contains(&bogus()),
        "the phantom id must never be visited by the traversal"
    );
    assert_eq!(
        count, 3,
        "exactly the live visible rows (root, a, b) are walked; a1 stays hidden \
         (a is collapsed), and the phantom contributes nothing"
    );
    assert!(
        visited.contains(&nid("root"))
            && visited.contains(&nid("a"))
            && visited.contains(&nid("b")),
        "the live visible rows must all be walked; got {visited:?}"
    );
}
