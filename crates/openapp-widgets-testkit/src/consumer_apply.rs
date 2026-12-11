//! **a11y-airtight — the AccessKit consumer-apply SHIP-GATE harness.**
//!
//! Seeds a REAL `accesskit_consumer::Tree` from a self-contained full-tree
//! `TreeUpdate` (the activation snapshot `request_initial_tree` hands VoiceOver)
//! and applies subsequent INCREMENTAL updates through it, exactly as the macOS
//! `SubclassingAdapter` does for a live AT client. Two things it enforces that
//! no producer-side assertion can:
//!
//! 1. **No consumer panic.** [`ConsumerHarness::apply`] runs
//!    `Tree::update_and_process_changes` under [`std::panic::catch_unwind`], so
//!    an orphan / dangling-child in the update surfaces as a
//!    `Result::Err` the caller can assert on — reproducing the live VoiceOver
//!    process crash (`accesskit_consumer::Tree::update`, `tree.rs:307`) as a
//!    catchable test failure instead of an opaque abort.
//! 2. **Structural reachability.** Before applying, it asserts every non-root
//!    node in the update is either a child of another emitted node in the SAME
//!    update or already resident in the consumer tree (the accesskit
//!    `TreeUpdate::nodes` contract). This is a fast, legible pre-check that
//!    names the offending orphan id.
//!
//! Reusable by any `openapp-widgets` integration test: seed from a
//! `Runtime::publish_full_ax_tree` (or a hand-built full tree via
//! `openapp_widget::build_full_ax_tree_with_lookup`),
//! then feed it `Runtime::publish_ax` / `publish_ax_incremental_*` outputs.

#![allow(dead_code)]

use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// A no-op [`accesskit_consumer::TreeChangeHandler`] — the harness only cares
/// whether the apply PANICS, not which change callbacks fire.
struct NoopChanges;

impl accesskit_consumer::TreeChangeHandler for NoopChanges {
    fn node_added(&mut self, _node: &accesskit_consumer::Node) {}
    fn node_updated(
        &mut self,
        _old_node: &accesskit_consumer::Node,
        _new_node: &accesskit_consumer::Node,
    ) {
    }
    fn focus_moved(
        &mut self,
        _old_node: Option<&accesskit_consumer::Node>,
        _new_node: Option<&accesskit_consumer::Node>,
    ) {
    }
    fn node_removed(&mut self, _node: &accesskit_consumer::Node) {}
}

/// A live AccessKit consumer seeded from a full-tree snapshot, ready to apply
/// incremental updates under crash-catching.
pub struct ConsumerHarness {
    tree: accesskit_consumer::Tree,
    root: accesskit::NodeId,
    /// Every node id the consumer has been told about (union across the seed +
    /// all applied updates). A sound over-approximation of "resident in the
    /// tree" for the orphan pre-check: a node the consumer has already seen is
    /// not an orphan when re-emitted without re-listing its parent.
    resident: HashSet<accesskit::NodeId>,
}

impl ConsumerHarness {
    /// Seed the consumer from a self-contained full tree (`tree: Some(..)`,
    /// root present, every other node reachable from the root). Panics if the
    /// seed is not self-contained — a malformed activation snapshot would
    /// itself crash `accesskit_consumer::Tree::new`.
    pub fn seed(initial: impl Into<accesskit::TreeUpdate>) -> Self {
        let initial: accesskit::TreeUpdate = initial.into();
        let tree = initial
            .tree
            .as_ref()
            .expect("seed must be a self-contained full tree (tree: Some(..))");
        let root = tree.root;
        // A full tree has no resident escape: every non-root node MUST be a
        // child of another emitted node.
        assert_reachable(&initial, root, &HashSet::new());
        let resident: HashSet<accesskit::NodeId> =
            initial.nodes.iter().map(|(id, _)| *id).collect();
        let tree = accesskit_consumer::Tree::new(initial, true);
        Self {
            tree,
            root,
            resident,
        }
    }

