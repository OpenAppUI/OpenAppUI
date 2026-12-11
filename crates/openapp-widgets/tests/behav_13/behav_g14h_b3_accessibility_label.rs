//! **GAPS G14h (batch b3) — `.accessibility_label` across the collection &
//! tree widgets.**
//!
//! Completes the uniform one-arg accessible-name surface for the collection
//! family: `ListView`, `VirtualList`, `TableView`, `ColumnView`, `Tree`,
//! `SelectableRow` (ListItem), `CalendarView`, and `ChipGroup`. Each widget's
//! accessible NAME is the collection's/row's label; item + selection semantics
//! are untouched.
//!
//! COMPLIANCE-BY-DEFAULT (container-default flip): every collection here now
//! publishes its structural node BY DEFAULT — `.accessibility_label(name)` is a
//! pure NAME OVERRIDE, and a plain widget with no a11y builder STILL publishes
//! (name `None` — structural roles carry no name requirement). The opt-OUT is
//! `.accessibility_hidden()`. `ListView`/`VirtualList` → `AxRole::ListBox`;
//! `TableView` → `AxRole::ListBox` (closest shipped grid/collection role — no
//! `Table`/`Grid` variant); `Tree` → `AxRole::Tree`; `SelectableRow` →
//! `AxRole::ListItem` (state.selected carry preserved); `ChipGroup` →
//! `AxRole::Generic`. `ColumnView` (default `AxRole::Tree`) and `CalendarView`
//! (default `AxRole::ListBox`, names itself with the selected day's formatted
//! label) were already always-published; `.accessibility_label` overrides the
//! NAME, role + state unchanged.
//!
//! Observable = the REAL `openapp_widget::AccessibilityNode` from
//! `Widget::accessibility()`, read via the fully-disambiguated
//! `Widget::accessibility(&w)` UFCS path (the inherent `accessibility(role,
//! name)` builder shares the method name). Every body routes through
//! `common::on_main` (the singleton signals-runtime worker).
//!
//! Authored RED-first (`no method named accessibility_label`), greened by the
//! same batch change. AP#18 per widget: revert its `accessibility()` gate /
//! name wire. DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md`
//! §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_model::{
    ColumnSpec, MapTreeModel, Notifier, RangeModel, TableChange, TableModel, VecModel,
};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::{
    calendar_view, column_view, list_view, selectable_row, table_view, virtual_list, CalendarDate,
    CalendarView, ChipGroup, ColumnView, ListView, SelectableRow, TableView, Tree, VirtualList,
};

// ─── Minimal leaf child (row template + selectable-row content) ───────────

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Minimal TableModel (0 rows / 0 columns — the a11y node reads neither) ─

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Col;

struct MiniTable {
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}
impl MiniTable {
    fn new() -> Self {
        Self {
            columns: Vec::new(),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for MiniTable {
    type Item = Col;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        0
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, _row: usize, _col: Col) -> Option<Col> {
        None
    }
}

impl openapp_model::ModelPublisher for MiniTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// ─── Minimal BasicTreeModel (single node — a11y node reads neither) ───────

#[derive(Clone)]
struct MiniNode;
impl MiniNode {
    fn label(&self) -> &str {
        "root"
    }
    fn is_expandable(&self) -> bool {
        false
    }
}

impl std::fmt::Display for MiniNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct MiniTree {
    notifier: openapp_model::TreeNotifier,
    node: MiniNode,
}
impl openapp_model::TreeNavigation for MiniTree {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(
        &self,
        _id: Self::NodeId,
    ) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(Vec::new())
    }
}

impl openapp_model::ModelPublisher for MiniTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for MiniTree {
    type Item = MiniNode;

    fn parent_untracked(&self, _id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, _id)
    }

    fn item_untracked(&self, _id: u32) -> Option<MiniNode> {
        let node: &MiniNode = { &self.node };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, _id: u32) -> bool {
        let node: &MiniNode = { &self.node };
        node.is_expandable()
    }
}

// ─── opt-in collections: shorthand publishes with the natural role ────────

