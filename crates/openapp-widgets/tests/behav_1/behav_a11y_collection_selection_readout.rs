//! **a11y-airtight (container per-item AX nodes, part A) — the P1
//! "selection is inaudible" fix.**
//!
//! The virtualized collection containers (`ListView`, `TableView`,
//! `VirtualList`) are single arena leaves: their rows/cells are pure transient
//! paint output that never mint an arena `WidgetId`, so the accessibility
//! publish walk (which derives AX topology from `Widget::children()` alone)
//! structurally cannot expose per-row `ListBoxOption` child nodes without
//! destroying virtualization. Pre-fix each container published ONE bare
//! `AxState::default` node — the live selection was NEVER reflected, so an AT
//! user could not hear which row was selected.
//!
//! The fix (the `CalendarView` `name = selected-day` precedent applied to a
//! flat collection — see `openapp_widgets::collection_a11y`) folds the live
//! selection into the container node's `value` readout. The container carries
//! no `state.selected` (a11y-airtight NS-tier: only a per-row item is selected,
//! never the collection container) — `value` alone speaks the selection's
//! position within the set (`"Row 4 of 20"`), its cardinality
//! (`"3 of 20 selected"`), or — with nothing selected — the collection size
//! (`"20 items"`).
//!
//! # Observables (band-aid-immune)
//!
//! Every witness asserts the REAL translated `accesskit::Node` fields
//! (`ak.value()` / `ak.is_selected()`) via the public
//! `openapp_a11y::ax_node_to_accesskit` — never a source string — AND proves the
//! readout is LIVE by flipping the selection `Signal` and re-reading (a
//! hardcoded value cannot track the flip). The final witness drives the REAL
//! runtime publish path: a programmatic selection flip must republish the
//! container node with the fresh readout to a recording AT adapter (the
//! paint-dirty → `ax_dirty_set` republish chain, requirement point 3).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_geo::Size;
use openapp_model::{
    ColumnSpec, Notifier, Selection, SelectionMode, TableChange, TableModel, VecModel,
};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{list_view, table_view, virtual_list, ListView, TableView, VirtualList};

// ─── Minimal leaf row/cell template ───────────────────────────────────────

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

/// A model of `n` string rows — the collection whose size + selection the
/// container node speaks.
fn rows(n: usize) -> VecModel<String> {
    VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>())
}

// ─── Minimal TableModel with a configurable row count ─────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Col;

struct RowsTable {
    row_count: usize,
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}
impl RowsTable {
    fn new(row_count: usize) -> Self {
        // The a11y container node reads only `row_count`, never `columns`, and
        // this witness exercises `accessibility()` (no paint/tick), so an empty
        // column set suffices — mirrors `behav_g14h_b3`'s `MiniTable`.
        Self {
            row_count,
            columns: Vec::new(),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for RowsTable {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.row_count
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<String> {
        (row < self.row_count).then(|| format!("cell {row}"))
    }
}

impl openapp_model::ModelPublisher for RowsTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// ─── ListView ─────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=mechanism-witness; mechanism=ListView container node reflects the LIVE Selection signal into accesskit value (container carries NO is_selected; unselected size floor → single positional → multi cardinality)
#[test]
fn list_view_container_node_speaks_live_selection() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let sel = Signal::new(Selection::default());
            let lv: ListView<VecModel<String>, EmptyLeaf, String> =
                list_view(rows(20), |_: &String, _| EmptyLeaf)
                    .selection(sel.clone(), |s: &String| s.clone())
                    .accessibility_label("Messages");
            let h_lv = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || lv,
            );

            // Nothing selected → the size floor, not selected.
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_lv).expect("named list publishes"),
            );
            assert_eq!(ak.role(), accesskit::Role::ListBox);
            assert_eq!(ak.label(), Some("Messages"));
            assert_eq!(
                ak.value(),
                Some("20 items"),
                "an unselected list container must speak its size floor"
            );
            assert_ne!(
                ak.is_selected(),
                Some(true),
                "no selection ⇒ the container must not report selected"
            );

            // Select row 3 → 1-based positional readout + selected. A hardcoded
            // value cannot track this flip.
            sel.update(|s| s.click("row 3".to_string()));
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_lv).expect("named list publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("Row 4 of 20"),
                "selecting row index 3 must be spoken as its 1-based position \
                 within the set — the P1 'selection is inaudible' fix"
            );
            assert_ne!(
                ak.is_selected(),
                Some(true),
                "a11y-airtight NS-tier — the ListBox CONTAINER is NEVER \
                 `selected`; the selection is spoken by the `value` readout \
                 above and carried by the per-row item nodes."
            );

            // A second (modifier) click → multi-selection cardinality.
            sel.update(|s| {
                s.set_mode(SelectionMode::Multiple);
                s.modifier_click("row 7".to_string());
            });
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_lv).expect("named list publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("2 of 20 selected"),
                "a multi-selection must speak its cardinality against the set"
            );
        });
    });
}

