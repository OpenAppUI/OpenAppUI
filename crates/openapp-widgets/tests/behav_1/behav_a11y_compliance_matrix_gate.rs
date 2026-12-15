//! **COMPLIANCE MATRIX — the a11y campaign's rot-proofing CAPSTONE, promoted
//! into a standing SHIP-GATE.**
//!
//! The sibling [`behav_a11y_default_on_emission_gate`] pins ONE facet (a
//! representative interactive/collection widget publishes *a node at all* with
//! zero dev effort). THIS gate promotes the whole compliance MATRIX into a
//! standing catalog-complete ship-gate: it enumerates the ENTIRE public widget
//! catalog (every free-fn constructor re-exported from
//! `crates/openapp-widgets/src/lib.rs`) and, per widget, pins the accessibility
//! FACET CONTRACT — role, name, state coherence, actions, items, and (for a
//! representative mounted sample) on-screen bounds.
//!
//! ## Why this is the capstone
//!
//! The wave's earlier tests each pin one slice — `behav_a11y_b1_*` (inputs),
//! `behav_a11y_b2_*` (pickers), `cov_a11y_zero_dev_effort_acceptance`
//! (end-to-end), `ax_action_surface_exhaustive_band_aid_immune` (the inbound
//! action surface), the collection-item consumer tests. What was MISSING was a
//! single gate that (a) knows the WHOLE catalog and (b) FAILS THE BUILD when a
//! NEW widget lands un-enrolled. That is the rot the campaign's compliance-
//! by-default doctrine is exposed to: a contributor adds `pub use foo::{foo,
//! Foo};` and ships an inoperable, unnamed, action-free node with nobody the
//! wiser. This gate closes that: the [`catalog_is_an_exact_bijection_with_the_source_census`]
//! test re-derives the constructor census from the source at test-runtime and
//! fails — NAMING the new constructor — until it is enrolled in [`CATALOG`]
//! below with an explicit facet classification.
//!
//! ## The facet contract (asserted through REAL accesskit nodes)
//!
//! Every facet assertion goes through the widget's live
//! `Widget::accessibility()` / `Widget::accessibility_items()` payload and the
//! real `openapp_a11y::ax_node_to_accesskit` translator + `accesskit::Node`
//! getters — never a source string, never a mirror of a production `match`:
//!
//! - **role** — an interactive/collection/informative widget publishes a
//!   non-`Decorative` role; a genuinely STRUCTURAL widget (layout / transport
//!   wrapper) is exempt and marked with a one-line rationale.
//! - **name** — `Some`, or derivable-by-context (name-from-content, an
//!   intrinsically-operable control announcing via `value`, a structural role
//!   that carries no name requirement) — encoded per-widget.
//! - **state coherence** — a stateful widget publishes the state field its
//!   paint reads: `checked` (checkbox/switch/toggle), `numeric`
//!   (slider/dial/spin), `expanded` (disclosure/dropdown), selection on a
//!   collection.
//! - **actions** — an activatable role declares `Click`+`Focus`; an adjustable
//!   role with a numeric range declares `Increment`/`Decrement`/`SetValue`; an
//!   expandable node declares `Expand`/`Collapse` — asserted via the real
//!   `accesskit::Node::supports_action` getter (the exact bitmask the vendored
//!   macOS adapter gates every `NSAccessibility` action on). This reuses the
//!   declared==handled action surface pinned by
//!   `ax_action_surface_exhaustive_band_aid_immune`.
//! - **items** — a collection widget publishes `accessibility_items` carrying
//!   the honest full `total` and per-item `position`, and — once MOUNTED — a
//!   real on-screen `rect` per item, lying INSIDE its own container's box. A
//!   frameless synthetic item is `NSRect::ZERO` on macOS: enumerable but
//!   unreachable by the accessibility cursor, unclickable by Voice Control,
//!   untrackable by the magnifier (the live-VoiceOver finding).
//!   [`mounted_collection_items_carry_on_screen_rects`] is the standing gate
//!   that stops a FUTURE collection shipping frameless — or misplaced — items;
//!   it detects items STRUCTURALLY (`position_in_set`, which `attach_items`
//!   stamps on every item it mints) rather than by a role allow-list, so a
//!   collection that invents a new item role is enrolled automatically.
//! - **bounds** — a mounted representative sample publishes nodes carrying the
//!   committed layout rect through `publish_full_ax_tree` (per-widget mounting
//!   is a representative sample; the emission facets above cover the WHOLE
//!   catalog by category, and the census guarantees every widget is assigned a
//!   category whose contract a live representative asserts).
//!
//! ## The marker convention for exemptions
//!
//! Every non-obvious classification carries a single-line rationale in the
//! `why` column of its [`CATALOG`] row (the house marker-comment idiom). A
//! STRUCTURAL widget's exemption from the role/name/action facets is that
//! rationale; a NonWidget helper's exemption from being a widget at all is its
//! rationale. The failure messages name the widget + the facet + the fix or
//! exemption path.
//!
//! DO NOT `#[ignore]` this file or delete a row to make it pass: a deleted row
//! REDs [`catalog_is_an_exact_bijection_with_the_source_census`]; adding a row
//! is the deliberate act that forces a contributor to classify a new widget's
//! accessibility facets.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::collections::BTreeSet;
use std::time::Duration;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_model::{RangeModel, VecModel};
use openapp_paint::Color;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::build_arena::detached_build;
use openapp_widget::{AccessibilityNode, Widget, WidgetApp};
use openapp_widgets::{
    avatar, button, calendar_view, checkbox, color_well, column, container, dial, divider,
    dropdown, grid, lcd_display, list_view, range_slider, rich_text_area, rich_text_field, row,
    scroll_area, segmented_control, sheet_view, spacer, stack, switch, tab_panel, table_view, text,
    text_area, text_field, toggle_button, virtual_list, CalendarDate, Column, DisclosureGroup,
    Slider, TableView, Tree,
};