#[test]
fn list_view_accessibility_label_publishes_named_listbox() {
    on_main(|| {
        // The container readout routes through the compiled-in widget i18n
        // catalog; without the app bootstrap install it (idempotent) or `tr!`
        // degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let lv: ListView<VecModel<String>, EmptyLeaf> = list_view(
            VecModel::from(vec![String::from("a"), String::from("b")]),
            |_: &String, _| EmptyLeaf,
        )
        .accessibility_label("Messages");
        let node = crate::common::published_root_node(|| lv)
            .expect("a named ListView opts into publishing (default ListBox)");
        assert_eq!(node.name.as_deref(), Some("Messages"));
        assert_eq!(node.role, AxRole::ListBox, "default role is ListBox");
        // a11y-airtight (container per-item nodes, part A) — the list container
        // now carries an AUDIBLE readout: with nothing selected, the collection
        // size (2 items). A selection replaces this with a positional readout
        // (`behav_a11y_collection_selection_readout.rs`). The previous
        // `value.is_none()` v0.1 decision is exactly what left selection
        // inaudible.
        assert_eq!(
            node.value.as_deref(),
            Some("2 items"),
            "an unselected list container speaks its size floor"
        );

        // container-default flip: no a11y builder → STILL publishes the
        // structural ListBox (name None), so the unnamed list is not invisible.
        let plain: ListView<VecModel<String>, EmptyLeaf> =
            list_view(VecModel::from(vec![String::from("a")]), |_: &String, _| {
                EmptyLeaf
            });
        let pnode = Widget::accessibility(&plain)
            .expect("plain list_view publishes a ListBox BY DEFAULT (container-default flip)");
        assert_eq!(pnode.role, AxRole::ListBox);
        assert!(
            pnode.name.is_none(),
            "unnamed until labeled — structural default"
        );
    });
}

#[test]
fn virtual_list_accessibility_label_publishes_named_listbox() {
    on_main(|| {
        let vl: VirtualList<RangeModel, EmptyLeaf> =
            virtual_list(RangeModel::new(0..3), |_: &usize, _| EmptyLeaf)
                .accessibility_label("Rows");
        let node = crate::common::published_root_node(|| vl)
            .expect("a named VirtualList opts into publishing (default ListBox)");
        assert_eq!(node.name.as_deref(), Some("Rows"));
        assert_eq!(node.role, AxRole::ListBox, "default role is ListBox");

        let plain: VirtualList<RangeModel, EmptyLeaf> =
            virtual_list(RangeModel::new(0..3), |_: &usize, _| EmptyLeaf);
        let pnode = Widget::accessibility(&plain)
            .expect("plain virtual_list publishes a ListBox BY DEFAULT (container-default flip)");
        assert_eq!(pnode.role, AxRole::ListBox);
        assert!(
            pnode.name.is_none(),
            "unnamed until labeled — structural default"
        );
    });
}

#[test]
fn table_view_accessibility_label_publishes_named_node() {
    on_main(|| {
        let tv: TableView<MiniTable> = table_view(MiniTable::new()).accessibility_label("Contacts");
        let node = crate::common::published_root_node(|| tv)
            .expect("a named TableView opts into publishing (default ListBox)");
        assert_eq!(node.name.as_deref(), Some("Contacts"));
        assert_eq!(
            node.role,
            AxRole::ListBox,
            "default role is ListBox (closest shipped grid/collection role)"
        );

        let plain: TableView<MiniTable> = table_view(MiniTable::new());
        let pnode = Widget::accessibility(&plain)
            .expect("plain table_view publishes a ListBox BY DEFAULT (container-default flip)");
        assert_eq!(pnode.role, AxRole::ListBox);
        assert!(
            pnode.name.is_none(),
            "unnamed until labeled — structural default"
        );
    });
}

#[test]
fn tree_accessibility_label_publishes_named_tree() {
    on_main(|| {
        let t: Tree<MiniTree> = Tree::new(
            MiniTree {
                notifier: Default::default(),
                node: MiniNode,
            },
            openapp_widgets::TreeCell::display,
        )
        .accessibility_label("Files");
        let node = crate::common::published_root_node(|| t)
            .expect("a named Tree opts into publishing (default Tree)");
        assert_eq!(node.name.as_deref(), Some("Files"));
        assert_eq!(node.role, AxRole::Tree, "default role is Tree");

        let plain: Tree<MiniTree> = Tree::new(
            MiniTree {
                notifier: Default::default(),
                node: MiniNode,
            },
            openapp_widgets::TreeCell::display,
        );
        let pnode = Widget::accessibility(&plain)
            .expect("plain tree publishes a Tree node BY DEFAULT (container-default flip)");
        assert_eq!(pnode.role, AxRole::Tree);
        assert!(
            pnode.name.is_none(),
            "unnamed until labeled — structural default"
        );
    });
}