    /// Apply one incremental `TreeUpdate`, returning `Err` (instead of aborting
    /// the process) if the consumer panics. Also asserts structural
    /// reachability BEFORE the apply so an orphan is reported with its id.
    pub fn apply(&mut self, update: impl Into<accesskit::TreeUpdate>) -> Result<(), String> {
        let update: accesskit::TreeUpdate = update.into();
        // Structural pre-check (fast, legible): every non-root emitted node is
        // reachable as a child of an emitted node OR is already resident.
        assert_reachable(&update, self.root, &self.resident);
        let emitted: Vec<accesskit::NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
        let tree = &mut self.tree;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let mut handler = NoopChanges;
            tree.update_and_process_changes(update, &mut handler);
        }));
        match result {
            Ok(()) => {
                self.resident.extend(emitted);
                Ok(())
            }
            Err(_) => Err(format!(
                "accesskit_consumer PANICKED applying an incremental TreeUpdate \
                 (the live VoiceOver process crash). Emitted {} nodes.",
                emitted.len()
            )),
        }
    }

    /// The label a resident node currently reports (following the consumer's
    /// own name resolution), or `None` if the node is absent. Lets a test
    /// assert an overlay item is present + carries its message.
    ///
    /// `id` is the root-tree-local `accesskit::NodeId` the publisher emitted;
    /// the consumer keys its own composite ids by `(tree, local)`, so we
    /// resolve through the ROOT subtree.
    pub fn label_of(&self, id: accesskit::NodeId) -> Option<String> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .and_then(|n| n.label().map(|s| s.to_string()))
    }

    /// Resolve a node's announced name UNDER `catch_unwind`, returning `Err`
    /// (instead of aborting the process) if the resolution panics.
    ///
    /// This is the DANGLING-RELATION crash path: `accesskit_consumer`'s
    /// `Node::label()` follows the `labelled_by` edge and does
    /// `node_by_id(target).unwrap()` (`iterators.rs` `LabelledBy::Explicit`),
    /// so a `labelled_by` NodeId that no node in the consumer tree provides is
    /// a **panic the moment VoiceOver reads the control's name** — NOT during
    /// `apply` (the edge is followed lazily, so [`Self::apply`] returns `Ok`
    /// even with a dangling relation). A test proves crash-freedom by asserting
    /// this returns `Ok`; the pre-fix / gate-neutered producer makes it `Err`.
    ///
    /// `Ok(None)` = the node has no name (e.g. its relation was correctly
    /// omitted); `Ok(Some(name))` = the edge resolved to a live label node.
    pub fn try_label_of(&self, id: accesskit::NodeId) -> Result<Option<String>, String> {
        catch_unwind(AssertUnwindSafe(|| {
            self.tree
                .state()
                .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
                .and_then(|n| n.label().map(|s| s.to_string()))
        }))
        .map_err(|_| {
            format!(
                "accesskit_consumer PANICKED resolving the name of {id:?} — a \
                 dangling `labelled_by` NodeId (the live VoiceOver process crash \
                 when the control's name is read)."
            )
        })
    }

    /// Whether a node id is currently present in the consumer tree.
    pub fn has_node(&self, id: accesskit::NodeId) -> bool {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .is_some()
    }

    /// The child NodeIds a resident node exposes THROUGH THE CONSUMER'S OWN
    /// tree walk (not the raw update). Lets a collection test prove its
    /// synthetic item nodes are genuinely PARENTED under the container from the
    /// AT's perspective — an orphan / severed item is absent here even if the
    /// producer emitted it. Empty vec if the node is not resident.
    ///
    /// **container-item-nodes (a11y-airtight).**
    pub fn child_ids_of(&self, id: accesskit::NodeId) -> Vec<accesskit::NodeId> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .map(|n| {
                // `accesskit_consumer::NodeId` is a tree-scoped COMPOSITE
                // `(tree_index, local_id)`; its public `u128` encoding is
                // `(local_id << 64) | tree_index`, so the publisher's original
                // (ROOT-tree-local) `accesskit::NodeId` is the high 64 bits.
                n.child_ids()
                    .map(|cid| accesskit::NodeId((u128::from(cid) >> 64) as u64))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The raw, zero-based AccessKit `PositionInSet` of a resident node.
    /// `None` if absent or unset. Native adapter conversion and speech are
    /// outside this consumer-only getter.
    ///
    /// **container-item-nodes (a11y-airtight).**
    pub fn position_in_set_of(&self, id: accesskit::NodeId) -> Option<usize> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .and_then(|n| n.position_in_set())
    }

    /// The `SizeOfSet` a resident node reports through the consumer (the honest
    /// full collection cardinality, announced even for a virtualized window).
    /// `None` if absent or unset.
    ///
    /// **container-item-nodes (a11y-airtight).**
    pub fn size_of_set_of(&self, id: accesskit::NodeId) -> Option<usize> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .and_then(|n| n.size_of_set())
    }

    /// The `Selected` state a resident node reports through the consumer (the
    /// "selected"/"not selected" a VoiceOver user hears on a row). `None` if
    /// the node is absent or carries no selection state.
    ///
    /// **container-item-nodes (a11y-airtight).**
    pub fn is_selected_of(&self, id: accesskit::NodeId) -> Option<bool> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .and_then(|n| n.is_selected())
    }

    /// The `Toggled` state a resident node reports through the consumer — the
    /// checked / pressed / mixed verdict every adapter reads (`accesskit_macos`
    /// AXValue, UIA Toggle / SelectionItem, AT-SPI Checked). `None` if the node
    /// is absent or carries no toggled state (not checkable).
    ///
    /// The one "is this on" carry.
    pub fn toggled_of(&self, id: accesskit::NodeId) -> Option<accesskit::Toggled> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .and_then(|n| n.toggled())
    }

    /// The BOUNDING BOX a resident node reports through the consumer — the
    /// exact value `accesskit_macos`'s `accessibilityFrame` reads
    /// (`node.bounding_box().map_or(NSRect::ZERO, ..)`), in physical px with a
    /// top-left origin relative to the window container.
    ///
    /// `None` means the node is absent OR **frameless**: macOS then reports
    /// `NSRect::ZERO`, and a zero-frame element is skipped by the accessibility
    /// cursor, unclickable by Voice Control and untrackable by the magnifier.
    ///
    /// **item-geometry (a11y-airtight NS-tier).**
    pub fn bounding_box_of(&self, id: accesskit::NodeId) -> Option<accesskit::Rect> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .and_then(|n| n.bounding_box())
    }

    /// The raw, zero-based AccessKit hierarchy `Level` of a resident node.
    /// `None` if the node is absent or carries no level. This getter does not
    /// verify native adapter conversion or speech.
    ///
    /// **container-item-nodes (a11y-airtight) — the hierarchical collections.**
    pub fn level_of(&self, id: accesskit::NodeId) -> Option<usize> {
        self.tree
            .state()
            .node_by_tree_local_id(id, accesskit::TreeId::ROOT)
            .and_then(|n| n.level())
    }
}

/// Assert every non-root node in `update` is either referenced as a child of
/// another emitted node in the same update or already `resident`. This is the
/// accesskit `TreeUpdate::nodes` contract ("It is an error for any node in this
/// list to not be either the root or a child of another node") with the
/// incremental "already in the tree" escape.
pub fn assert_reachable(
    update: &accesskit::TreeUpdate,
    root: accesskit::NodeId,
    resident: &HashSet<accesskit::NodeId>,
) {
    let mut referenced: HashSet<accesskit::NodeId> = HashSet::new();
    for (_, node) in &update.nodes {
        for child in node.children() {
            referenced.insert(*child);
        }
    }
    for (id, _) in &update.nodes {
        if *id == root {
            continue;
        }
        assert!(
            referenced.contains(id) || resident.contains(id),
            "ORPHAN node {id:?}: not the root, not a child of any emitted node in \
             this update, and not resident in the consumer tree — \
             accesskit_consumer::Tree::update would panic on it (tree.rs:307)."
        );
    }
}
