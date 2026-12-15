//! **container-item-nodes (a11y-airtight) — DEFAULT per-item AX nodes for the
//! FLAT collections (`ListView` / `VirtualList` / `TableView`) driven through a
//! REAL runtime + a REAL `accesskit_consumer::Tree`.**
//!
//! The item-machinery builder pinned the publish ENGINE against synthetic
//! `AxItemCollection`s (`behav_a11y_collection_item_nodes_consumer.rs`). This
//! file pins the DOWNSTREAM half: the real collection widgets emit those
//! collections BY DEFAULT with zero developer a11y code beyond naming the
//! container — the visible window materializes as `ListBoxOption` children,
//! each named by its MOUNTED row content (its AX descendants — card
//! `w6-05b2-ii`), stamped
//! `position_in_set` / `size_of_set`, and carrying the live per-row selection —
//! all resolved THROUGH the consumer's own node walk (never a raw update,
//! never a source string).
//!
//! What it pins (the AP#18 load-bearing behaviours of the new
//! `Widget::accessibility_items` impls):
//!
//! * **Item enumeration + parenting + "N of M".** A named `ListView` over a
//!   20-row model publishes its visible window as `ListBoxOption` children of
//!   the container, each labelled from its `text(row)` template (name-from-
//!   content), stamped raw AccessKit `position_in_set = index` / `size_of_set = 20`.
//! * **Content as descendants.** A composite row (`column(text, text)`,
//!   whose own node is unnamed) publishes both texts under its item, in
//!   order — zero a11y code.
//! * **Live per-row selection + flip republish.** The selected row's item node
//!   reports `is_selected == true` through the consumer; a selection flip
//!   republishes the items with the swapped states over the incremental wire.
//! * **Scroll-out eviction (the prove_05 ghost class).** A row scrolled out of
//!   the window is GONE from the consumer tree — no ghost child.
//! * **TableView row items have their mounted cells as AX descendants, in
//!   column order (w6-05b2-ii, F7); VirtualList
//!   items enumerate (unselected — the read-only substrate).**
//!
//! AP#18 reverts that re-RED this file live in the widget impls: deleting the
//! `accessibility_items` override drops all item nodes (enumeration + parenting
//! asserts fail); returning `is_selected(i) = false` breaks the selection
//! assert; using the window SLOT as `key`/`position` breaks the "N of M" +
//! stable-eviction asserts; a row whose content does not publish under its
//! item (an unmounted row) leaves the item with no content.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::consumer_apply::ConsumerHarness;
use common::on_main;

use std::cell::RefCell;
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
use openapp_widget::register_action_handler;
use openapp_widget::Runtime;
use openapp_widgets::{column, list_view, table_view, text, virtual_list, ScrollController};

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// Records every incremental publish the runtime forwards to the AT adapter.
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

fn rows(n: usize) -> VecModel<String> {
    VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>())
}

/// One `MockPainter` tick (paint + incremental publish through the wire).
fn frame(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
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

/// The sole container NodeId (role `ListBox`).
fn container_id(update: &accesskit::TreeUpdate) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ListBox)
        .map(|(id, _)| *id)
        .expect("a ListBox container node must be published")
}

fn install_recorder(rt: &mut Runtime) -> Rc<RefCell<Vec<accesskit::TreeUpdate>>> {
    let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> = Rc::new(RefCell::new(Vec::new()));
    let recorder = RecordingBackend {
        updates: Rc::clone(&updates),
    };
    let router = Arc::new(register_action_handler(|_req| {}));
    rt.set_adapter_handle(AdapterHandle::new(Box::new(recorder), router));
    updates
}

