//! **container-item-nodes (a11y-airtight) — the INBOUND item-leg DARK ARMS on
//! the REAL collections: `TableView` operability + the cross-widget
//! WINDOWING/EVICTION edge + `Tree` ScrollIntoView.**
//!
//! The flat/hierarchical/optioned inbound clusters
//! (`cov_a11y_items_inbound_e2e` / `cov_a11y_items_tree` /
//! `cov_a11y_items_open_lists`) pinned `ListView` Click+ScrollIntoView, `Tree`
//! Click, and the open-list commits. This file closes the arms those left dark
//! — all verified genuinely-uncovered against the wave's coverage measure:
//!
//!   * **`TableView` inbound item leg — WHOLLY untested before this file.** A
//!     VoiceOver "press" selects the row (writes `selected`); a "scroll to"
//!     moves the shared `ScrollController` offset. `key` is the ABSOLUTE row
//!     index.
//!   * **The windowing/eviction edge (the two systematically-dark guards).** An
//!     AT enqueues a press on a row the model then EVICTS (shrank / collapsed)
//!     before the action drains. The stale key is caught by the widget's
//!     `key >= live-count` guard — a silent no-op, never an out-of-range
//!     selection or a panic. Pinned for `TableView`, `ListView`, and `Tree`
//!     (whose `visible_node_for_key` let-else return is the same class).
//!   * **`Tree` ScrollIntoView** — the operable virtualized-target path, covered
//!     for `ListView`, dark for `Tree`.
//!   * **The `TableView` blank row** — a row whose every cell is empty mounts
//!     no cell, so its item has no cell content under it (w6-05b2-ii, F7: a
//!     row item is named by its mounted cells).
//!
//! Band-aid-immune: every observable is the widget's OWN live view-side `Signal`
//! (selection / scroll offset) read through the REAL runtime after dispatch, or
//! the published accesskit node's label through a REAL tree — never a source
//! string. The stale-key assertions are the load-bearing ones: they prove the
//! guard RETURNED (selection untouched) rather than mutating out of range.
//!
//! AP#18 reverts that re-RED this file live in the widget impls:
//!   * delete `TableView::accessibility_item_action` → the inbound Click never
//!     selects → RED.
//!   * remove the `row >= self.model.row_count()` guard (table) /
//!     `row >= self.row_count()` (list) / the `visible_node_for_key` let-else
//!     (tree) → the stale action selects/scrolls an evicted row (or panics) →
//!     the "untouched" assertion fails.
//!   * delete the `ScrollIntoView` arm in `Tree` → the offset never moves → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;

use std::cell::Cell;
use std::collections::HashSet;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_model::{
    ColumnSpec, ColumnWidth, Notifier, Selection, TableChange, TableModel, VecModel,
};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::Runtime;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{list_view, table_view, text, ScrollController, Tree};

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

// ─── shared plumbing ──────────────────────────────────────────────────────

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _u: openapp_widget::AxTreeUpdate) {}
}

fn frame(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

fn install_at(rt: &mut Runtime) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    rt.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

/// Card `w6-05b2-ii` (F7 / ruling 3) — a row item carries no name of its own:
/// its MOUNTED row content is its AX descendants and names it. The item whose
/// labelled descendants, in tree order, are `content` (a table row's cells in
/// column order; `&[]` is a row with no content).
fn item_by_content(update: &accesskit::TreeUpdate, content: &[&str]) -> Option<accesskit::NodeId> {
    let node = |id: accesskit::NodeId| {
        update
            .nodes
            .iter()
            .find(|(nid, _)| *nid == id)
            .map(|(_, n)| n)
    };
    fn labels_under<'a>(
        node: &dyn Fn(accesskit::NodeId) -> Option<&'a accesskit::Node>,
        id: accesskit::NodeId,
        out: &mut Vec<String>,
    ) {
        let Some(n) = node(id) else { return };
        for child in n.children() {
            if let Some(c) = node(*child) {
                if let Some(label) = c.label() {
                    out.push(label.to_string());
                }
            }
            labels_under(node, *child, out);
        }
    }
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::ListBoxOption)
        .find(|(id, _)| {
            let mut labels = Vec::new();
            labels_under(&node, *id, &mut labels);
            labels == content
        })
        .map(|(id, _)| *id)
}

