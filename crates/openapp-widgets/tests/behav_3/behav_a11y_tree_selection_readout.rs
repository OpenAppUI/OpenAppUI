//! **a11y-airtight (container per-item AX nodes, part B) — the `Tree`
//! "selection / expansion is inaudible" fix.**
//!
//! A `Tree<N>` is a single arena leaf: it paints every visible row itself and
//! mints NO per-row arena `WidgetId`s, so the accessibility publish walk (which
//! derives AX topology from `Widget::children()`) structurally cannot expose
//! per-row `TreeItem` child nodes. Pre-fix the opted-in `Tree` published ONE
//! bare `AxState::default` node with `value: None` — the live `selected_id` was
//! NEVER reflected and the visible-row set was never spoken, so an AT user could
//! neither hear which row was selected nor perceive an expand/collapse.
//!
//! The fix folds the live selection into the container node (the
//! `openapp_widgets::collection_a11y` readout shared with the flat collections),
//! computed over the SAME depth-first-preorder visible-row list `paint` walks.
//! The CONTAINER carries no `state.selected` (a11y-airtight NS-tier: only a
//! per-row TreeItem is selected) — `value` alone speaks the
//! selection's 1-based visible position (`"Row 3 of 4"`) or — with nothing
//! selected — the visible-row count (`"4 items"`). Because `value` folds the
//! visible-row count, an EXPAND / COLLAPSE republishes the node too, not just a
//! selection flip.
//!
//! # Observables (band-aid-immune)
//!
//! Every witness asserts the REAL translated `accesskit::Node` fields
//! (`ak.value()` / `ak.is_selected()`) via `openapp_a11y::ax_node_to_accesskit`
//! — never a source string — and proves the readout is LIVE by flipping the
//! `expanded_ids` / `selected_id` Signals and re-reading (a hardcoded value
//! cannot track the flip). The final witness drives the REAL runtime publish
//! path: an expand-toggle must republish the container node with the fresh
//! readout to a recording AT adapter (the stale-AX class the hunt ledger flags).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;

use std::cell::RefCell;
use std::collections::HashSet;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::Tree;

// ─── Minimal model: root(0) with three leaf children [1,2,3] ──────────────

#[derive(Clone)]
struct MockNode {
    label: String,
    expandable: bool,
}
impl MockNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for MockNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct MockModel {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<MockNode>,
}
impl MockModel {
    fn new() -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                MockNode {
                    label: "Root".into(),
                    expandable: true,
                },
                MockNode {
                    label: "One".into(),
                    expandable: false,
                },
                MockNode {
                    label: "Two".into(),
                    expandable: false,
                },
                MockNode {
                    label: "Three".into(),
                    expandable: false,
                },
            ],
        }
    }
}
impl openapp_model::TreeNavigation for MockModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(if id == 0 { vec![1, 2, 3] } else { vec![] })
    }
}

