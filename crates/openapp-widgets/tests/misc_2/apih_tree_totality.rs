//! **api-harden CARD-5 — `Tree::select` / `Tree::expand` totality over an
//! arbitrary `NodeId`.**
//!
//! Pre-fix, the imperative id-taking setters were partial: with an
//! `on_select` / `on_expand` handler registered, `select(Some(id))` /
//! `expand(id)` / `toggle(id)` reached `self.model.borrow().node(id).clone()`,
//! and `TreeNodeModel::node()` is `self.rows.get(&id).expect(...)` — so an id
//! not in the forest PANICKED. The panic was action-at-a-distance
//! (handler-registration-gated: with no handler the `node()` call is skipped)
//! and asymmetric with `collapse` (a pure `HashSet::remove`, always total).
//! `expand` also unconditionally inserted the bogus id into `expanded_ids`.
//!
//! # Observables (band-aid-immune)
//!
//! - **No panic.** The op runs inside `on_main`, which `resume_unwind`s a
//!   worker panic into the test thread — a panicking `expand`/`select` FAILS
//!   the test. This is the RED signal on the unfixed tree.
//! - **State not mutated.** `expanded_signal().get()` must NOT contain the
//!   unknown id after `expand`; `selected_signal().get()` must be unchanged
//!   after `select(Some(unknown))`. Read from the live Signals, never a source
//!   string.
//! - **Handler not called.** A shared counter the `on_*` handler bumps must
//!   stay `0` for an unknown id.
//! - **Valid ids still fire + mutate** — including a VALID-but-COLLAPSED id
//!   (an ancestor not expanded): membership, not visibility, is the gate, so a
//!   fix that merely checks "is this row visible" would REGRESS these and is
//!   rejected by the discriminator witnesses.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use std::cell::RefCell;
use std::rc::Rc;

use std::collections::HashSet;

use openapp_signals::SignalRuntime;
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

/// Owner ruling #1: selection is STATE (`selection_signal`). Log every
/// `Some(id)` the selection becomes (registration run skipped) — the
/// reactive successor of the old `on_select` fire counter.
fn watch_selects(
    selection: &openapp_signals::ReadSignal<openapp_model::Selection<TreeNodeId>>,
) -> Rc<RefCell<Vec<TreeNodeId>>> {
    let log: Rc<RefCell<Vec<TreeNodeId>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    let selection = selection.clone();
    let first = std::cell::Cell::new(true);
    openapp_signals::effect(move || {
        let now = selection.get().first().copied();
        if first.replace(false) {
            return;
        }
        if let Some(id) = now {
            sink.borrow_mut().push(id);
        }
    });
    log
}

// ─── Minimal §43 TreeNode forest: root ── a ── a1 ; root ── b ───────────────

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

/// ```text
/// root
/// ├─ a ── a1
/// └─ b
/// ```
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

/// An id guaranteed NOT to name any node in `forest()`.
fn bogus() -> TreeNodeId {
    TreeNodeId::from_raw(9_999_999)
}

// ─────────────────────────────────────────────────────────────────────────
// RED witnesses — unknown id must be a total no-op
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn expand_unknown_id_with_handler_is_total_noop() {
    let (fired, expanded_has_bogus, expanded_len) = on_main(|| {
        let t = Tree::from_root(forest());
        let fired = watch_expands(&t.expanded_signal());
        // Pre-condition: the bogus id is genuinely not one of the forest ids.
        assert_ne!(bogus(), nid("root"));
        assert_ne!(bogus(), nid("a"));
        assert_ne!(bogus(), nid("a1"));
        assert_ne!(bogus(), nid("b"));

        // Must NOT panic (node().expect() on an unknown id).
        t.expand(bogus());
        SignalRuntime::flush();

        let set = t.expanded_signal().get();
        (
            fired.borrow().len() as u32,
            set.contains(&bogus()),
            set.len(),
        )
    });
    assert_eq!(fired, 0, "on_expand must NOT fire for an unknown id");
    assert!(
        !expanded_has_bogus,
        "an unknown id must NOT be inserted into expanded_ids"
    );
    assert_eq!(expanded_len, 0, "expanded_ids must stay empty");
}