// ════════════════════════════════════════════════════════════════════════
// ListView: visible rows enumerate as parented, named, "N of M" item nodes,
// and the selected row reports is_selected == true — THROUGH the consumer.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn list_view_publishes_named_parented_items_with_position_and_selection() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9101).unwrap()));
            let sel = Signal::new(Selection::default());
            let lv = list_view(rows(20), |s: &String, _| text(s.clone()))
                .selection(sel.clone(), |s: &String| s.clone())
                .accessibility_label("Messages");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);
            let updates = install_recorder(&mut rt);

            // Paint (materializes the window + last_paint_bounds), then take the
            // activation full tree (request_initial_tree) as the consumer seed.
            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let mut harness = ConsumerHarness::seed(seed.clone());

            // 240px / 24px row → rows 0..=9 visible. Each is a parented,
            // labelled ListBoxOption with its honest ordinal + full size.
            let cid = container_id(&seed);
            let id0 = item_by_content(&seed, &["row 0"]).expect("row 0 item node");
            let id3 = item_by_content(&seed, &["row 3"]).expect("row 3 item node");
            let id9 = item_by_content(&seed, &["row 9"]).expect("row 9 item node");
            assert!(
                harness.has_node(id0) && harness.has_node(id3) && harness.has_node(id9),
                "the visible rows resolve as nodes in the consumer tree"
            );
            // Row 20 is NOT materialized (out of the window) → no node.
            assert!(
                item_by_content(&seed, &["row 15"]).is_none(),
                "an out-of-window row must NOT be materialized as an item node \
                 (virtualization — only the visible window emits)"
            );

            let children = harness.child_ids_of(cid);
            assert!(
                children.contains(&id0) && children.contains(&id3) && children.contains(&id9),
                "the item nodes are genuine CHILDREN of the container (parenting \
                 through the live consumer walk)"
            );
            assert_eq!(
                harness.position_in_set_of(id3),
                Some(3),
                "row 3 carries raw AccessKit position 3 (absolute model index)"
            );
            assert_eq!(
                harness.size_of_set_of(id3),
                Some(20),
                "each item carries the honest full size (20)"
            );
            assert_eq!(
                harness.size_of_set_of(cid),
                Some(20),
                "the CONTAINER also advertises the full size"
            );

            // Nothing selected yet — an unselected option carries no selection
            // flag (accesskit emits `selected` only when true; the consumer
            // reports `None`), so `Some(true)` is the load-bearing selected
            // signal.
            assert_ne!(
                harness.is_selected_of(id3),
                Some(true),
                "row 3 is not selected yet"
            );

            // Flip the selection to row 3 → one frame → the incremental republish
            // must reach the consumer with row 3 now selected + row 0 not.
            updates.borrow_mut().clear();
            sel.update(|s| s.click("row 3".to_string()));
            frame(&mut rt);
            let recorded: Vec<accesskit::TreeUpdate> = updates.borrow_mut().drain(..).collect();
            assert!(
                !recorded.is_empty(),
                "a selection flip must republish incrementally to the AT adapter"
            );
            for u in recorded {
                harness
                    .apply(u)
                    .expect("selection-flip republish must not crash the consumer");
            }
            assert_eq!(
                harness.is_selected_of(id3),
                Some(true),
                "after the flip the row 3 item node reports selected THROUGH the \
                 consumer (the live selection Signal folded into the item state)"
            );
            assert_ne!(
                harness.is_selected_of(id0),
                Some(true),
                "row 0 stays unselected (single-selection swapped, not accreted)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Content as descendants: a composite row whose own node is UNNAMED publishes
// its texts under its item, in order — zero developer a11y code (w6-05b2-ii).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn list_view_item_has_its_composite_row_content_as_descendants() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9102).unwrap()));
            // Each row is a `column(text(row), text("detail"))` — the Column's
            // OWN accessibility() is None (unnamed structural): the two Texts
            // publish under the row's item, in order.
            let lv_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
            let lv = list_view(rows(4), |s: &String, _| {
                column().child(text(s.clone())).child(text("detail"))
            })
            .selection(lv_sel.clone(), |s: &String| s.clone())
            .accessibility_label("Files");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);
            let _updates = install_recorder(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let id1 = item_by_content(&seed, &["row 1", "detail"])
                .expect("the composite row 1 item has both texts under it, in order");
            assert!(
                harness.has_node(id1),
                "the composite row's item node resolves in the consumer"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Scroll-out eviction: a row scrolled out of the window is GONE from the
// consumer tree — no ghost child (the prove_05 class).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn list_view_scroll_out_evicts_item_from_consumer() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9103).unwrap()));
            let controller = ScrollController::new();
            let lv_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
            let lv = list_view(rows(20), |s: &String, _| text(s.clone()))
                .selection(lv_sel.clone(), |s: &String| s.clone())
                .scroll(controller.clone())
                .accessibility_label("Messages");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);
            let updates = install_recorder(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let mut harness = ConsumerHarness::seed(seed.clone());
            let id0 = item_by_content(&seed, &["row 0"]).expect("row 0 in the initial window");
            assert!(harness.has_node(id0), "row 0 initially resident");

            // Scroll down 6 rows (144px) → window becomes rows 6..~16; row 0 is
            // out. One frame republishes the shifted window incrementally.
            updates.borrow_mut().clear();
            controller.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 144.0),
            );
            frame(&mut rt);
            let recorded: Vec<accesskit::TreeUpdate> = updates.borrow_mut().drain(..).collect();
            assert!(
                !recorded.is_empty(),
                "scrolling must republish the shifted window to the adapter"
            );
            for u in recorded {
                harness
                    .apply(u)
                    .expect("scroll republish must not crash the consumer (no orphan)");
            }
            assert!(
                !harness.has_node(id0),
                "the scrolled-out row 0 must be EVICTED from the consumer tree — \
                 no lingering ghost child (the prove_05 class)"
            );
            // A newly-scrolled-in row is present in the latest full tree.
            let after = rt.publish_full_ax_tree().into_accesskit();
            assert!(
                item_by_content(&after, &["row 12"]).is_some(),
                "a row scrolled INTO the window is materialized as a new item node"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// VirtualList: enumerable items (name + N of M), read-only (never selected).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn virtual_list_publishes_enumerable_unselected_items() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9104).unwrap()));
            let vl =
                virtual_list(rows(30), |s: &String, _| text(s.clone())).accessibility_label("Rows");
            let root = rt.insert_dyn_scoped(Box::new(vl)).0;
            rt.set_root(root);
            let _updates = install_recorder(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let harness = ConsumerHarness::seed(seed.clone());

            let id5 = item_by_content(&seed, &["row 5"]).expect("row 5 item node");
            assert_eq!(
                harness.position_in_set_of(id5),
                Some(5),
                "row 5 carries raw AccessKit position 5"
            );
            assert_eq!(
                harness.size_of_set_of(id5),
                Some(30),
                "item carries the full model size 30"
            );
            assert_ne!(
                harness.is_selected_of(id5),
                Some(true),
                "a VirtualList row is never selected (read-only substrate)"
            );
        });
    });
}

