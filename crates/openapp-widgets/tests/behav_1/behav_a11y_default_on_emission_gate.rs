//! **COMPLIANCE-BY-DEFAULT — the default-on emission STANDING GATE.**
//!
//! The doctrine of this wave: accessibility is OPT-OUT. Every INTERACTIVE or
//! INFORMATIVE widget must be perceivable + operable by an AT user with the
//! developer writing ZERO accessibility code — a widget built with NO a11y
//! builder must STILL publish an `accessibility()` node. The sibling
//! `behav_a11y_unnamed_interactive_control_audit` catches an interactive node
//! that publishes WITHOUT A NAME; THIS gate catches the prior failure — an
//! interactive widget that publishes NO NODE AT ALL when the developer wrote
//! nothing.
//!
//! ## The gate
//!
//! For every representative INTERACTIVE widget, constructed with ZERO
//! accessibility builders, `Widget::accessibility()` MUST return `Some(node)`
//! whose role is interactive. A widget that returns `None` here is a
//! doctrine violation: an AT user cannot perceive or operate it, and no
//! screen-reader pass surfaced the gap until now.
//!
//! ## The structural exemption + its marker convention
//!
//! A genuinely STRUCTURAL widget — a scroll VIEWPORT, a pure layout container —
//! correctly publishes `None` by default (its semantics live in its children /
//! the items it hosts, and a named-group node is opt-in via
//! `.accessibility_label(..)`). Such a widget is EXEMPT from the gate, and the
//! exemption is DECLARED here by listing it in `STRUCTURAL_EXEMPT` with a
//! one-line justification. `ScrollArea`'s opt-in shape is pinned separately by
//! `seam_p3_7_10_scrollarea_a11y_opt_in`; this gate re-affirms that a plain
//! layout `Column` and a bare `ScrollArea` publish nothing BY DESIGN — the
//! marker convention a future structural widget follows to opt out of the gate.
//!
//! AP#18: flipping any listed interactive widget's zero-builder
//! `accessibility()` back to `None` REDs its row here with a message naming the
//! widget. Adding a new interactive widget that returns `None` by default and
//! forgetting to make it perceivable will fail this gate (once its row is
//! added) rather than shipping a silent defect.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_model::{RangeModel, VecModel};
use openapp_paint::Color;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{AxRole, Widget};
use openapp_widgets::{
    calendar_view, checkbox, color_well, dial, dropdown, list_view, radio_group, scroll_area,
    segmented_control, switch, tab_panel, table_view, toggle_button, virtual_list, CalendarDate,
    ChipGroup, Column, DisclosureGroup, Slider, TableView, Tree,
};

use common::on_main;

/// The INTERACTIVE roles — a zero-builder widget publishing one of these is
/// perceivable + operable (the doctrine floor). Mirrors the
/// `unnamed_interactive_control_audit` partition.
fn is_interactive_role(role: AxRole) -> bool {
    matches!(
        role,
        AxRole::Button
            | AxRole::Checkbox
            | AxRole::Switch
            | AxRole::Slider
            | AxRole::RadioButton
            | AxRole::TextField
            | AxRole::MultilineTextField
            | AxRole::ComboBox
            | AxRole::MenuItem
            | AxRole::Tab
            | AxRole::SpinButton
            | AxRole::ColorWell
    )
}

/// Assert one interactive widget publishes a perceivable node with ZERO a11y
/// builders.
fn assert_default_on(label: &str, w: &dyn Widget) {
    let node = w.accessibility().unwrap_or_else(|| {
        panic!(
            "DEFAULT-ON VIOLATION: `{label}` was built with NO accessibility \
             builder yet its accessibility() returned None — an AT user cannot \
             perceive or operate it. Compliance-by-default requires an \
             interactive widget to publish a node with zero dev effort. If this \
             widget is genuinely STRUCTURAL, add it to STRUCTURAL_EXEMPT with a \
             justification instead."
        )
    });
    assert!(
        is_interactive_role(node.role),
        "`{label}` published a NON-interactive role {:?} by default; the gate \
         expects an interactive role for an interactive widget",
        node.role
    );
}