use common::on_main;

// ════════════════════════════════════════════════════════════════════════
// THE MATRIX — the widget-catalog facet classification.
// ════════════════════════════════════════════════════════════════════════

/// The accessibility FACET CLASS a catalog constructor belongs to. Each widget
/// class carries a distinct facet contract, asserted on a live representative
/// below; `NonWidget` is the escape hatch for a re-exported free fn that is not
/// a widget constructor (an installer, a projection helper, a `Signal` factory,
/// a side-effecting enqueue).
#[path = "../style_support/ax_catalog.rs"]
mod ax_catalog;
use ax_catalog::{Kind, CATALOG, EXPECTED_CATALOG_LEN};

// Shared test support: each family consumes a different census adapter.
#[allow(dead_code)]
#[path = "../style_support/census_identities.rs"]
mod census_identities;

// ════════════════════════════════════════════════════════════════════════
// ENROLLMENT GATE — the census bijection (a new widget FAILS until enrolled).
// ════════════════════════════════════════════════════════════════════════

/// Re-derive the public free-fn constructor census from the crate-root source
/// at test-runtime. Extracts every snake_case identifier re-exported by a
/// top-level `pub use …;` statement (brace groups + single-item tails; `x as y`
/// takes `y`), EXCLUDING comment lines (a trimmed line must START with
/// `pub use`, so a `// pub use tree::{tree, Tree}` doc-comment example does not
/// pollute the census). This is the SAME derivation the classification above
/// mirrors; any divergence fails the bijection loudly.
///
/// THE ENROLLMENT GATE. Re-derives the constructor census from the live source
/// and asserts an EXACT bijection with [`CATALOG`]. A new `pub use foo::{foo,
/// Foo};` adds `foo` to the census; if it is not enrolled in `CATALOG` this
/// FAILS naming `foo` — forcing the contributor to classify the new widget's
/// accessibility facets (or mark it `Kind::NonWidget`) before it can ship.
#[test]
fn catalog_is_an_exact_bijection_with_the_source_census() {
    let census = census_identities::constructors();
    let classified: BTreeSet<String> = CATALOG.iter().map(|(name, ..)| name.to_string()).collect();

    // Every classified row appears exactly once (no dup).
    assert_eq!(
        CATALOG.len(),
        classified.len(),
        "CATALOG has duplicate constructor rows: {} rows vs {} distinct names",
        CATALOG.len(),
        classified.len()
    );

    let unenrolled: Vec<&String> = census.difference(&classified).collect();
    assert!(
        unenrolled.is_empty(),
        "UN-ENROLLED widget constructor(s) {unenrolled:?} — a new public \
         constructor shipped without an accessibility facet classification. \
         Add a row to CATALOG naming its Kind (Interactive/Adjustable/\
         Expandable/TextInput/Collection/Informative/Trigger/Structural) with a \
         one-line rationale, or Kind::NonWidget if it is not a widget."
    );
    let stale: Vec<&String> = classified.difference(&census).collect();
    assert!(
        stale.is_empty(),
        "STALE CATALOG row(s) {stale:?} — these constructors are no longer \
         re-exported from the crate root. Remove their CATALOG rows."
    );

    assert_eq!(
        CATALOG.len(),
        EXPECTED_CATALOG_LEN,
        "catalog size changed ({} vs EXPECTED_CATALOG_LEN {}). Bump \
         EXPECTED_CATALOG_LEN deliberately together with the CATALOG edit.",
        CATALOG.len(),
        EXPECTED_CATALOG_LEN
    );
}