#[test]
fn selectable_row_accessibility_label_publishes_named_list_item_keeping_selected() {
    // w5-160 — a widget whose subject is its DECLARED name is read from the
    // published tree (mounted); a widget read directly is constructed in
    // its own `detached_build` (phase7.3 06c §3).
    on_main(|| {
        // Named + selected → ListItem role, name override, state.selected carry.
        let node = crate::common::published_root_node(|| {
            selectable_row(EmptyLeaf)
                .selected(Signal::new(true))
                .accessibility_label("Inbox")
        })
        .expect("a named SelectableRow opts into publishing (default ListItem)");
        assert_eq!(node.name.as_deref(), Some("Inbox"));
        assert_eq!(node.role, AxRole::ListItem, "default role is ListItem");
        assert!(
            node.state.selected,
            "the bound selected=true carry is preserved through the shorthand"
        );

        // Card J RE-DERIVATION: rows publish BY DEFAULT (unnamed until
        // the content-derived relation / an explicit label names them).
        let plain: SelectableRow =
            openapp_widget::build_arena::detached_build(|| selectable_row(EmptyLeaf));
        let plain_node = Widget::accessibility(&plain)
            .expect("plain selectable_row publishes by default (Card J flip)");
        assert_eq!(plain_node.role, AxRole::ListItem);
        assert!(plain_node.name.is_none(), "unnamed until labeled");
    });
}

#[test]
fn chip_group_accessibility_label_publishes_named_generic() {
    on_main(|| {
        let group: ChipGroup<String> =
            ChipGroup::new(Signal::new(vec![String::from("a"), String::from("b")]))
                .accessibility_label("Filters");
        let node = crate::common::published_root_node(|| group)
            .expect("a named ChipGroup opts into publishing (default Generic)");
        assert_eq!(node.name.as_deref(), Some("Filters"));
        assert_eq!(node.role, AxRole::Generic, "default role is Generic");

        let plain: ChipGroup<String> = ChipGroup::new(Signal::new(vec![String::from("a")]));
        let pnode = Widget::accessibility(&plain)
            .expect("plain ChipGroup publishes a Generic grouping node BY DEFAULT (flip)");
        assert_eq!(pnode.role, AxRole::Generic);
        assert!(
            pnode.name.is_none(),
            "unnamed until labeled — structural default"
        );
    });
}

// ─── always-published collections: shorthand OVERRIDES the name ───────────

#[test]
fn column_view_accessibility_label_names_the_navigator() {
    on_main(|| {
        let cv: ColumnView<MapTreeModel<u64, String>> = column_view(
            MapTreeModel::<u64, String>::new(0, String::from("root")),
            openapp_widgets::TreeCell::display,
        )
        .accessibility_label("Volumes");
        let node = crate::common::published_root_node(|| cv)
            .expect("ColumnView always publishes an AxRole::Tree node");
        assert_eq!(node.name.as_deref(), Some("Volumes"));
        assert_eq!(node.role, AxRole::Tree, "role unchanged (default Tree)");

        // no override → still unnamed but STILL published (unchanged pre-G14).
        let plain: ColumnView<MapTreeModel<u64, String>> = column_view(
            MapTreeModel::<u64, String>::new(0, String::from("root")),
            openapp_widgets::TreeCell::display,
        );
        let pnode = Widget::accessibility(&plain).expect("still published unnamed");
        assert_eq!(pnode.name, None, "None-name fallback preserved");
        assert_eq!(pnode.role, AxRole::Tree, "default role preserved");
    });
}

#[test]
fn calendar_view_accessibility_label_overrides_the_day_name() {
    on_main(|| {
        // Override wins over the formatted-date content name; role + selected
        // state carry unchanged.
        let cal: CalendarView = calendar_view(Signal::new(CalendarDate::from_ymd(2026, 4, 1)))
            .accessibility_label("Due date");
        let node = crate::common::published_root_node(|| cal)
            .expect("CalendarView always publishes an AxRole::ListBox node");
        assert_eq!(node.name.as_deref(), Some("Due date"), "override wins");
        assert_eq!(node.role, AxRole::ListBox, "role unchanged (ListBox)");
        assert!(
            !node.state.selected,
            "the container is never selected (heat 1 / U6-4)"
        );

        // no override → the container is unnamed (U6-4: it never echoes the
        // choice); the selected day ITEM carries the formatted date.
        let plain: CalendarView = calendar_view(Signal::new(CalendarDate::from_ymd(2026, 4, 1)));
        let pnode = Widget::accessibility(&plain).expect("still published");
        assert_eq!(
            pnode.name, None,
            "the NS-tier container carries no content name (U6-4)"
        );
        let pname = crate::common::selected_item_name(&plain)
            .expect("the selected day item carries the formatted date");
        assert!(
            !pname.is_empty(),
            "the prior content name (formatted selected day) is preserved when unset, got empty"
        );
        assert_eq!(pnode.role, AxRole::ListBox, "default role preserved");
    });
}