// ─── TableView ────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=mechanism-witness; mechanism=TableView container node reflects the LIVE single-selection Option<usize> into accesskit value (container carries NO is_selected)
#[test]
fn table_view_container_node_speaks_live_selection() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let sel = Signal::new(openapp_model::Selection::<usize>::default());
            let tv: TableView<RowsTable> = table_view(RowsTable::new(12))
                .selection(sel.clone(), |table_row| table_row.index())
                .accessibility_label("Contacts");
            let h_tv = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || tv,
            );

            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tv).expect("named table publishes"),
            );
            assert_eq!(ak.role(), accesskit::Role::ListBox);
            assert_eq!(
                ak.value(),
                Some("12 items"),
                "an unselected table must speak its row-count floor"
            );
            assert_ne!(ak.is_selected(), Some(true));

            // Select row 5 → positional readout + selected.
            sel.set(openapp_model::Selection::single(5));
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tv).expect("named table publishes"),
            );
            assert_eq!(
                ak.value(),
                Some("Row 6 of 12"),
                "selecting table row 5 must be spoken as its 1-based position"
            );
            assert_ne!(
                ak.is_selected(),
                Some(true),
                "a11y-airtight NS-tier — the table CONTAINER is NEVER `selected`; \
                 the selection is spoken by the `value` readout and carried by \
                 the per-row item nodes."
            );

            // Clear the selection → back to the size floor.
            sel.set(openapp_model::Selection::default());
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_tv).expect("named table publishes"),
            );
            assert_eq!(ak.value(), Some("12 items"));
            assert_ne!(ak.is_selected(), Some(true));
        });
    });
}

// ─── VirtualList ──────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=mechanism-witness; mechanism=VirtualList (no selection model) container node speaks the collection size so an AT user perceives the list's extent
#[test]
fn virtual_list_container_node_speaks_collection_size() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let vl: VirtualList<VecModel<String>, EmptyLeaf> =
                virtual_list(rows(7), |_: &String, _| EmptyLeaf).accessibility_label("Rows");
            let h_vl = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || vl,
            );
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_vl).expect("named list publishes"),
            );
            assert_eq!(ak.role(), accesskit::Role::ListBox);
            assert_eq!(
                ak.value(),
                Some("7 items"),
                "a paint-only VirtualList must at least speak its size so an AT \
                 user perceives the collection's extent"
            );

            // Singular-aware floor.
            let one: VirtualList<VecModel<String>, EmptyLeaf> =
                virtual_list(rows(1), |_: &String, _| EmptyLeaf).accessibility_label("Solo");
            let h_one = crate::common::mount(
                openapp_geo::Size {
                    width: 640.0,
                    height: 480.0,
                },
                move || one,
            );
            let ak = ax_node_to_accesskit(
                &crate::common::published_root(&h_one).expect("named list publishes"),
            );
            assert_eq!(ak.value(), Some("1 item"));

            // container-default flip: a plain (unnamed) VirtualList STILL
            // publishes its structural ListBox + size readout (name None), so
            // the collection is never AT-invisible.
            let plain: VirtualList<VecModel<String>, EmptyLeaf> =
                virtual_list(rows(3), |_: &String, _| EmptyLeaf);
            let ak = ax_node_to_accesskit(
                &Widget::accessibility(&plain)
                    .expect("plain virtual_list publishes a ListBox BY DEFAULT"),
            );
            assert_eq!(ak.role(), accesskit::Role::ListBox);
            assert_eq!(ak.label(), None, "unnamed structural default");
            assert_eq!(ak.value(), Some("3 items"), "still speaks its size");
        });
    });
}

// ─── Wire republish (requirement point 3) ─────────────────────────────────

/// Recording adapter — captures every incremental publish `tick` forwards, so
/// the witness asserts exactly what a live AT client would receive.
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

// SEAM-TEST-TAXONOMY: cell=A11Y-COLLECTION × L8; kind=mechanism-witness; mechanism=a programmatic selection flip REPUBLISHES the ListView container node with the fresh readout through the live tick publish (paint-dirty → ax_dirty_set → incremental TreeUpdate on the adapter wire), NO manual ax_dirty seeding
#[test]
fn list_view_selection_flip_republishes_readout_through_the_wire() {
    on_main(|| {
        // The readout routes through the compiled-in widget i18n catalog; these
        // tests construct widgets without the app bootstrap, so install the
        // bundled catalog (idempotent) or `tr!` degrades to the key literal.
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(7301).unwrap()));
            let sel = Signal::new(Selection::default());
            let lv: ListView<VecModel<String>, EmptyLeaf, String> =
                list_view(rows(20), |_: &String, _| EmptyLeaf)
                    .selection(sel.clone(), |s: &String| s.clone())
                    .accessibility_label("Messages");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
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

            // Flip the selection programmatically — then ONE ordinary frame,
            // NO manual ax_dirty seeding. The live chain under test: the
            // ListView paint's `self.selection.get()` PaintOnly edge → the
            // signal-dirty drain inserts the published container into
            // ax_dirty_set → the tick's incremental publish emits it → the
            // adapter wire.
            sel.update(|s| s.click("row 3".to_string()));
            frame(&mut rt);

            let recorded = updates.borrow();
            let spoke_new_readout = recorded.iter().any(|u| {
                u.nodes.iter().any(|(_, n)| {
                    n.role() == accesskit::Role::ListBox && n.value() == Some("Row 4 of 20")
                })
            });
            assert!(
                spoke_new_readout,
                "after a selection flip a live tick publish must carry the \
                 ListBox container node with the fresh 'Row 4 of 20' readout to \
                 the adapter (got {} updates, {} total nodes) — if the \
                 paint-dirty → ax_dirty_set chain drops the container, VoiceOver \
                 keeps announcing stale/empty selection",
                recorded.len(),
                recorded.iter().map(|u| u.nodes.len()).sum::<usize>()
            );
        });
    });
}