/// Every WIDGET `Kind` (i.e. not `NonWidget`) present in the catalog is
/// exercised by at least one LIVE representative facet test in this file. This
/// couples the census (every constructor is assigned a Kind) to the live facet
/// assertions (every Kind's contract is proven on a real node) — so the
/// emission facets cover the WHOLE catalog by category. The set below is the
/// list of Kinds whose contract a `#[test]` in this file live-asserts; if a new
/// Kind is added to the catalog it must gain a live representative here.
#[test]
fn every_widget_kind_has_a_live_representative() {
    const LIVE_KINDS: &[Kind] = &[
        Kind::Interactive,
        Kind::Adjustable,
        Kind::Expandable,
        Kind::TextInput,
        Kind::Collection,
        Kind::Grid,
        Kind::Informative,
        Kind::Trigger,
        Kind::Structural,
    ];
    let mut catalog_widget_kinds: BTreeSet<&str> = BTreeSet::new();
    for (_name, kind, _why) in CATALOG {
        if *kind != Kind::NonWidget {
            catalog_widget_kinds.insert(kind_name(*kind));
        }
    }
    let live: BTreeSet<&str> = LIVE_KINDS.iter().map(|k| kind_name(*k)).collect();
    let uncovered: Vec<&&str> = catalog_widget_kinds.difference(&live).collect();
    assert!(
        uncovered.is_empty(),
        "widget Kind(s) {uncovered:?} appear in CATALOG but have NO live \
         representative facet test in this file — add one so the emission \
         facets cover the whole catalog by category."
    );
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Interactive => "Interactive",
        Kind::Adjustable => "Adjustable",
        Kind::Expandable => "Expandable",
        Kind::TextInput => "TextInput",
        Kind::Collection => "Collection",
        Kind::Grid => "Grid",
        Kind::Informative => "Informative",
        Kind::Trigger => "Trigger",
        Kind::Structural => "Structural",
        Kind::NonWidget => "NonWidget",
    }
}

// ════════════════════════════════════════════════════════════════════════
// FACET HELPERS — every assertion travels through a REAL accesskit node.
// ════════════════════════════════════════════════════════════════════════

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

fn node_of(label: &str, w: &dyn Widget) -> AccessibilityNode {
    w.accessibility().unwrap_or_else(|| {
        panic!(
            "ROLE FACET VIOLATION: `{label}` published NO accessibility() node. \
             An operable/informative widget must publish a node with zero dev \
             effort; a genuinely structural widget must be classified \
             Kind::Structural in CATALOG."
        )
    })
}

/// Assert the ACTIONS facet: the widget's translated accesskit node declares
/// exactly the actions its role/state warrant (via the real
/// `supports_action` getter — the bitmask the macOS adapter gates on).
// The runtime publishes the bound action table; this helper observes the
// actual mounted node.
fn published_of(
    label: &str,
    widget: impl Widget + 'static,
) -> (AccessibilityNode, accesskit::Node) {
    let semantic = node_of(label, &widget);
    let mut h = {
        let __w606_mount_app =
            openapp_widget::WidgetApp::new_once(move || openapp_widget::WidgetApp::root(widget));
        let __w606_mount_size = openapp_geo::Size {
            width: 1000.0,
            height: 400.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rt = h.app().runtime(h.window_id()).unwrap();
    let root = rt.root().unwrap();
    let node = rt
        .publish_full_ax_tree()
        .into_accesskit()
        .nodes
        .into_iter()
        .find(|(id, _)| id.0 == root.raw().get())
        .expect("actual root publication")
        .1;
    (semantic, node)
}
fn assert_declares(label: &str, node: &accesskit::Node, action: accesskit::Action) {
    assert!(
        node.supports_action(action),
        "{label}: actual publication lacks {action:?}"
    );
}

// ════════════════════════════════════════════════════════════════════════
// INTERACTIVE facet — role interactive, name derivable, Click + Focus.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn interactive_widgets_publish_operable_named_nodes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for (label, (node, published)) in [
                ("button", published_of("button", button("OK"))),
                (
                    "toggle_button",
                    published_of("toggle_button", toggle_button("Bold", Signal::new(false))),
                ),
                (
                    "checkbox",
                    published_of("checkbox", checkbox("Enable", Signal::new(false))),
                ),
            ] {
                assert!(is_interactive_role(node.role), "{label}: interactive role");
                assert!(
                    node.name.as_deref().is_some_and(|name| !name.is_empty()),
                    "{label}: derived name"
                );
                assert_declares(label, &published, accesskit::Action::Click);
                assert_declares(label, &published, accesskit::Action::Focus);
            }
            let (sw, published) = published_of("switch", switch(Signal::new(false)));
            assert_eq!(sw.role, AxRole::Switch);
            assert!(sw.state.checked.is_some(), "checked state remains coherent");
            assert_declares("switch", &published, accesskit::Action::Click);
            assert_declares("switch", &published, accesskit::Action::Focus);
            let (cw, published) = published_of(
                "color_well",
                color_well(Signal::new(Some(Color::rgb(128, 128, 128)))),
            );
            assert_eq!(cw.role, AxRole::ColorWell);
            assert_declares("color_well", &published, accesskit::Action::Click);
            assert_declares("color_well", &published, accesskit::Action::Focus);
        });
    });
}

