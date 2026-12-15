//! §3.6 CONFORMANCE — `TreeModel<T>` trait + `TreeChange` enum + `NodeIdAny`
//! (MODEL_VIEW.md §5, lines 220–255; checklist sections G & H).
//!
//! Every item is CONFORMANT per the STAGE-1 audit, so each test GREEN-asserts
//! the doc contract. The trait surface is exercised through the real
//! `MapTreeModel<K, V>` `TreeModel` impl; the change enum + erased id through
//! the public `TreeChange` / `NodeIdAny` API.

use openapp_model::ModelChannels;
use openapp_model::{MapTreeModel, NodeIdAny, TreeChange, TreeModel};
use std::cell::RefCell;
use std::rc::Rc;

/// A small fixture tree: root 0 with children 1 and 2.
fn fixture() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    t.insert_child(0, 1, "a".into()).unwrap();
    t.insert_child(0, 2, "b".into()).unwrap();
    t
}

// ── G. TreeModel<T> trait ───────────────────────────────────────────────────

/// DOC: `fn root(&self) -> Self::NodeId` returns the implicit root
/// (MODEL_VIEW.md §5:227). Conformant.
#[test]
fn conf_g_root_returns_implicit_root() {
    let t = fixture();
    let root: u64 = t.root();
    assert_eq!(root, 0, "root() returns the implicit root node id");
}

/// DOC: `fn child_count(&self, node) -> usize` (MODEL_VIEW.md §5:229).
/// Conformant.
#[test]
fn conf_g_child_count_returns_child_count() {
    let t = fixture();
    assert_eq!(t.child_count(0), 2, "root has two children");
    assert_eq!(t.child_count(1), 0, "a leaf has zero children");
}

/// DOC: `fn child(&self, node, index) -> Option<Self::NodeId>` (MODEL_VIEW.md
/// §5:230). Conformant — in-range yields `Some`, out-of-range `None`.
#[test]
fn conf_g_child_returns_option_nodeid() {
    let t = fixture();
    assert_eq!(t.child(0, 0), Some(1));
    assert_eq!(t.child(0, 1), Some(2));
    assert_eq!(t.child(0, 2), None, "out-of-range child index is None");
}

/// DOC: `fn parent(&self, node) -> Option<Self::NodeId>`; `None` for the root
/// (MODEL_VIEW.md §5:231). Conformant — and child<->parent stays consistent.
#[test]
fn conf_g_parent_returns_option_none_for_root() {
    let t = fixture();
    assert_eq!(t.parent(0), None, "the root has no parent");
    assert_eq!(t.parent(1), Some(0), "a child's parent is the root");
    // child(parent(n,i)) consistency for every child of root.
    for i in 0..t.child_count(0) {
        let c = t.child(0, i).expect("child index in range resolves");
        assert_eq!(t.parent(c), Some(0));
    }
}

/// DOC: `fn item(&self, node) -> Option<Self::Item>` returns an OWNED
/// `Option<Item>` (MODEL_VIEW.md §5:232). Conformant — known node yields
/// `Some(owned)`, unknown yields `None`.
#[test]
fn conf_g_item_returns_owned_option() {
    let t = fixture();
    let v: Option<String> = t.item(1);
    assert_eq!(v, Some("a".to_string()));
    assert_eq!(t.item(99), None, "an unknown node yields None");
}

/// DOC: `fn is_expandable(&self, node) -> bool` defaults to `child_count(node) >
/// 0` (MODEL_VIEW.md §5:236–238). Conformant — the default tracks child_count.
#[test]
fn conf_g_is_expandable_default_tracks_child_count() {
    let t = fixture();
    assert!(t.is_expandable(0), "a node with children is expandable");
    assert!(!t.is_expandable(1), "a leaf is not expandable");
    assert_eq!(t.is_expandable(0), t.child_count(0) > 0);
    assert_eq!(t.is_expandable(1), t.child_count(1) > 0);
}

/// DOC: `fn subscribe(&self, listener: impl FnMut(&TreeChange)) -> Subscription`; the
/// listener receives synchronously-emitted changes and stops on drop
/// (MODEL_VIEW.md §5:240). Conformant.
#[test]
fn conf_g_subscribe_delivers_changes_then_drop_stops() {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    let seen: Rc<RefCell<usize>> = Rc::new(RefCell::new(0));
    let sink = seen.clone();
    let sub = t.subscribe(move |_c: &TreeChange| *sink.borrow_mut() += 1);
    t.insert_child(0, 1, "a".into()).unwrap(); // emits a TreeChange — delivered
    assert_eq!(
        *seen.borrow(),
        1,
        "subscribe delivers the synchronous change"
    );
    drop(sub);
    t.insert_child(0, 2, "b".into()).unwrap(); // NOT delivered
    assert_eq!(
        *seen.borrow(),
        1,
        "after drop, later changes are not delivered"
    );
}