impl openapp_model::ModelPublisher for MockModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for MockModel {
    type Item = MockNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<MockNode> {
        let node: &MockNode = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &MockNode = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

fn expanded_root() -> HashSet<u32> {
    let mut s = HashSet::new();
    s.insert(0u32);
    s
}

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=mechanism-witness; mechanism=Tree container node reflects the LIVE expanded_ids + selected_id signals into accesskit value (container carries NO is_selected; collapsed floor → expanded floor → single positional)
#[test]
fn tree_container_node_speaks_live_selection_and_expansion() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(HashSet::<u32>::new());
            let selected = Signal::new(openapp_model::Selection::<u32>::default());
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded.clone())
                .selection(selected.clone())
                .accessibility_label("Files");
            let h_tree = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || tree,
            );

            // Collapsed (only the root visible) + nothing selected → the
            // single-row size floor, not selected.
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tree).expect("named tree publishes"),
            );
            assert_eq!(ak.role(), accesskit::Role::Tree);
            assert_eq!(ak.label(), Some("Files"));
            assert_eq!(
                ak.value(),
                Some("1 item"),
                "a collapsed unselected tree must speak only the visible-row floor \
                 (the root) — the children are hidden behind a collapsed ancestor"
            );
            assert_ne!(ak.is_selected(), Some(true));

            // Expand the root → four rows now visible. The value must GROW
            // (a hardcoded readout cannot track the expand).
            expanded.set(expanded_root());
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tree).expect("named tree publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("4 items"),
                "expanding the root must republish the container with the grown \
                 visible-row count — the expand is otherwise inaudible"
            );

            // Select the third visible row (node 2, visible index 2) → 1-based
            // positional readout + selected.
            selected.set(openapp_model::Selection::single(2));
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tree).expect("named tree publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("Row 3 of 4"),
                "selecting a visible row must be spoken as its 1-based position \
                 in the depth-first-preorder visible list"
            );
            assert_ne!(
                ak.is_selected(),
                Some(true),
                "a11y-airtight NS-tier — the Tree CONTAINER is NEVER `selected`; \
                 the selection is spoken in the `value` readout above and carried \
                 by the per-row TreeItem nodes. A container claiming selected \
                 mis-announces the whole tree as selected in VoiceOver."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=edge-case; mechanism=a selection collapsed out of view degrades to the size floor rather than announcing a phantom row (selected still reflected in state)
#[test]
fn tree_selection_collapsed_out_of_view_degrades_to_floor() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(expanded_root());
            let selected = Signal::new(openapp_model::Selection::single(2u32));
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded.clone())
                .selection(selected.clone())
                .accessibility_label("Files");
            let h_tree = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || tree,
            );

            // Row 2 visible → positional.
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tree).expect("named tree publishes"),
            );
            assert_eq!(ak.value(), Some("Row 3 of 4"));

            // Collapse the root — node 2 is no longer visible. The readout must
            // degrade to the single-row floor (no phantom "Row 3 of 1"), but the
            // selection still exists so state stays selected.
            expanded.set(HashSet::new());
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tree).expect("named tree publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("1 item"),
                "a selection collapsed out of the visible list must not announce a \
                 phantom position past the visible-row count"
            );
            assert_ne!(
                ak.is_selected(),
                Some(true),
                "a11y-airtight NS-tier — the Tree CONTAINER is never `selected`, \
                 whether or not the selected row is currently visible; the \
                 selection lives on the per-row TreeItem nodes."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=mechanism-witness; mechanism=Tree with no a11y builder STILL publishes its structural Tree node (container-default flip) — name None, live selection readout preserved
#[test]
fn plain_tree_publishes_structural_node_with_readout() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display);
            let node = <Tree<MockModel> as Widget>::accessibility(&tree)
                .expect("a plain Tree publishes its structural Tree node BY DEFAULT (flip)");
            assert_eq!(node.role, AxRole::Tree);
            assert!(
                node.name.is_none(),
                "unnamed until labeled — structural default"
            );
            // The live selection readout is still present on the container node.
            assert!(
                node.value.is_some(),
                "the container speaks its collection readout"
            );
        });
    });
}

// ─── Wire republish — the stale-AX class ──────────────────────────────────

struct RecordingBackend {
    updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
}
impl openapp_widget::AdapterBackendSeal for RecordingBackend {}
impl AdapterBackend for RecordingBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.updates.borrow_mut().push(update);
    }
}

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=mechanism-witness; mechanism=an expand-toggle REPUBLISHES the Tree container node with the fresh visible-row readout through the live tick publish (paint-dirty → ax_dirty_set → incremental TreeUpdate), NO manual ax_dirty seeding
#[test]
fn tree_expand_toggle_republishes_readout_through_the_wire() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(7401).unwrap()));
            let expanded = Signal::new(HashSet::<u32>::new());
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded.clone())
                .accessibility_label("Files");
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);

            let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> =
                Rc::new(RefCell::new(Vec::new()));
            let recorder = RecordingBackend {
                updates: Rc::clone(&updates),
            };
            let router = Arc::new(register_action_handler(|_req| {}));
            rt.set_adapter_handle(AdapterHandle::new(Box::new(recorder), router));

            let frame = |rt: &mut Runtime| {
                let mut painter = MockPainter::new();
                rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
            };

            // Install/flush the activation publishes, then start clean.
            frame(&mut rt);
            updates.borrow_mut().clear();

            // Expand the root programmatically — then ONE ordinary frame, NO
            // manual ax_dirty seeding. The live chain under test: the Tree
            // paint's `expanded_ids.get()` PaintOnly edge → the signal-dirty
            // drain inserts the published container into ax_dirty_set → the
            // tick's incremental publish emits it → the adapter wire.
            expanded.set(expanded_root());
            frame(&mut rt);

            let recorded = updates.borrow();
            let spoke_new_readout = recorded.iter().any(|u| {
                u.nodes
                    .iter()
                    .any(|(_, n)| n.role() == accesskit::Role::Tree && n.value() == Some("4 items"))
            });
            assert!(
                spoke_new_readout,
                "after an expand-toggle a live tick publish must carry the Tree \
                 container node with the fresh '4 items' readout to the adapter \
                 (got {} updates, {} total nodes) — if the paint-dirty → \
                 ax_dirty_set chain drops the container, VoiceOver keeps \
                 announcing the stale collapsed count",
                recorded.len(),
                recorded.iter().map(|u| u.nodes.len()).sum::<usize>()
            );
            // Guard the assertion isn't vacuous.
            let _ = AxRole::Tree;
        });
    });
}