#[test]
fn interactive_stateful_widgets_publish_checked_state() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // STATE COHERENCE: checkbox/switch/toggle publish `checked` (the
            // bit their paint renders + the AT announces).
            assert!(
                node_of("checkbox", &checkbox("Enable", Signal::new(false)))
                    .state
                    .checked
                    .is_some(),
                "STATE COHERENCE: checkbox must publish `checked`"
            );
            assert!(
                node_of("switch", &switch(Signal::new(false)))
                    .state
                    .checked
                    .is_some(),
                "STATE COHERENCE: switch must publish `checked`"
            );
            assert!(
                node_of("toggle_button", &toggle_button("Bold", Signal::new(false)))
                    .state
                    .checked
                    .is_some(),
                "STATE COHERENCE: toggle_button must publish `checked` (the latch)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// ADJUSTABLE facet — Slider role + numeric range + Inc/Dec/SetValue.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn adjustable_widgets_publish_numeric_range_and_adjust_actions() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for (label, (node, published)) in [
                (
                    "Slider",
                    published_of("Slider", Slider::new(Signal::new(5.0f32))),
                ),
                ("dial", published_of("dial", dial(Signal::new(5.0f32)))),
                (
                    "range_slider",
                    published_of("range_slider", range_slider(Signal::new((2.0f32, 8.0f32)))),
                ),
            ] {
                assert_eq!(node.role, AxRole::Slider, "{label}: role");
                assert!(node.state.numeric.is_some(), "{label}: numeric range");
                for action in [
                    accesskit::Action::Increment,
                    accesskit::Action::Decrement,
                    accesskit::Action::SetValue,
                ] {
                    assert_declares(label, &published, action);
                }
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// EXPANDABLE facet — expanded tri-state + Expand/Collapse.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn expandable_widgets_publish_expanded_state_and_expand_action() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (disc, published) = published_of(
                "DisclosureGroup",
                DisclosureGroup::new("Advanced", Signal::new(false)),
            );
            assert_eq!(disc.state.expanded, Some(false));
            assert_declares("DisclosureGroup", &published, accesskit::Action::Expand);
            assert!(!published.supports_action(accesskit::Action::Collapse));
            let (dd, published) =
                published_of("dropdown", dropdown(Signal::new("a")).option("a", "Apple"));
            match dd.state.expanded {
                Some(false) => assert_declares("dropdown", &published, accesskit::Action::Expand),
                Some(true) => assert_declares("dropdown", &published, accesskit::Action::Collapse),
                None => panic!("dropdown must publish expanded state"),
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// TEXTINPUT facet — text-input role carrying the content value.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn text_inputs_publish_text_role_carrying_value() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        scope.run(|| {
            let tf = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "hello".to_string(),
            )))
            .build();
            let n = node_of("text_field", &tf);
            assert_eq!(n.role, AxRole::TextField, "text_field ⇒ TextField role");
            assert_eq!(
                n.value.as_deref(),
                Some("hello"),
                "STATE COHERENCE: a text_field's value carries its content"
            );

            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new()))
                .placeholder("Notes")
                .build();
            let n = node_of("text_area", &ta);
            assert_eq!(
                n.role,
                AxRole::MultilineTextField,
                "text_area ⇒ MultilineTextField role"
            );
            assert!(
                n.name.is_none(),
                "NAME FACET (a11y-airtight NS-tier): a placeholder is a HINT, \
                 NOT the name — an unlabeled text_area stays unnamed (got {:?})",
                n.name
            );
            assert_eq!(
                n.state.placeholder.as_deref(),
                Some("Notes"),
                "PLACEHOLDER FACET: the placeholder rides the AX Placeholder \
                 channel (state.placeholder → set_placeholder)"
            );

            let rtf = rich_text_field(StyledString::with_text("", RichStyle::default()))
                .placeholder("Title")
                .build();
            let n = node_of("rich_text_field", &rtf);
            assert!(n.name.is_none(), "NAME FACET: placeholder is not the name");
            assert_eq!(
                n.state.placeholder.as_deref(),
                Some("Title"),
                "PLACEHOLDER FACET: rich_text_field placeholder channel"
            );

            let rta = rich_text_area(StyledString::with_text("", RichStyle::default()))
                .placeholder("Body")
                .build();
            assert_eq!(
                node_of("rich_text_area", &rta).role,
                AxRole::MultilineTextField,
                "rich_text_area ⇒ MultilineTextField role"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// COLLECTION facet — structural container role + accessibility_items.
// ════════════════════════════════════════════════════════════════════════

fn is_collection_container_role(role: AxRole) -> bool {
    matches!(
        role,
        AxRole::ListBox | AxRole::Tree | AxRole::TabList | AxRole::Generic
    )
}

// ── Minimal 3-row TableModel (the a11y node reads only row_count) ──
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

// ── Minimal single-node BasicTreeModel ──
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
fn collection_widgets_publish_a_container_role() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            detached_build(|| {
                for (label, node) in [
                    (
                        "list_view",
                        node_of(
                            "list_view",
                            &list_view(VecModel::from(vec![1, 2, 3]), |_: &i32, _| Column::new()),
                        ),
                    ),
                    (
                        "virtual_list",
                        node_of(
                            "virtual_list",
                            &virtual_list(RangeModel::new(0..3), |_: &usize, _| Column::new()),
                        ),
                    ),
                    (
                        "table_view",
                        node_of(
                            "table_view",
                            &(table_view(GateTable {
                                columns: Vec::new(),
                                notifier:
                                    openapp_model::Notifier::<openapp_model::TableChange>::new(),
                            }) as TableView<GateTable>),
                        ),
                    ),
                    (
                        "tree",
                        node_of(
                            "tree",
                            &Tree::new(
                                GateTree {
                                    notifier: Default::default(),
                                    node: GateNode,
                                },
                                openapp_widgets::TreeCell::display,
                            ),
                        ),
                    ),
                    (
                        "segmented_control",
                        node_of(
                            "segmented_control",
                            &segmented_control(Signal::new(0u8))
                                .segment(0u8, "A")
                                .segment(1u8, "B"),
                        ),
                    ),
                    (
                        "calendar_view",
                        node_of(
                            "calendar_view",
                            &calendar_view(Signal::new(CalendarDate::from_ymd(2026, 1, 1))),
                        ),
                    ),
                    (
                        "tab_panel",
                        node_of(
                            "tab_panel",
                            &tab_panel(Signal::new(0u8))
                                .tab(0u8, "One", Column::new())
                                .tab(1u8, "Two", Column::new()),
                        ),
                    ),
                ] {
                    assert!(
                        is_collection_container_role(node.role),
                        "ROLE FACET: collection `{label}` must publish a \
                         structural container role (got {:?})",
                        node.role
                    );
                }
            });
        });
    });
}