#[test]
fn toggle_unknown_id_with_handler_is_total_noop() {
    let (fired, expanded_len) = on_main(|| {
        let t = Tree::from_root(forest());
        let fired = watch_expands(&t.expanded_signal());
        // `toggle` shares the same `notify_expand` node() dispatch as `expand`.
        t.toggle(bogus());
        SignalRuntime::flush();
        (fired.borrow().len() as u32, t.expanded_signal().get().len())
    });
    assert_eq!(fired, 0, "toggle of an unknown id must NOT fire on_expand");
    assert_eq!(
        expanded_len, 0,
        "toggle of an unknown id must NOT insert into expanded_ids"
    );
}

#[test]
fn select_unknown_id_with_handler_is_total_noop() {
    let (fired, selected_is_none) = on_main(|| {
        let t = Tree::from_root(forest());
        let fired = watch_selects(&t.selection_signal());
        // Must NOT panic.
        t.select(Some(bogus()));
        SignalRuntime::flush();
        (
            fired.borrow().len() as u32,
            t.selection_signal().get().first().copied().is_none(),
        )
    });
    assert_eq!(fired, 0, "on_select must NOT fire for an unknown id");
    assert!(
        selected_is_none,
        "select(Some(unknown)) must NOT set selected_id to a phantom id"
    );
}

#[test]
fn select_unknown_id_does_not_clobber_a_valid_selection() {
    let (fired_names, selected_is_b) = on_main(|| {
        let t = Tree::from_root(forest());
        let names = watch_selects(&t.selection_signal());
        // Land a real selection first…
        t.expand(nid("root"));
        SignalRuntime::flush();
        t.select(Some(nid("b")));
        SignalRuntime::flush();
        // …then an unknown id must be a no-op that leaves it intact.
        t.select(Some(bogus()));
        SignalRuntime::flush();
        let sel = t.selection_signal().get().first().copied();
        (names.borrow().clone(), sel == Some(nid("b")))
    });
    assert_eq!(
        fired_names,
        vec![nid("b")],
        "on_select fires once for the valid id and NOT for the unknown one"
    );
    assert!(
        selected_is_b,
        "the unknown-id select must leave the prior valid selection intact"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Discriminators — a VALID id (even collapsed) must still fire + mutate.
// A visibility-gated fix would wrongly no-op these; membership is the gate.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn expand_valid_collapsed_id_still_fires_and_mutates() {
    let (fired_names, expanded_has_a1) = on_main(|| {
        let t = Tree::from_root(forest());
        let names = watch_expands(&t.expanded_signal());
        // `a1` is a real node, but its ancestors (root, a) are collapsed, so it
        // is NOT a visible row. Expanding it (pre-staging) is a valid op.
        t.expand(nid("a1"));
        SignalRuntime::flush();
        let set = t.expanded_signal().get();
        (names.borrow().clone(), set.contains(&nid("a1")))
    });
    assert_eq!(
        fired_names,
        vec![nid("a1")],
        "on_expand fires for a valid id even when it is collapsed out of view"
    );
    assert!(
        expanded_has_a1,
        "a valid id must be inserted into expanded_ids regardless of visibility"
    );
}

#[test]
fn select_valid_collapsed_id_still_fires_and_sets() {
    let (fired_names, selected_is_a1) = on_main(|| {
        let t = Tree::from_root(forest());
        let names = watch_selects(&t.selection_signal());
        // `a1` is real but not visible (ancestors collapsed).
        t.select(Some(nid("a1")));
        SignalRuntime::flush();
        (
            names.borrow().clone(),
            t.selection_signal().get().first().copied() == Some(nid("a1")),
        )
    });
    assert_eq!(
        fired_names,
        vec![nid("a1")],
        "on_select fires for a valid id even when collapsed out of view"
    );
    assert!(
        selected_is_a1,
        "a valid collapsed id must still become the selection"
    );
}