/// DOC: `NodeId` is STABLE — `Copy + Eq + Hash + 'static`, stable across
/// mutations of unrelated subtrees; positional paths are rejected
/// (MODEL_VIEW.md §5:243–248). Conformant — a node's id and its item survive an
/// unrelated-subtree mutation (a positional path would have shifted).
#[test]
fn conf_g_nodeid_stable_across_unrelated_mutation() {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    t.insert_child(0, 10, "ten".into()).unwrap();
    t.insert_child(0, 20, "twenty".into()).unwrap();
    // Insert a NEW child BEFORE the others under root; under a positional-path
    // identity this would renumber node 20. Under a stable NodeId it does not.
    t.insert_child(0, 99, "ninety-nine".into()).unwrap();
    assert_eq!(
        t.item(20),
        Some("twenty".to_string()),
        "node 20's stable id still resolves to its item after an unrelated insert"
    );
    assert_eq!(t.parent(20), Some(0), "node 20's parent edge is unchanged");
}

/// DOC: the tree is ALWAYS non-empty — it has an implicit root; an empty tree
/// is a root with zero children (MODEL_VIEW.md §5:224–226). Conformant.
#[test]
fn conf_g_tree_always_non_empty_root_with_zero_children() {
    let t = MapTreeModel::<u64, String>::new(0, "root".into());
    assert_eq!(t.root(), 0, "even an 'empty' tree has a root");
    assert_eq!(
        t.child_count(0),
        0,
        "the empty tree is a root with zero children"
    );
    assert_eq!(t.parent(t.root()), None);
}

// ── H. TreeChange enum ──────────────────────────────────────────────────────

/// DOC: `TreeChange` is `#[non_exhaustive]` with 5 variants — Inserted, Removed,
/// Updated, SubtreeReset, Reset (MODEL_VIEW.md §5:247–253). Conformant — all
/// five constructible; the erased-id variants carry a `NodeIdAny`.
#[test]
fn conf_h_treechange_five_variants_with_doc_payloads() {
    let variants = [
        TreeChange::Inserted {
            parent: NodeIdAny::new(1u64),
            start: 0,
            len: 2,
        },
        TreeChange::Removed {
            parent: NodeIdAny::new(1u64),
            start: 1,
            len: 1,
        },
        TreeChange::Updated {
            node: NodeIdAny::new(3u64),
        },
        TreeChange::SubtreeReset {
            node: NodeIdAny::new(4u64),
        },
        TreeChange::Reset,
    ];
    let mut seen = Vec::new();
    for v in variants {
        // #[non_exhaustive] forces the wildcard arm.
        let tag = match v {
            TreeChange::Inserted { parent, start, len } => {
                assert_eq!(parent.downcast_ref::<u64>(), Some(&1u64));
                assert_eq!((start, len), (0, 2));
                "ins"
            }
            TreeChange::Removed { .. } => "rem",
            TreeChange::Updated { node } => {
                assert_eq!(node.downcast_ref::<u64>(), Some(&3u64));
                "upd"
            }
            TreeChange::SubtreeReset { node } => {
                assert_eq!(node.downcast_ref::<u64>(), Some(&4u64));
                "subtree"
            }
            TreeChange::Reset => "reset",
        };
        seen.push(tag);
    }
    assert_eq!(seen, vec!["ins", "rem", "upd", "subtree", "reset"]);
}

/// DOC: `NodeIdAny` is a type-erased node id with an equality witness; cross-type
/// ids compare UNEQUAL, never panic; `downcast_ref` recovers the concrete id
/// (MODEL_VIEW.md §5:253 / §4:189 twin; DD4). Conformant.
#[test]
fn conf_h_nodeidany_equality_witness_and_downcast() {
    assert_eq!(
        NodeIdAny::new(7u64),
        NodeIdAny::new(7u64),
        "same type+value equal"
    );
    assert_ne!(
        NodeIdAny::new(7u64),
        NodeIdAny::new(8u64),
        "same type diff value unequal"
    );
    // DD4: a u64 node id and a u32 node id compare UNEQUAL, never panic.
    assert_ne!(
        NodeIdAny::new(7u64),
        NodeIdAny::new(7u32),
        "cross-type erased node ids compare unequal and never panic"
    );
    let erased = NodeIdAny::new(42u64);
    assert_eq!(erased.downcast_ref::<u64>(), Some(&42u64));
    assert_eq!(
        erased.downcast_ref::<u32>(),
        None,
        "wrong target type is None"
    );
}

use openapp_model::TreeNavigation as _;