// ─── a mutable TableView model (shrinkable to drive the eviction edge) ─────

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Col {
    Name,
    Size,
}

/// A two-column table whose live row_count is a shared `Cell` a test can shrink,
/// and whose cells can be made EMPTY per row (to drive the join degrade).
struct MutTable {
    rows: Rc<Cell<usize>>,
    /// Rows in this set publish NO cell content (every cell `None`).
    blank_rows: HashSet<usize>,
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}
impl MutTable {
    fn new(rows: usize) -> Self {
        Self {
            rows: Rc::new(Cell::new(rows)),
            blank_rows: HashSet::new(),
            columns: vec![
                ColumnSpec::new(Col::Name, "Name", ColumnWidth::Flex(1)),
                ColumnSpec::new(Col::Size, "Size", ColumnWidth::Fixed(80.0)),
            ],
            notifier: Notifier::<TableChange>::new(),
        }
    }
    fn with_blank_row(mut self, row: usize) -> Self {
        self.blank_rows.insert(row);
        self
    }
    /// A resize handle that PUBLISHES, as the `TableModel` contract requires
    /// (a view's row keys are cached until the model publishes — card
    /// `w5-24`; this fixture's raw `Rc<Cell>` handle mutated silently).
    fn handle(&self) -> RowsHandle {
        RowsHandle {
            rows: Rc::clone(&self.rows),
            notifier: self.notifier.clone(),
        }
    }
}

struct RowsHandle {
    rows: Rc<Cell<usize>>,
    notifier: Notifier<TableChange>,
}

impl RowsHandle {
    fn set(&self, rows: usize) {
        self.rows.set(rows);
        self.notifier.notify(&openapp_model::TableChange::Reset);
    }
}
impl TableModel for MutTable {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows.get()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: Col) -> Option<String> {
        if row >= self.rows.get() || self.blank_rows.contains(&row) {
            return None;
        }
        Some(match col {
            Col::Name => format!("file{row}"),
            Col::Size => format!("{}kb", row + 1),
        })
    }
}