#[test]
fn every_interactive_widget_publishes_a_node_with_zero_dev_effort() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Each row: (label, widget) built with NO `.accessibility*` call.
            // A name arrives from content (toggle_button/checkbox label) or the
            // widget is intrinsically operable (slider/dial/switch/colorwell);
            // NONE calls an accessibility builder.
            assert_default_on(
                "toggle_button(\"Bold\")",
                &toggle_button("Bold", Signal::new(false)),
            );
            assert_default_on("switch()", &switch(Signal::new(false)));
            assert_default_on(
                "checkbox(\"Enable\")",
                &checkbox("Enable", Signal::new(false)),
            );
            assert_default_on("Slider::new(sig)", &Slider::new(Signal::new(5.0_f32)));
            assert_default_on("dial(sig)", &dial(Signal::new(5.0_f32)));
            assert_default_on(
                "color_well(sig)",
                &color_well(Signal::new(Some(Color::rgb(128, 128, 128)))),
            );
            // Collapsible / popup-trigger family — the item-1 expand/collapse
            // widgets are also perceivable by default (name-from-content /
            // value readout).
            assert_default_on(
                "DisclosureGroup::new(\"Advanced\", sig)",
                &DisclosureGroup::new("Advanced", Signal::new(false)),
            );
            assert_default_on(
                "dropdown(sig).option(..)",
                &dropdown(Signal::new("a")).option("a", "Apple"),
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// STRUCTURAL EXEMPTIONS — genuinely-INERT structural wrappers correctly publish
// None by default. The exemption is NARROW: a COLLECTION widget (one that
// implements `accessibility_items` or holds a selection model) is NOT exempt —
// it MUST publish its structural node by default (see the collection gate
// below). The only survivors are pure layout/transport wrappers whose
// semantics live entirely in their children. Each is DECLARED here with a
// justification (the marker convention); a structural wrapper's own node is
// opt-in via `.accessibility_label` (a NAMED group).
// ════════════════════════════════════════════════════════════════════════
const STRUCTURAL_EXEMPT: &[&str] = &[
    // ScrollArea: a scroll VIEWPORT is a transport, not a semantic node; its
    // content publishes independently. Opt-in named via `.accessibility_label`.
    // Pinned by seam_p3_7_10_scrollarea_a11y_opt_in.
    "ScrollArea",
    // Column: a pure vertical layout container. Transparent by default; a
    // section landmark is opt-in via `.accessibility_label` (a NAMED group).
    "Column",
];

#[test]
fn structural_widgets_are_exempt_and_publish_nothing_by_default() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The exemption is REAL: a bare structural widget publishes None.
            // (If a future refactor makes one of these publish by default, this
            // row REDs — forcing the exemption list to stay honest.) Construction
            // that adopts children needs an ambient build arena (phase7.3).
            openapp_widget::build_arena::detached_build(|| {
                assert!(
                    Widget::accessibility(&Column::new()).is_none(),
                    "a plain layout Column must publish NOTHING by default \
                     (structural exemption)"
                );
                assert!(
                    Widget::accessibility(&scroll_area(Column::new())).is_none(),
                    "a bare ScrollArea viewport must publish NOTHING by default \
                     (structural exemption; opt-in via .accessibility_label)"
                );
            });
            // The exemption set is non-empty + documented.
            assert!(
                STRUCTURAL_EXEMPT.contains(&"ScrollArea") && STRUCTURAL_EXEMPT.contains(&"Column"),
                "the structural exemption set must document each exempt widget"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// COLLECTION GATE — the container-default flip's standing audit. A collection
// widget (implements `accessibility_items` or holds a selection model) is NOT
// structural-exempt: it MUST publish a structural CONTAINER node by DEFAULT so
// an UNNAMED collection is enumerable + operable. This gate FAILS if someone
// reverts the flip (restores a `return None;` opt-in gate) on any collection.
// ════════════════════════════════════════════════════════════════════════

/// The CONTAINER roles a collection publishes by default — non-interactive
/// structural roles that host the collection's item children.
fn is_collection_container_role(role: AxRole) -> bool {
    matches!(
        role,
        AxRole::ListBox | AxRole::Tree | AxRole::TabList | AxRole::Generic | AxRole::RadioGroup
    )
}

/// Assert one collection widget publishes a structural container node with ZERO
/// a11y builders. The name is NOT required (a structural role carries no name
/// requirement — VoiceOver announces the role + the selection readout).
fn assert_collection_default_on(label: &str, w: &dyn Widget) {
    let node = w.accessibility().unwrap_or_else(|| {
        panic!(
            "COLLECTION DEFAULT-ON VIOLATION: `{label}` was built with NO \
             accessibility builder yet its accessibility() returned None — an AT \
             user cannot enumerate or operate the collection. A collection \
             widget MUST publish its structural container node by default (the \
             container-default flip); the opt-OUT is `.accessibility_hidden()`."
        )
    });
    assert!(
        is_collection_container_role(node.role),
        "`{label}` published a NON-container role {:?} by default; a collection \
         widget must publish a structural container role",
        node.role
    );
}

// ── Minimal TableModel (0 rows/cols — the a11y node reads only row_count) ──
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GateCol;
struct GateTable {
    columns: Vec<openapp_model::ColumnSpec<GateCol>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}
impl openapp_model::TableModel for GateTable {
    type Item = GateCol;
    type ColumnId = GateCol;
    fn row_count_untracked(&self) -> usize {
        3
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<GateCol>] {
        &self.columns
    }
    fn cell_untracked(&self, _row: usize, _col: GateCol) -> Option<GateCol> {
        None
    }
}

impl openapp_model::ModelPublisher for GateTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// ── Minimal BasicTreeModel (single node) ──────────────────────────────────
#[derive(Clone)]
struct GateNode;
impl GateNode {
    fn label(&self) -> &str {
        "root"
    }
    fn is_expandable(&self) -> bool {
        false
    }
}

impl std::fmt::Display for GateNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct GateTree {
    notifier: openapp_model::TreeNotifier,
    node: GateNode,
}
impl openapp_model::TreeNavigation for GateTree {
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

impl openapp_model::ModelPublisher for GateTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for GateTree {
    type Item = GateNode;

    fn parent_untracked(&self, _id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, _id)
    }

    fn item_untracked(&self, _id: u32) -> Option<GateNode> {
        let node: &GateNode = { &self.node };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, _id: u32) -> bool {
        let node: &GateNode = { &self.node };
        node.is_expandable()
    }
}

#[test]
fn every_collection_widget_publishes_a_container_node_with_zero_dev_effort() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            // Each collection is built with NO `.accessibility*` call. The
            // template widget type is never built by `accessibility()` (only by
            // `accessibility_items`), so a `Column` placeholder suffices.
            // `tab_panel`'s `.tab(..)` adopts body content at construction, so
            // the whole block runs inside an ambient build arena (phase7.3).
            openapp_widget::build_arena::detached_build(|| {
                assert_collection_default_on(
                    "list_view(..)",
                    &list_view(VecModel::from(vec![1, 2, 3]), |_: &i32, _| Column::new()),
                );
                assert_collection_default_on(
                    "virtual_list(..)",
                    &virtual_list(RangeModel::new(0..3), |_: &usize, _| Column::new()),
                );
                assert_collection_default_on(
                    "table_view(..)",
                    &table_view(GateTable {
                        columns: Vec::new(),
                        notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
                    }) as &TableView<GateTable>,
                );
                assert_collection_default_on(
                    "Tree::new(..)",
                    &Tree::new(
                        GateTree {
                            notifier: Default::default(),
                            node: GateNode,
                        },
                        openapp_widgets::TreeCell::display,
                    ),
                );
                assert_collection_default_on(
                    "segmented_control(..)",
                    &segmented_control(Signal::new(0u8))
                        .segment(0u8, "A")
                        .segment(1u8, "B"),
                );
                assert_collection_default_on(
                    "ChipGroup::new(..)",
                    &ChipGroup::new(Signal::new(vec![1, 2, 3])),
                );
                assert_collection_default_on(
                    "calendar_view(..)",
                    &calendar_view(Signal::new(CalendarDate::from_ymd(2026, 1, 1))),
                );
                assert_collection_default_on(
                    "tab_panel(..)",
                    &tab_panel(Signal::new(0u8))
                        .tab(0u8, "One", Column::new())
                        .tab(1u8, "Two", Column::new()),
                );
                // a11y-airtight NS-tier — a RadioGroup publishes its structural
                // RadioGroup container node by default (its per-option
                // RadioButton items realize through it), with ZERO a11y builders.
                assert_collection_default_on(
                    "radio_group(..)",
                    &radio_group(Signal::new(0u8))
                        .option(0u8, "A")
                        .option(1u8, "B"),
                );
            });
        });
    });
}