// ─── TableView row items = the row's cell text joined in column order ──────

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Col {
    Name,
    Size,
}

struct TwoColTable {
    row_count: usize,
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}
impl TwoColTable {
    fn new(row_count: usize) -> Self {
        Self {
            row_count,
            columns: vec![
                ColumnSpec::new(Col::Name, "Name", ColumnWidth::Flex(1)),
                ColumnSpec::new(Col::Size, "Size", ColumnWidth::Fixed(80.0)),
            ],
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for TwoColTable {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.row_count
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: Col) -> Option<String> {
        if row >= self.row_count {
            return None;
        }
        Some(match col {
            Col::Name => format!("file{row}"),
            Col::Size => format!("{}kb", row + 1),
        })
    }
}

impl openapp_model::ModelPublisher for TwoColTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

#[test]
fn table_view_row_item_name_joins_cells_in_column_order() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9105).unwrap()));
            let sel = Signal::new(openapp_model::Selection::<usize>::default());
            let tv = table_view(TwoColTable::new(20))
                .cell_template(|_row, _col, value: &String| text(value.clone()))
                .selection(sel.clone(), |table_row| table_row.index())
                .accessibility_label("Contacts");
            let root = rt.insert_dyn_scoped(Box::new(tv)).0;
            rt.set_root(root);
            let updates = install_recorder(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let mut harness = ConsumerHarness::seed(seed.clone());

            // Row 2 = "file2", "3kb": the row item's mounted cells, in column
            // order.
            let id2 = item_by_content(&seed, &["file2", "3kb"])
                .expect("the row item has its cells as AX descendants, in column order");
            assert_eq!(
                harness.position_in_set_of(id2),
                Some(2),
                "row 2 carries raw AccessKit position 2"
            );
            assert_ne!(
                harness.is_selected_of(id2),
                Some(true),
                "row 2 not selected yet"
            );

            // Select row 2 → republish → the item reports selected.
            updates.borrow_mut().clear();
            sel.set(openapp_model::Selection::single(2));
            frame(&mut rt);
            let recorded: Vec<accesskit::TreeUpdate> = updates.borrow_mut().drain(..).collect();
            for u in recorded {
                harness
                    .apply(u)
                    .expect("table selection republish must not crash");
            }
            assert_eq!(
                harness.is_selected_of(id2),
                Some(true),
                "the selected row's item node reports selected through the consumer"
            );
        });
    });
}