impl openapp_model::ModelPublisher for MutTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// ════════════════════════════════════════════════════════════════════════
// TableView: inbound Click on the item for row 3 selects row 3 (the item node
// declares Click), and the key is the ABSOLUTE row index.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn table_view_inbound_click_selects_the_row() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9701).unwrap()));
            let sel: Signal<openapp_model::Selection<usize>> =
                Signal::new(openapp_model::Selection::default());
            let tv = table_view(MutTable::new(20))
                .cell_template(|_r, _c, v: &String| text(v.clone()))
                .selection(sel.clone(), |table_row| table_row.index())
                .accessibility_label("Contacts");
            let root = rt.insert_dyn_scoped(Box::new(tv)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let id3 = item_by_content(&seed, &["file3", "4kb"])
                .expect("row 3 item (cells 'file3', '4kb')");

            let declares_click = seed
                .nodes
                .iter()
                .find(|(id, _)| *id == id3)
                .map(|(_, n)| n.supports_action(accesskit::Action::Click))
                .unwrap();
            assert!(declares_click, "a TableView row item must declare Click");
            assert!(sel.get().is_empty(), "seed: nothing selected");

            send(&router, accesskit::Action::Click, id3);
            frame(&mut rt);

            assert_eq!(
                sel.get().first().copied(),
                Some(3),
                "inbound Click on the row-3 item selects row 3 through the \
                 selected Signal (absolute-index key)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// TableView: inbound ScrollIntoView on a row clipped above the fold moves the
// shared ScrollController offset (the operable virtualized-target path).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn table_view_inbound_scroll_into_view_moves_offset() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9702).unwrap()));
            let controller = ScrollController::new();
            let tv = table_view(MutTable::new(40))
                .cell_template(|_r, _c, v: &String| text(v.clone()))
                .scroll(controller.clone())
                .accessibility_label("Contacts");
            let root = rt.insert_dyn_scoped(Box::new(tv)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            // Scroll well down so the first MATERIALIZED row is clipped above the
            // fold — it is published (in the window) but not fully visible, so a
            // ScrollIntoView must move the offset up to reveal it.
            controller.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 150.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();

            // first_row = floor(150 / 22) = 6 → "file6, 7kb" is the first
            // materialized (clipped) row.
            let id6 = item_by_content(&seed, &["file6", "7kb"])
                .expect("the first materialized (clipped) row publishes an item");

            let before = controller.offset_signal().get().y;
            send(&router, accesskit::Action::ScrollIntoView, id6);
            frame(&mut rt);
            let after = controller.offset_signal().get().y;

            assert!(
                after < before,
                "inbound ScrollIntoView on the row clipped above the fold must \
                 move the offset up to reveal it ({before} → {after})"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// TableView WINDOWING/EVICTION edge: the model SHRINKS below a row the AT has
// already queued a press for → the stale-key guard drops it (selection stays
// empty), never an out-of-range selection.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn table_view_inbound_click_on_evicted_row_is_dropped() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9703).unwrap()));
            let sel: Signal<openapp_model::Selection<usize>> =
                Signal::new(openapp_model::Selection::default());
            let model = MutTable::new(20);
            let rows = model.handle();
            let tv = table_view(model)
                .cell_template(|_r, _c, v: &String| text(v.clone()))
                .selection(sel.clone(), |table_row| table_row.index())
                .accessibility_label("Contacts");
            let root = rt.insert_dyn_scoped(Box::new(tv)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let id7 =
                item_by_content(&seed, &["file7", "8kb"]).expect("row 7 item while 20 rows live");

            // The model shrinks to 3 rows AFTER the AT resolved the row-7 node —
            // row 7 is now evicted. The action drains (owner map still maps the
            // stale node) BEFORE the republish, so the widget's guard sees
            // key 7 >= row_count 3.
            rows.set(3);
            send(&router, accesskit::Action::Click, id7);
            frame(&mut rt);

            assert!(
                sel.get().is_empty(),
                "an inbound Click on an EVICTED row (key past the shrunk \
                 row_count) is a no-op — the stale-key guard returns, never \
                 selecting an out-of-range row"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// TableView cell-join degrade: a row whose every cell is empty yields NO item
// name (the `parts.is_empty()` branch); a `None` cell is skipped in the join.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn table_view_blank_row_publishes_no_item_name() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9704).unwrap()));
            // Row 2 is blank (every cell `None`).
            let tv = table_view(MutTable::new(6).with_blank_row(2))
                .cell_template(|_r, _c, v: &String| text(v.clone()))
                .accessibility_label("Contacts");
            let root = rt.insert_dyn_scoped(Box::new(tv)).0;
            rt.set_root(root);
            let _router = install_at(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();

            // w6-05b2-ii (F7): a row item is named by its mounted cells (its
            // AX descendants).
            assert!(
                item_by_content(&seed, &["file1", "2kb"]).is_some(),
                "a populated row's item has its cells as AX descendants"
            );
            assert!(
                item_by_content(&seed, &["file2", "3kb"]).is_none(),
                "the blank row (all cells None) publishes no cell content"
            );
            assert!(
                item_by_content(&seed, &[]).is_some(),
                "the blank row still publishes its item — a node with no cell under it \
                 (a `None` cell mounts nothing)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// ListView WINDOWING/EVICTION edge: the model is cleared out from under a
// queued press → the `row >= row_count` guard drops it (selection stays empty).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn list_view_inbound_click_on_evicted_row_is_dropped() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9705).unwrap()));
            let sel = Signal::new(Selection::default());
            let model: Rc<VecModel<String>> = Rc::new(
                (0..20)
                    .map(|i| format!("row {i}"))
                    .collect::<Vec<_>>()
                    .into(),
            );
            let lv = list_view(Rc::clone(&model), |s: &String, _| text(s.clone()))
                .selection(sel.clone(), |s: &String| s.clone())
                .accessibility_label("Messages");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let id8 = item_by_content(&seed, &["row 8"]).expect("row 8 item while 20 rows live");

            // The model is emptied AFTER the AT resolved row 8 → every key is now
            // stale. The action drains before the republish, so the widget's
            // `row >= self.row_count()` guard sees 8 >= 0.
            model.clear();
            send(&router, accesskit::Action::Click, id8);
            frame(&mut rt);

            assert!(
                sel.get().is_empty(),
                "an inbound Click on a row evicted by a model clear is a no-op — \
                 the stale-key guard returns rather than selecting row 8 of an \
                 empty model"
            );
        });
    });
}

// ─── Tree model (root + three children; child One is itself expandable) ────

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
                    expandable: true,
                },
                MockNode {
                    label: "Two".into(),
                    expandable: false,
                },
                MockNode {
                    label: "Three".into(),
                    expandable: false,
                },
                MockNode {
                    label: "One-A".into(),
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
        openapp_model::TreeChildren::dense(match id {
            0 => vec![1, 2, 3],
            1 => vec![4],
            _ => vec![],
        })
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

fn tree_item_id(update: &accesskit::TreeUpdate, name: &str) -> Option<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::TreeItem && n.label() == Some(name))
        .map(|(id, _)| *id)
}

fn expanded(ids: &[u32]) -> HashSet<u32> {
    ids.iter().copied().collect()
}

// ════════════════════════════════════════════════════════════════════════
// Tree: inbound ScrollIntoView on a visible row moves the offset of the
// viewport around it (the arm covered for ListView, dark for Tree).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn tree_inbound_scroll_into_view_moves_offset() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9706).unwrap()));
            let controller = ScrollController::new();
            // Card w6-07b — the Tree holds no controller: it scrolls in the
            // ScrollArea around it, whose own controller is observed here.
            let c = controller.clone();
            let area = rt.scope_run(move || {
                let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                    .expanded(Signal::new(expanded(&[0, 1])))
                    .accessibility_label("Files");
                openapp_widget::Sizable::height(
                    openapp_widgets::ScrollArea::new(tree).with_controller(c),
                    44.0,
                )
            });
            let root = rt.insert_dyn_scoped(Box::new(area)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            // Seed a downward scroll so the top row (Root) is clipped above the
            // fold; ScrollIntoView on it must move the offset back up.
            controller.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 40.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let id_root = tree_item_id(&seed, "Root").expect("Root item");

            let before = controller.offset_signal().get().y;
            send(&router, accesskit::Action::ScrollIntoView, id_root);
            frame(&mut rt);
            let after = controller.offset_signal().get().y;

            assert!(
                after < before,
                "inbound ScrollIntoView on the clipped-above Root row moves the \
                 viewport's offset up ({before} → {after})"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Tree WINDOWING/EVICTION edge: a collapse shrinks the visible window below a
// row the AT queued a press for → `visible_node_for_key` returns None → the
// let-else drops the action (selection untouched).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn tree_inbound_action_on_collapsed_away_row_is_dropped() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9707).unwrap()));
            let expanded_sig = Signal::new(expanded(&[0, 1]));
            let selected = Signal::new(openapp_model::Selection::<u32>::default());
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded_sig.clone())
                .selection(selected.clone())
                .accessibility_label("Files");
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);
            let router = install_at(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            // Visible preorder: Root(0) One(1) One-A(2) Two(3) Three(4) → "Three"
            // is visible-index 4.
            let id_three = tree_item_id(&seed, "Three").expect("Three item while expanded");

            // Collapse the ROOT entirely → only Root stays visible (1 row). The
            // AT-queued press on "Three" (visible key 4) is now past the live
            // window; the action drains before the republish, so
            // visible_node_for_key(4) returns None.
            expanded_sig.set(expanded(&[])); // nothing expanded → Root only
            send(&router, accesskit::Action::Click, id_three);
            frame(&mut rt);

            assert!(
                selected.get().is_empty(),
                "an inbound Click on a row collapsed out of the visible window is \
                 a no-op — the visible_node_for_key let-else returns rather than \
                 mis-selecting"
            );
        });
    });
}