#[test]
fn collection_widgets_publish_items_with_honest_total_and_positions() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            detached_build(|| {
                // The ITEMS facet: `accessibility_items` carries the honest FULL
                // model size (`total`, mount-independent) and, for any
                // materialized item, an ascending 0-based `position`.
                let lv = list_view(VecModel::from(vec!["a", "b", "c"]), |_: &&str, _| {
                    Column::new()
                });
                let items = lv
                    .accessibility_items()
                    .expect("ITEMS FACET: list_view must publish accessibility_items");
                assert_eq!(items.total, 3, "list_view total = honest full model size");

                let vl = virtual_list(RangeModel::new(0..3), |_: &usize, _| Column::new());
                assert_eq!(
                    vl.accessibility_items()
                        .expect("ITEMS FACET: virtual_list must publish accessibility_items")
                        .total,
                    3,
                    "virtual_list total = honest full range size (even virtualized)"
                );

                let tv = table_view(GateTable {
                    columns: Vec::new(),
                    notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
                }) as TableView<GateTable>;
                let titems = tv
                    .accessibility_items()
                    .expect("ITEMS FACET: table_view must publish accessibility_items");
                assert_eq!(titems.total, 3, "table_view total = honest row_count");

                // Any materialized item carries a 0-based position (stamped into
                // raw AccessKit position_in_set = position at publish).
                for it in &items.items {
                    assert!(
                        it.position < items.total,
                        "ITEMS FACET: a materialized item's position must be a \
                         valid 0-based index into the full model"
                    );
                }
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// GRID facet — container node + a nested Grid → Row → Cell (+ ColumnHeader)
// subtree via `accessibility_grids` (not the flat `accessibility_items`), each
// cell carrying its (row,col) address + set membership + — once painted — its
// own on-screen rect. The exhaustive geometry / absolute-index / frozen-pane
// proof is `behav_gr6_sheet_view_a11y_grid.rs`; this is the catalog live-rep.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn grid_widgets_publish_a_nested_grid_row_cell_subtree() {
    on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        openapp_widgets::install_bundled_widget_catalog_if_absent();

        let model = SparseGridModel::new();
        model.set_cell(CellAddr::new(2, 1), CellContent::Value(CellValue::Int(42)));
        let mut app = WidgetApp::new_once(move || WidgetApp::root(sheet_view(model)));
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("a11y-matrix-grid");
        app.window_created(WindowId::MAIN, &cfg, &handle);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 600.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let _ = harness.advance(Duration::from_millis(16));

        let runtime = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime exists");
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let role_count = |role: accesskit::Role| {
            update
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == role)
                .count()
        };

        // ROLE FACET — the published tree carries the nested vocabulary.
        assert!(
            role_count(accesskit::Role::Grid) >= 1,
            "GRID FACET: sheet_view must publish an AxRole::Grid container node"
        );
        assert!(
            role_count(accesskit::Role::Row) >= 1,
            "GRID FACET: sheet_view must publish AxRole::Row nodes"
        );
        assert!(
            role_count(accesskit::Role::Cell) >= 1,
            "GRID FACET: sheet_view must publish AxRole::Cell item nodes"
        );
        assert!(
            role_count(accesskit::Role::ColumnHeader) >= 1,
            "GRID FACET: sheet_view must publish AxRole::ColumnHeader items when \
             header labels exist"
        );

        // ADDRESS + GEOMETRY FACET — the seeded (2,1) cell is a real published
        // node carrying its (row,col) address AND an on-screen rect (a frameless
        // cell is skipped by the macOS AX cursor).
        let cell = update
            .nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(2)
                    && n.column_index() == Some(1)
            })
            .expect("GRID FACET: the (2,1) cell is a live published node");
        let b = cell
            .bounds()
            .expect("GRID FACET: a published cell must carry on-screen bounds");
        assert!(
            b.x1 > b.x0 && b.y1 > b.y0,
            "GRID FACET: published cell bounds must be a non-empty rect, got {b:?}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// INFORMATIVE facet — read-only role carrying name/value.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn informative_widgets_publish_read_only_named_nodes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let t = node_of("text(\"Hello\")", &text("Hello"));
            assert_eq!(t.role, AxRole::Paragraph, "text ⇒ Paragraph role");
            assert_eq!(
                t.name.as_deref(),
                Some("Hello"),
                "NAME FACET: static text names itself from content (name-from-content)"
            );

            let av = node_of("avatar(\"JS\")", &avatar("JS"));
            assert_eq!(
                av.role,
                AxRole::Image,
                "inert avatar ⇒ Image role (imagery)"
            );
            assert_eq!(
                av.name.as_deref(),
                Some("JS"),
                "NAME FACET: avatar names itself from its rendered name"
            );
            let clickable = avatar("JS");
            let _clicked = clickable.clicked();
            let av = node_of("avatar(\"JS\") + clicked()", &clickable);
            assert_eq!(
                av.role,
                AxRole::Button,
                "clickable avatar ⇒ Button role (it is in the Tab ring and activates)"
            );
            assert_eq!(av.name.as_deref(), Some("JS"));

            let lcd = node_of("lcd_display(\"42\")", &lcd_display("42"));
            assert_eq!(lcd.role, AxRole::Paragraph, "lcd_display ⇒ Paragraph role");
            assert_eq!(
                lcd.value.as_deref(),
                Some("42"),
                "STATE COHERENCE: lcd_display announces the LOGICAL value via `value`"
            );
            assert!(
                !is_interactive_role(lcd.role),
                "an informative widget must NOT publish an operable role"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// TRIGGER facet — composite picker publishing the selection as spoken value.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn trigger_pickers_publish_a_node_carrying_the_selection_value() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            detached_build(|| {
                let dp = node_of(
                    "date_picker(sig)",
                    &openapp_widgets::date_picker(Signal::new(Some(CalendarDate::from_ymd(
                        2026, 1, 1,
                    )))),
                );
                assert!(
                    dp.value.is_some(),
                    "TRIGGER FACET: date_picker must announce the selected date via `value`"
                );

                let tp = node_of(
                    "time_picker(sig)",
                    &openapp_widgets::time_picker(Signal::new(openapp_widgets::Time::from_hms(
                        9, 30, 0,
                    ))),
                );
                assert!(
                    tp.value.is_some(),
                    "TRIGGER FACET: time_picker must announce the selected time via `value`"
                );
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// STRUCTURAL facet — layout/transport wrappers publish None (or a
// non-interactive structural role). The exemption is the marker rationale in
// each CATALOG row.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn structural_widgets_publish_no_operable_node() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            detached_build(|| {
                // Pure layout / transport wrappers publish NOTHING by default —
                // their semantics live in their children.
                let none_cases: [(&str, Option<AccessibilityNode>); 8] = [
                    ("column", Widget::accessibility(&Column::new())),
                    ("row", Widget::accessibility(&row())),
                    ("stack", Widget::accessibility(&stack())),
                    ("grid", Widget::accessibility(&grid())),
                    ("container", Widget::accessibility(&container())),
                    (
                        "scroll_area",
                        Widget::accessibility(&scroll_area(Column::new())),
                    ),
                    ("spacer", Widget::accessibility(&spacer())),
                    ("form", Widget::accessibility(&openapp_widgets::form())),
                ];
                for (label, node) in none_cases {
                    assert!(
                        node.is_none(),
                        "STRUCTURAL EXEMPTION: `{label}` must publish NOTHING by \
                         default (a named group is opt-in via .accessibility_label); \
                         got {:?}",
                        node.map(|n| n.role)
                    );
                }

                // A divider publishes a non-interactive structural Separator (no
                // name) — the "structural role that carries no name" branch.
                if let Some(d) = Widget::accessibility(&divider()) {
                    assert!(
                        !is_interactive_role(d.role),
                        "STRUCTURAL: divider must publish a non-interactive role (got {:?})",
                        d.role
                    );
                }
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// BOUNDS facet — a mounted representative sample publishes committed geometry.
// (Per-widget mounting is a representative sample; the emission facets above
// cover the whole catalog by category.)
// ════════════════════════════════════════════════════════════════════════

#[test]
fn mounted_representatives_publish_committed_bounds() {
    on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        openapp_widgets::install_bundled_widget_catalog_if_absent();

        // A cross-facet sample: an interactive button, a slider (adjustable),
        // a switch, and a list (collection) — all mounted in one window.
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column()
                    .child(button("Save"))
                    .child(Slider::new(Signal::new(0.5_f32)))
                    .child(switch(Signal::new(false)))
                    .child(list_view(VecModel::from(vec!["x", "y"]), |s: &&str, _| {
                        text(*s)
                    })),
            )
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("a11y-matrix-bounds");
        app.window_created(WindowId::MAIN, &cfg, &handle);

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let _ = harness.advance(Duration::from_millis(16));

        let runtime = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime exists");
        let update = runtime.publish_full_ax_tree().into_accesskit();

        // Every published node backed by a REAL widget (a resolvable WidgetId)
        // must carry a non-empty bounds rect (else VoiceOver cannot navigate
        // onto it — the G14 reachability contract).
        //
        // STALE-PIN NOTE (updated in-commit with the item-geometry fix): this
        // set used to EXCLUDE the synthetic per-item nodes on the grounds that
        // an item has no backing `WidgetId` for `bounds_of` to resolve. That
        // exclusion is now WRONG — items carry their own widget-local
        // `AxItem::rect`, which `attach_items` composes against the container's
        // window box, so a mounted collection's items ARE framed. They get
        // their own dedicated gate below
        // ([`mounted_collection_items_carry_on_screen_rects`]) rather than
        // riding this container-level sample.
        let mut checked = 0usize;
        for (_id, node) in &update.nodes {
            let r = node.role();
            let load_bearing = matches!(
                r,
                accesskit::Role::Button
                    | accesskit::Role::Slider
                    | accesskit::Role::Switch
                    | accesskit::Role::ListBox
            );
            if !load_bearing {
                continue;
            }
            let b = node.bounds().unwrap_or_else(|| {
                panic!(
                    "BOUNDS FACET: a published {r:?} node carries NO bounds — \
                     accesskit_macos reports NSRect::ZERO and VoiceOver cannot \
                     navigate onto it (the G14 reachability contract)."
                )
            });
            assert!(
                b.x1 > b.x0 && b.y1 > b.y0,
                "BOUNDS FACET: published {r:?} bounds must be a non-empty rect, got {b:?}"
            );
            checked += 1;
        }
        assert!(
            checked >= 3,
            "the mounted sample must publish several load-bearing nodes with \
             bounds (button/slider/switch/list); only {checked} were checked"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// ITEMS × BOUNDS facet — the STANDING GATE against frameless collection items.
//
// The live-VoiceOver session found EVERY synthetic item node publishing
// `bounds = None`: list rows, table rows, listbox options, radio options. A
// boundless `accesskit::Node` reports `NSRect::ZERO` on macOS
// (`accesskit_macos`'s `accessibilityFrame` is
// `node.bounding_box().map_or(ZERO, ..)`), so the item was ENUMERABLE ("2 of
// 3") yet UNREACHABLE — the accessibility cursor's arrows skipped it, Voice
// Control could not click it, the magnifier could not track it.
//
// This gate mounts one representative of each ITEM-BEARING collection family
// (flat virtualized rows, radio options, day cells, segments, tabs, tree rows)
// in a real window and fails if ANY synthetic item node comes out frameless. A
// future collection that ships `rect: None` REDs here.
// ════════════════════════════════════════════════════════════════════════

/// Is this published node a SYNTHETIC COLLECTION ITEM?
///
/// Detected STRUCTURALLY, not by a role allow-list: `attach_items` stamps
/// `position_in_set` (and `size_of_set`) on EVERY item it mints, unconditionally
/// and for every collection — so this predicate holds for a future collection
/// that invents a brand-new item role (a grid cell, a menu row, a tree-grid
/// row), which a `matches!(role, ..)` list would silently let through. It is
/// also SAFE to over-match: a real widget-backed node that carries a
/// set-position (nothing does today) is resolved by `bounds_of` and must be
/// framed anyway — the reachability contract is the same either way.
fn is_synthetic_collection_item(node: &accesskit::Node) -> bool {
    node.position_in_set().is_some()
}

#[test]
fn mounted_collection_items_carry_on_screen_rects() {
    on_main(|| {
        let _theme = force_system_theme_for_test(Theme::light());
        openapp_widgets::install_bundled_widget_catalog_if_absent();

        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column()
                    // flat virtualized rows
                    .child(list_view(
                        VecModel::from(vec!["x", "y", "z"]),
                        |s: &&str, _| text(*s),
                    ))
                    // radio options — THE live-session repro
                    .child(
                        openapp_widgets::radio_group(Signal::new(0u8))
                            .option(0u8, "Compact")
                            .option(1u8, "Cozy"),
                    )
                    // segments
                    .child(
                        segmented_control(Signal::new(0u8))
                            .segment(0u8, "One")
                            .segment(1u8, "Two"),
                    )
                    // tab headers. The bodies carry real content: a tab panel
                    // whose tabs are EMPTY columns measures to a zero box, and
                    // a zero-box widget honestly publishes frameless items (the
                    // documented degradation) — which would test nothing here.
                    .child(
                        tab_panel(Signal::new(0u8))
                            // HUGGING on purpose: the hug-overflow defect
                            // (chip task_a9682f5c) is FIXED — the footprint
                            // floors at the strip's natural extent
                            // (behav_tab_panel_hug_includes_header_strip), so
                            // this gate now exercises the hugging path too.
                            .tab(0u8, "Alpha", text("first body"))
                            .tab(1u8, "Beta", text("second body")),
                    )
                    // day cells (the month-GRID family — two-dimensional item
                    // geometry, not a stacked band)
                    .child(calendar_view(Signal::new(CalendarDate::from_ymd(
                        2026, 7, 15,
                    ))))
                    // hierarchical rows
                    .child(Tree::new(
                        GateTree {
                            notifier: Default::default(),
                            node: GateNode,
                        },
                        openapp_widgets::TreeCell::display,
                    )),
            )
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("a11y-matrix-item-bounds");
        app.window_created(WindowId::MAIN, &cfg, &handle);

        // Roomy enough that every mounted collection gets a real box: a
        // squeezed-to-zero widget publishes HONESTLY frameless (the documented
        // degradation), which would make this gate vacuous rather than RED.
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 700.0,
                height: 1400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let _ = harness.advance(Duration::from_millis(16));

        let runtime = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime exists");
        let update = runtime.publish_full_ax_tree().into_accesskit();

        // Item id → its OWNING container's node, so the composed frame can be
        // checked against the box it is defined relative to.
        let container_of: std::collections::HashMap<accesskit::NodeId, &accesskit::Node> = update
            .nodes
            .iter()
            .flat_map(|(_, parent)| parent.children().iter().map(move |cid| (*cid, parent)))
            .collect();

        let mut checked = 0usize;
        let mut families: BTreeSet<String> = BTreeSet::new();
        for (id, node) in &update.nodes {
            let r = node.role();
            if !is_synthetic_collection_item(node) {
                continue;
            }
            let b = node.bounds().unwrap_or_else(|| {
                panic!(
                    "ITEMS×BOUNDS FACET: a published {r:?} ({:?}) collection ITEM carries \
                     NO bounds. accesskit_macos reports NSRect::ZERO for a \
                     boundless node, so the item is enumerable but UNREACHABLE — \
                     the accessibility cursor skips it, Voice Control cannot \
                     click it, the magnifier cannot track it (the live-VoiceOver \
                     finding). Fill `AxItem::rect` from the widget's own painted \
                     item geometry (see `collection_a11y::item_rect_local` / \
                     `VirtualList::row_rect_local`).",
                    node.label()
                )
            });
            assert!(
                b.x1 > b.x0 && b.y1 > b.y0,
                "ITEMS×BOUNDS FACET: published {r:?} item bounds must be a \
                 non-empty rect, got {b:?} — an empty frame is as unreachable as \
                 no frame"
            );
            // …and it lies INSIDE the container it is defined relative to.
            // `AxItem::rect` is WIDGET-LOCAL: a producer that hands the publish
            // engine a window-space rect double-counts the container origin and
            // pushes the item off its own container — the frame would be real
            // but WRONG, which a mere `is_some()` check cannot see. This is the
            // one assertion that catches a bad convention in EVERY family at
            // once.
            let container = container_of.get(id).unwrap_or_else(|| {
                panic!(
                    "ITEMS×BOUNDS FACET: item {id:?} ({r:?}) has no parent in the \
                     snapshot — an item node is always pushed as a child of the \
                     container whose box anchors it"
                )
            });
            let cb = container.bounds().unwrap_or_else(|| {
                panic!(
                    "ITEMS×BOUNDS FACET: item {id:?} ({r:?})'s container \
                     ({:?} {:?}) carries no bounds — a boundless container cannot \
                     anchor a widget-local item rect",
                    container.role(),
                    container.label()
                )
            });
            const EPS: f64 = 1e-3;
            assert!(
                b.x0 >= cb.x0 - EPS
                    && b.y0 >= cb.y0 - EPS
                    && b.x1 <= cb.x1 + EPS
                    && b.y1 <= cb.y1 + EPS,
                "ITEMS×BOUNDS FACET: published {r:?} item {:?} frame {b:?} escapes \
                 its {:?} container {:?} at {cb:?}. `AxItem::rect` is \
                 WIDGET-LOCAL and must describe a band INSIDE the container's own \
                 box — an item the AT cursor would chase outside its own \
                 collection is the same unreachability the frameless node had.",
                node.label(),
                container.role(),
                container.label()
            );
            families.insert(format!("{r:?}"));
            checked += 1;
        }
        // The FIXTURE cannot silently degrade: every item-bearing family the
        // mounted sample declares must actually have published items (a widget
        // squeezed to a zero box would otherwise quietly drop out and leave the
        // loop above asserting over a shrunken set).
        for want in [
            "ListBoxOption", // list rows + calendar day cells
            "RadioButton",   // radio options — THE live-session repro
            "Tab",           // segments + tab headers
            "TreeItem",      // tree rows
        ] {
            assert!(
                families.contains(want),
                "fixture: the mounted sample must publish {want} item nodes — got \
                 {families:?}. A collection squeezed to a zero box publishes \
                 HONESTLY frameless, which would make this gate vacuous."
            );
        }
        assert!(
            checked >= 40,
            "fixture: the mounted sample must publish item nodes from every \
             collection family (3 rows + 2 options + 2 segments + 2 tabs + 31 \
             day cells + tree rows); only {checked} item nodes were seen"
        );
    });
}
