//! Typed slot fixtures owned by the shared census; no runtime test verdicts.
use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{Style, StyleTarget, Styleable};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::build_arena::detached_build;
use openapp_widget::Sizable as _;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    breadcrumb, button, checkbox, chip::chip, color_well, column, combobox, date_picker,
    disclosure_group, dropdown, font_picker, menu_button, number_field, rich_text_area,
    rich_text_field, segmented_control, selectable_row, sidebar, spacer_of, split_button, switch,
    tab_panel, text, text_area, text_field, time_picker, toggle_button, CalendarDate, Time,
};

pub(crate) const BASE: Color = Color::rgb(0x12, 0x34, 0x56);
pub(crate) const HOVER: Color = Color::rgb(0x65, 0x43, 0x21);
pub(crate) const FOCUS: Color = Color::rgb(0x0F, 0x0F, 0x7F);
pub(crate) const ACTIVE: Color = Color::rgb(0x7F, 0x0F, 0x0F);
pub(crate) const DISABLED: Color = Color::rgb(0x3F, 0x7F, 0x3F);

pub(crate) const SENTINELS: [(&str, Color); 5] = [
    ("base", BASE),
    ("hover", HOVER),
    ("focus", FOCUS),
    ("active", ACTIVE),
    ("disabled", DISABLED),
];

pub(crate) const LABEL: &str = "styleable-probe";
pub(crate) const WIN: Size = Size {
    width: 320.0,
    height: 200.0,
};
/// A window corner no roster widget reaches — where the pointer parks.
pub(crate) const OUTSIDE: Point = Point::new(2.0, 198.0);

/// One sentinel slot. Since `state-slot-overlay` a user slot overlays the stock
/// slot PER FIELD, so the stock hover / active / disabled OPACITY dims would
/// tint the sentinel and the exact-colour count below would read zero for a
/// slot that did reach the pixels. `opacity: Some(1.0)` is the explicit none:
/// the probe asks "does this slot's BACKGROUND reach paint", nothing else.
/// Transparent wash likewise isolates the declared fill from the stock wash.
pub(crate) fn bg(c: Color) -> Style {
    Style::default()
        .with_background(c)
        .with_opacity(1.0)
        .with_wash(Color::rgba(0, 0, 0, 0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cfg {
    /// No styling at all — the negative control.
    Plain,
    /// Only `.style(base)` — the per-slot-fallback arm.
    BaseOnly,
    /// All five slots.
    Full,
    /// All five slots + `.disabled(true)`.
    FullDisabled,
    /// Card `w3-03`: every supported STATE slot declares only a distinct
    /// probe opacity ([`probe_opacity`]) — the state-layer sweep.
    OpacityProbe,
    /// [`Cfg::OpacityProbe`] + `.disabled(true)`.
    OpacityProbeDisabled,
}

impl Cfg {
    fn disabled(self) -> bool {
        matches!(self, Cfg::FullDisabled | Cfg::OpacityProbeDisabled)
    }
}

/// Card `w3-03`: the probe opacity a [`Cfg::OpacityProbe`] slot declares for
/// `target` — distinct per state, and distinct from every stock rung (the
/// token 0.5, the accent pack's 0.85 / 0.7).
pub(crate) fn probe_opacity(target: StyleTarget) -> f32 {
    match target {
        StyleTarget::Hover => 0.83,
        StyleTarget::Focus => 0.71,
        StyleTarget::Active => 0.59,
        _ => 0.37,
    }
}

/// The four state slots, in the order the report prints them.
pub(crate) const STATES: [StyleTarget; 4] = [
    StyleTarget::Hover,
    StyleTarget::Focus,
    StyleTarget::Active,
    StyleTarget::Disabled,
];

pub(crate) fn slot_name(target: StyleTarget) -> &'static str {
    match target {
        StyleTarget::Hover => "hover",
        StyleTarget::Focus => "focus",
        StyleTarget::Active => "active",
        _ => "disabled",
    }
}

/// Declare `target`'s slot with its sentinel — the builder the widget either
/// honours or REJECTS (card `style-one-storage`: never a silent store).
/// The sentinel declaration for `w`: its fill when it resolves one, else
/// (family 3: ColorWell's swatch fill is the bound colour — content, so it
/// rejects `Background`) a sentinel BORDER band, counted the same way.
pub(crate) fn sentinel<W: Styleable>(w: &W, c: Color) -> Style {
    if w.supports(StyleTarget::Background) {
        return bg(c);
    }
    if !w.supports(StyleTarget::Border) {
        return Style::default().with_color(c).with_opacity(1.0);
    }
    Style::default()
        .with_border(openapp_style::Border::new(
            3.0,
            openapp_style::BorderStyle::Solid,
            c,
        ))
        // No `wash`: it is the fill's state layer (a `Background` target), and
        // the border band paints OVER it, so the sentinel stays exact.
        .with_opacity(1.0)
}

pub(crate) fn state_slot<W: Styleable>(w: W, target: StyleTarget) -> W {
    match target {
        StyleTarget::Hover => {
            let s = sentinel(&w, HOVER);
            w.hover_style(s)
        }
        StyleTarget::Focus => {
            let s = sentinel(&w, FOCUS);
            w.focus_style(s)
        }
        StyleTarget::Active => {
            let s = sentinel(&w, ACTIVE);
            w.active_style(s)
        }
        _ => {
            let s = sentinel(&w, DISABLED);
            w.disabled_style(s)
        }
    }
}

/// Declare the base plus every state the widget REPORTS it resolves
/// (`Styleable::supports`). A state it does not resolve is not declared here —
/// declaring it panics, which `every_unsupported_slot_is_rejected_at_the_builder`
/// pins from the other side.
pub(crate) fn apply_slots<W: Styleable>(w: W, cfg: Cfg) -> W {
    match cfg {
        Cfg::Plain => w,
        Cfg::BaseOnly => {
            let s = sentinel(&w, BASE);
            w.style(s)
        }
        Cfg::Full | Cfg::FullDisabled => {
            let s = sentinel(&w, BASE);
            let mut w = w.style(s);
            for target in STATES {
                if w.supports(target) {
                    w = state_slot(w, target);
                }
            }
            w
        }
        Cfg::OpacityProbe | Cfg::OpacityProbeDisabled => {
            let mut w = w;
            for target in STATES {
                if w.supports(target) {
                    let probe = Style::default().with_opacity(probe_opacity(target));
                    w = match target {
                        StyleTarget::Hover => w.hover_style(probe),
                        StyleTarget::Focus => w.focus_style(probe),
                        StyleTarget::Active => w.active_style(probe),
                        _ => w.disabled_style(probe),
                    };
                }
            }
            w
        }
    }
}

pub(crate) fn menu_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![MenuItem::item(
            "New",
            None,
            "u48.fixture.crates.openapp-widgets.tests.style_support.slot_fixtures.rs:185",
            openapp_signals::Event::new(),
        )],
    )
}

/// Three rows: the sweep points at the centre of the WIDGET's box, which
/// is then on a row (a hugging list is its rows).
pub(crate) fn probe_rows() -> Vec<String> {
    (0..3).map(|i| format!("row {i}")).collect()
}

pub(crate) fn probe_list(
) -> openapp_widgets::ListView<openapp_model::VecModel<String>, openapp_widgets::Text> {
    openapp_widgets::list_view(
        openapp_model::VecModel::from(probe_rows()),
        |s: &String, _| text(s.clone()),
    )
}

/// A root with two children — expanded, so the tree shows three rows.
pub(crate) struct ProbeNode(&'static str, Vec<ProbeNode>);

impl openapp_widgets::TreeNode for ProbeNode {
    fn label(&self) -> &str {
        self.0
    }
    fn children(&self) -> &[Self] {
        &self.1
    }
    fn id(&self) -> openapp_widgets::TreeNodeId {
        openapp_widgets::TreeNodeId::from_hash(&self.0)
    }
}

/// Three rows at a fixed pitch, in a box of exactly those rows, so the widget
/// centre — where the sweep points and presses — lies on a row.
pub(crate) fn probe_tree() -> openapp_widgets::Tree<openapp_widgets::TreeNodeModel<ProbeNode>> {
    openapp_widgets::Tree::from_root(ProbeNode(
        "root",
        vec![ProbeNode("left", vec![]), ProbeNode("right", vec![])],
    ))
    .expanded(Signal::new(std::collections::HashSet::from([
        openapp_widgets::TreeNodeId::from_hash(&"root"),
    ])))
    .row_height(22.0)
    .height(66.0)
}

/// A one-column Miller view over three rows (it hugs its column).
pub(crate) fn probe_columns(
) -> openapp_widgets::ColumnView<openapp_model::MapTreeModel<u32, String>> {
    let mut model = openapp_model::MapTreeModel::new(9u32, "root".to_owned());
    for (id, label) in [(0u32, "a"), (1, "b"), (2, "c")] {
        model.insert_child(9, id, label.to_owned()).unwrap();
    }
    openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
}

/// A two-row menu panel.
pub(crate) fn probe_menu() -> openapp_widgets::Menu {
    openapp_widgets::Menu::new(vec![
        MenuItem::item(
            "Open",
            None,
            "u48.fixture.crates.openapp-widgets.tests.style_support.slot_fixtures.rs:241",
            openapp_signals::Event::new(),
        ),
        MenuItem::item(
            "Close",
            None,
            "u48.fixture.crates.openapp-widgets.tests.style_support.slot_fixtures.rs:242",
            openapp_signals::Event::new(),
        ),
    ])
}

/// A one-column table over [`probe_rows`].
pub(crate) struct ProbeTable {
    rows: Vec<String>,
    columns: Vec<openapp_model::ColumnSpec<u8>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl openapp_model::TableModel for ProbeTable {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        self.rows.len()
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<String> {
        self.rows.get(row).cloned()
    }
}

impl openapp_model::ModelPublisher for ProbeTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

pub(crate) fn probe_table() -> openapp_widgets::TableView<ProbeTable> {
    openapp_widgets::table_view(ProbeTable {
        rows: probe_rows(),
        columns: vec![openapp_model::ColumnSpec::new(
            0,
            "Name".to_string(),
            openapp_model::ColumnWidth::Fixed(200.0),
        )],
        notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
    })
    .cell_template(|_, _, s: &String| text(s.clone()))
}

// ─────────────────────────────────────────────────────────────────────────────
// THE ROSTER — every `impl Styleable` in openapp-widgets.
// ─────────────────────────────────────────────────────────────────────────────

/// Where a widget's transient state rungs (hover / focus / active) apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StateScope {
    /// On the node: the runtime composites the whole node at the live rung.
    Node,
    /// On the PARTICIPATING handle only — family 2's documented per-handle
    /// contract ("transient slots apply to the participating handle",
    /// `range_slider_slots`): the hovered / dragged / focused thumb carries
    /// the rung as its own inline layer and the node stays at rest, so one
    /// hovered thumb never dims the other thumb or the track. The disabled
    /// rung stays the node's.
    Handle,
}

#[derive(Clone, Copy)]
pub(crate) enum Locator {
    Ax,
    MountedType,
    MountedRootChild,
}

/// Input may target a painted sub-item while pixel attribution remains the whole
/// declared storage owner. Missing/ambiguous item frames are fixture failures.
#[derive(Clone, Copy)]
pub(crate) enum PointerTarget {
    Center,
    AxItem {
        role: openapp_a11y::AxRole,
        label: &'static str,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum BaseObservation {
    Sentinel,
    /// Editors expose base typography while rejecting every box/state target.
    /// The callback mounts nonempty content with an actual declared font size.
    FontRaster(fn(Cfg) -> Box<dyn Widget>),
}

fn code_font_fixture(cfg: Cfg) -> Box<dyn Widget> {
    use openapp_widget::Styled as _;
    Box::new(
        openapp_widgets::code_area(EditHistory::new(openapp_text::GapBuffer::from(
            "HHHH".to_string(),
        )))
        .gutter(false)
        .font_size(if matches!(cfg, Cfg::Plain) {
            13.0
        } else {
            32.0
        })
        .accessibility_label(LABEL),
    )
}

fn populated_doc() -> openapp_widgets::RichDocArea {
    let mut model = openapp_text::RichDocModel::new();
    model.push_paragraph("HHHH", RichStyle::plain());
    openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
}

fn doc_font_fixture(cfg: Cfg) -> Box<dyn Widget> {
    use openapp_widget::Styled as _;
    Box::new(
        populated_doc()
            .font_size(if matches!(cfg, Cfg::Plain) {
                13.0
            } else {
                32.0
            })
            .accessibility_label(LABEL),
    )
}

pub(crate) struct Case {
    pub(crate) base_observation: BaseObservation,
    pub(crate) pointer_target: PointerTarget,
    pub(crate) locator: Locator,
    /// The actually mounted storage owner, distinct from the public builder identity.
    pub(crate) observed_type: Option<&'static str>,
    pub(crate) name: &'static str,
    /// Does this widget report that it resolves `target`? Asked of a fresh
    /// instance of the SAME constructor the roster mounts.
    pub(crate) supports: fn(StyleTarget) -> bool,
    /// Declare `target`'s slot on a fresh instance — panics when the widget
    /// does not support it.
    pub(crate) declare: fn(StyleTarget),
    /// `true` when the widget has no `.disabled(..)` builder at all.
    pub(crate) no_disabled_builder: bool,
    /// Widgets whose announced AX name is content-derived (the label builder
    /// does not rename the node) are located by ROLE instead.
    pub(crate) role: Option<openapp_a11y::AxRole>,
    /// Where its transient state rungs apply (the state-layer sweep).
    pub(crate) state_scope: StateScope,
    pub(crate) build: fn(Cfg) -> Box<dyn Widget>,
}

pub(crate) fn fixtures() -> Vec<Case> {
    // The composed editors below take a 300×150 box: inside the 320×200
    // window, with the bottom band (and the park point in it) left free.
    vec![
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "InfiniteScroll",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::paging().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::paging(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::paging(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "PivotView",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::pivot().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::pivot(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::pivot(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "SchedulerView",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::scheduler().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::scheduler(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::scheduler(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "PrintPreview",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::preview().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::preview(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::preview(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "TokenField",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::tokens().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::tokens(), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(
                        super::canvas_editor_fixtures::tokens().disabled(cfg.disabled()),
                        cfg,
                    )
                    .width(300.)
                    .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "KanbanBoard",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::board().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::board(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::board(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "TimelineView",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::timeline().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::timeline(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::timeline(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "NodeGraph",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::graph().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::graph(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::graph(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "DiffView",
            supports: |t| detached_build(|| super::canvas_editor_fixtures::diff().supports(t)),
            declare: |t| {
                let _ = state_slot(super::canvas_editor_fixtures::diff(), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(super::canvas_editor_fixtures::diff(), cfg)
                        .width(300.)
                        .height(150.),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Slider",
            supports: |t| openapp_widgets::slider(Signal::new(0.35)).supports(t),
            declare: |t| {
                let _ = state_slot(openapp_widgets::slider(Signal::new(0.35)), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(openapp_widgets::slider(Signal::new(0.35)), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "RangeSlider",
            supports: |t| openapp_widgets::range_slider(Signal::new((0.25, 0.75))).supports(t),
            declare: |t| {
                let _ = state_slot(openapp_widgets::range_slider(Signal::new((0.25, 0.75))), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Handle,
            role: None,
            build: |cfg| {
                let w = apply_slots(
                    openapp_widgets::range_slider(Signal::new((0.25, 0.75))),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Dial",
            supports: |t| openapp_widgets::dial(Signal::new(0.35)).supports(t),
            declare: |t| {
                let _ = state_slot(openapp_widgets::dial(Signal::new(0.35)), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(openapp_widgets::dial(Signal::new(0.35)), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Button",
            supports: |t| button("OK").supports(t),
            declare: |t| {
                let _ = state_slot(button("OK"), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(button("OK"), cfg).accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "ToggleButton",
            supports: |t| toggle_button("Bold", Signal::new(false)).supports(t),
            declare: |t| {
                let _ = state_slot(toggle_button("Bold", Signal::new(false)), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(toggle_button("Bold", Signal::new(false)), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Checkbox",
            supports: |t| checkbox("Enable", Signal::new(false)).supports(t),
            declare: |t| {
                let _ = state_slot(checkbox("Enable", Signal::new(false)), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(checkbox("Enable", Signal::new(false)), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Switch",
            supports: |t| switch(Signal::new(false)).supports(t),
            declare: |t| {
                let _ = state_slot(switch(Signal::new(false)), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(switch(Signal::new(false)), cfg).accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "SegmentedControl",
            supports: |t| {
                segmented_control(Signal::new(0u8))
                    .segment(0u8, "A")
                    .segment(1u8, "B")
                    .supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    segmented_control(Signal::new(0u8))
                        .segment(0u8, "A")
                        .segment(1u8, "B"),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: Some(openapp_a11y::AxRole::TabList),
            build: |cfg| {
                let w = apply_slots(
                    segmented_control(Signal::new(0u8))
                        .segment(0u8, "A")
                        .segment(1u8, "B"),
                    cfg,
                )
                .accessibility_role(openapp_a11y::AxRole::TabList)
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Combobox",
            supports: |t| combobox::<String>(Signal::new("ap".to_string())).supports(t),
            declare: |t| {
                let _ = state_slot(combobox::<String>(Signal::new("ap".to_string())), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(combobox::<String>(Signal::new("ap".to_string())), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "FontPicker",
            supports: |t| font_picker(Signal::new("Helvetica".to_string())).supports(t),
            declare: |t| {
                let _ = state_slot(font_picker(Signal::new("Helvetica".to_string())), t);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(font_picker(Signal::new("Helvetica".to_string())), cfg)
                        .accessibility_label(LABEL),
                )
            },
        },
        // Family 3 — the field controls whose primary surface is a box.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "NumberField",
            supports: |t| number_field(Signal::new(Some(5.0_f64))).supports(t),
            declare: |t| {
                let _ = state_slot(number_field(Signal::new(Some(5.0_f64))), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(number_field(Signal::new(Some(5.0_f64))), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        // Launch-widgets lane A — the search field's box (the NumberField
        // shape; no disabled builder: an ancestor disables it).
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "SearchField",
            supports: |t| {
                openapp_widgets::search_field(Signal::new("query".to_string())).supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    openapp_widgets::search_field(Signal::new("query".to_string())),
                    t,
                );
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(
                        openapp_widgets::search_field(Signal::new("query".to_string())),
                        cfg,
                    )
                    .accessibility_label(LABEL),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Dropdown",
            supports: |t| {
                dropdown(Signal::new("a"))
                    .option("a", "Apple")
                    .option("b", "Banana")
                    .supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    dropdown(Signal::new("a"))
                        .option("a", "Apple")
                        .option("b", "Banana"),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(
                    dropdown(Signal::new("a"))
                        .option("a", "Apple")
                        .option("b", "Banana"),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "DatePicker",
            supports: |t| {
                date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 1, 15)))).supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 1, 15)))),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(
                    date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 1, 15)))),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "TimePicker",
            supports: |t| time_picker(Signal::new(Time::from_hms(10, 30, 0))).supports(t),
            declare: |t| {
                let _ = state_slot(time_picker(Signal::new(Time::from_hms(10, 30, 0))), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(time_picker(Signal::new(Time::from_hms(10, 30, 0))), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "ColorWell",
            supports: |t| color_well(Signal::new(Some(Color::rgb(0x33, 0x99, 0x66)))).supports(t),
            declare: |t| {
                let _ = state_slot(
                    color_well(Signal::new(Some(Color::rgb(0x33, 0x99, 0x66)))),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(
                    color_well(Signal::new(Some(Color::rgb(0x33, 0x99, 0x66)))),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "MenuButton",
            supports: |t| menu_button(menu_def()).supports(t),
            declare: |t| {
                let _ = state_slot(menu_button(menu_def()), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(menu_button(menu_def()), cfg).accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "SplitButton",
            supports: |t| split_button(Signal::new(false), menu_def()).supports(t),
            declare: |t| {
                let _ = state_slot(split_button(Signal::new(false), menu_def()), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let w = apply_slots(split_button(Signal::new(false), menu_def()), cfg)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "TextField",
            supports: |t| {
                text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "hello".to_string(),
                )))
                .supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    text_field(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    ))),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let b = apply_slots(
                    text_field(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    ))),
                    cfg,
                )
                .accessibility_label(LABEL);
                let b = if cfg.disabled() { b.disabled(true) } else { b };
                Box::new(b.build())
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "TextArea",
            supports: |t| {
                text_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "hello".to_string(),
                )))
                .supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    text_area(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    ))),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let b = apply_slots(
                    text_area(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    ))),
                    cfg,
                )
                .accessibility_label(LABEL);
                let b = if cfg.disabled() { b.disabled(true) } else { b };
                Box::new(b.build())
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "RichTextField",
            supports: |t| {
                rich_text_field(StyledString::with_text("hello", RichStyle::default())).supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    rich_text_field(StyledString::with_text("hello", RichStyle::default())),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let b = apply_slots(
                    rich_text_field(StyledString::with_text("hello", RichStyle::default())),
                    cfg,
                )
                .accessibility_label(LABEL);
                let b = if cfg.disabled() { b.disabled(true) } else { b };
                Box::new(b.build())
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "RichTextArea",
            supports: |t| {
                rich_text_area(StyledString::with_text("hello", RichStyle::default())).supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    rich_text_area(StyledString::with_text("hello", RichStyle::default())),
                    t,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let b = apply_slots(
                    rich_text_area(StyledString::with_text("hello", RichStyle::default())),
                    cfg,
                )
                .accessibility_label(LABEL);
                let b = if cfg.disabled() { b.disabled(true) } else { b };
                Box::new(b.build())
            },
        },
        // badge-chip-styled + style-one-storage: a Chip is a control — it
        // resolves every state — so it belongs in the DRIVEN sweep. Its two
        // card siblings do not: a Badge resolves no state and is not an input
        // target, and a DatePicker rejects the BASE fill this sweep declares
        // (its box is its `frame_style` part). Both are covered from the other
        // side, by `behav_46 behav_style_target_soundness`.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Chip",
            supports: |t| chip("Tag").supports(t),
            declare: |t| {
                let _ = state_slot(chip("Tag"), t);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                // A chip is focusable only once it has an action
                // (`Chip::is_focusable`: an armed `clicked()` or `removable`),
                // exactly like the Button case's mounted shape — a bare token
                // is not in the tab ring, so Tab could never deliver the focus
                // this arm declares a slot for.
                let w = apply_slots(chip("Tag"), cfg).accessibility_label(LABEL);
                let w = if cfg.disabled() { w.disabled(true) } else { w };
                let _ = w.clicked();
                Box::new(w)
            },
        },
        // styleable-adoption family 4 — the node-backed widgets. A COLLAPSED
        // group without a body is its header alone, so the pointer and the
        // press land on the header node. A row and a sidebar own a child, so
        // their out-of-mount instances are built in a detached session.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "DisclosureGroup",
            state_scope: StateScope::Node,
            supports: |t| disclosure_group("More", Signal::new(false)).supports(t),
            declare: |t| {
                let _ = state_slot(disclosure_group("More", Signal::new(false)), t);
            },
            no_disabled_builder: false,
            role: None,
            build: |cfg| {
                let w = apply_slots(disclosure_group("More", Signal::new(false)), cfg)
                    .accessibility_role(openapp_a11y::AxRole::Generic)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "SelectableRow",
            state_scope: StateScope::Node,
            supports: |t| detached_build(|| selectable_row(text("Row")).supports(t)),
            declare: |t| {
                detached_build(|| {
                    let _ = state_slot(selectable_row(text("Row")), t);
                });
            },
            no_disabled_builder: false,
            role: None,
            build: |cfg| {
                let w = apply_slots(selectable_row(text("Row")), cfg)
                    .accessibility_role(openapp_a11y::AxRole::ListItem)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        // Row hosts (family 4): the widget centre, where the sweep points and
        // presses, lies ON a row — a pointer rung paints the row under the
        // pointer, never empty list area.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "ListView",
            state_scope: StateScope::Node,
            supports: |t| detached_build(|| probe_list().supports(t)),
            declare: |t| {
                detached_build(|| {
                    let _ = state_slot(probe_list(), t);
                });
            },
            no_disabled_builder: false,
            role: None,
            build: |cfg| {
                let w = apply_slots(probe_list(), cfg)
                    .accessibility_role(openapp_a11y::AxRole::ListBox)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "TableView",
            state_scope: StateScope::Node,
            supports: |t| detached_build(|| probe_table().supports(t)),
            declare: |t| {
                detached_build(|| {
                    let _ = state_slot(probe_table(), t);
                });
            },
            no_disabled_builder: false,
            role: None,
            build: |cfg| {
                let w = apply_slots(probe_table(), cfg)
                    .accessibility_role(openapp_a11y::AxRole::Grid)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Tree",
            supports: |t| probe_tree().supports(t),
            declare: |t| {
                let _ = state_slot(probe_tree(), t);
            },
            no_disabled_builder: false,
            role: None,
            state_scope: StateScope::Node,
            build: |cfg| {
                let w = apply_slots(probe_tree(), cfg)
                    .accessibility_role(openapp_a11y::AxRole::Tree)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "ColumnView",
            supports: |t| probe_columns().supports(t),
            declare: |t| {
                let _ = state_slot(probe_columns(), t);
            },
            no_disabled_builder: false,
            role: None,
            state_scope: StateScope::Node,
            build: |cfg| {
                let w = apply_slots(probe_columns(), cfg)
                    .accessibility_role(openapp_a11y::AxRole::Tree)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        // A menu panel (family 4): its highlighted row IS the pointer and
        // keyboard target, so it rejects the pointer rungs; base + disabled.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Menu",
            supports: |t| probe_menu().supports(t),
            declare: |t| {
                let _ = state_slot(probe_menu(), t);
            },
            no_disabled_builder: false,
            role: None,
            state_scope: StateScope::Node,
            build: |cfg| {
                let w = apply_slots(probe_menu(), cfg).accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::AxItem {
                role: openapp_a11y::AxRole::ListItem,
                label: "Docs",
            },
            observed_type: None,
            locator: Locator::Ax,
            name: "Breadcrumb",
            state_scope: StateScope::Node,
            supports: |t| {
                breadcrumb(
                    Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
                    |s: &String| s.clone(),
                )
                .supports(t)
            },
            declare: |t| {
                let _ = state_slot(
                    breadcrumb(
                        Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
                        |s: &String| s.clone(),
                    ),
                    t,
                );
            },
            no_disabled_builder: false,
            role: None,
            build: |cfg| {
                let w = apply_slots(
                    breadcrumb(
                        Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
                        |s: &String| s.clone(),
                    ),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        // The unselected published header is the pointer surface. A panel
        // can allocate body space even when its bodies paint no content.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::AxItem {
                role: openapp_a11y::AxRole::Tab,
                label: "B",
            },
            observed_type: None,
            locator: Locator::Ax,
            name: "TabPanel",
            state_scope: StateScope::Node,
            supports: |t| {
                detached_build(|| {
                    tab_panel(Signal::new(0u8))
                        .tab(0u8, "A", spacer_of(0.0))
                        .tab(1u8, "B", spacer_of(0.0))
                        .supports(t)
                })
            },
            declare: |t| {
                detached_build(|| {
                    let _ = state_slot(
                        tab_panel(Signal::new(0u8))
                            .tab(0u8, "A", spacer_of(0.0))
                            .tab(1u8, "B", spacer_of(0.0)),
                        t,
                    );
                });
            },
            no_disabled_builder: false,
            role: None,
            build: |cfg| {
                let w = apply_slots(
                    tab_panel(Signal::new(0u8))
                        .tab(0u8, "A", spacer_of(0.0))
                        .tab(1u8, "B", spacer_of(0.0)),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Sidebar",
            state_scope: StateScope::Node,
            supports: |t| detached_build(|| sidebar(column().child(text("nav"))).supports(t)),
            declare: |t| {
                detached_build(|| {
                    let _ = state_slot(sidebar(column().child(text("nav"))), t);
                });
            },
            no_disabled_builder: false,
            role: None,
            build: |cfg| {
                let w = apply_slots(sidebar(column().child(text("nav"))), cfg)
                    .accessibility_role(openapp_a11y::AxRole::Navigation)
                    .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(w.disabled(true))
                } else {
                    Box::new(w)
                }
            },
        },
        // The scroll viewport's own surface is Styleable; state slots reject.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "ScrollArea",
            supports: |target| {
                detached_build(|| {
                    openapp_widgets::scroll_area(column().child(text("a"))).supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::scroll_area(column().child(text("a"))),
                    target,
                );
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(openapp_widgets::scroll_area(column().child(text("a"))), cfg)
                        .accessibility_label(LABEL),
                )
            },
        },
        // Landed Avatar's disc is Styleable with a real base surface; state slots reject.
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Avatar",
            supports: |target| detached_build(|| openapp_widgets::avatar("AB").supports(target)),
            declare: |target| {
                let _ = state_slot(openapp_widgets::avatar("AB"), target);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(apply_slots(openapp_widgets::avatar("AB"), cfg).accessibility_label(LABEL))
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Badge",
            supports: |target| detached_build(|| (openapp_widgets::badge(3u32)).supports(target)),
            declare: |target| {
                let _ = state_slot(openapp_widgets::badge(3u32), target);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget =
                    apply_slots(openapp_widgets::badge(3u32), cfg).accessibility_label(LABEL);
                Box::new(widget)
            },
        },
        Case {
            base_observation: BaseObservation::FontRaster(code_font_fixture),
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "CodeArea",
            supports: |target| {
                detached_build(|| {
                    (openapp_widgets::code_area(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    ))))
                    .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::code_area(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    ))),
                    target,
                );
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(
                    openapp_widgets::code_area(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    ))),
                    cfg,
                )
                .accessibility_label(LABEL);
                Box::new(widget)
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedRootChild,
            name: "Column",
            supports: |target| {
                detached_build(|| {
                    (column().child(text(LABEL).accessibility_label(LABEL))).supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    column().child(text(LABEL).accessibility_label(LABEL)),
                    target,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget =
                    apply_slots(column().child(text(LABEL).accessibility_label(LABEL)), cfg)
                        .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: Some("PaletteBody"),
            locator: Locator::Ax,
            name: "CommandPalette",
            supports: |target| {
                detached_build(|| {
                    (openapp_widgets::command_palette(Signal::new(true))
                        .items(Signal::new(vec!["Open".to_string(), "Close".to_string()])))
                    .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::command_palette(Signal::new(true))
                        .items(Signal::new(vec!["Open".to_string(), "Close".to_string()])),
                    target,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: Some(openapp_a11y::AxRole::ListBox),
            build: |cfg| {
                // The center is in the first result band. Select the second result so
                // the row under the pointer resolves its pointer rung rather than
                // the deliberately dominant selected rung. Keep both real rows.
                let palette = openapp_widgets::command_palette(Signal::new(true))
                    .items(Signal::new(vec!["Open".to_string(), "Close".to_string()]));
                palette.set_selected_index_for_test(Some(1));
                let widget = apply_slots(palette, cfg).accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedType,
            name: "Container",
            supports: |target| {
                detached_build(|| {
                    (openapp_widgets::container().body(text(LABEL).accessibility_label(LABEL)))
                        .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::container().body(text(LABEL).accessibility_label(LABEL)),
                    target,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(
                    openapp_widgets::container().body(text(LABEL).accessibility_label(LABEL)),
                    cfg,
                );
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "GroupBox",
            supports: |target| {
                detached_build(|| {
                    (openapp_widgets::group_box("Title").body(text("body"))).supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::group_box("Title").body(text("body")),
                    target,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget =
                    apply_slots(openapp_widgets::group_box("Title").body(text("body")), cfg)
                        .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedType,
            name: "Icon",
            supports: |target| {
                detached_build(|| (openapp_widgets::icon(slot_glyph())).supports(target))
            },
            declare: |target| {
                let _ = state_slot(openapp_widgets::icon(slot_glyph()), target);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(openapp_widgets::icon(slot_glyph()), cfg);
                Box::new(widget)
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            // The mounted `type_name` stays "Image"; the source identity is
            // `ImageWidget` (card api-compat-residue, as style_support/roster.rs).
            observed_type: Some("Image"),
            locator: Locator::Ax,
            name: "ImageWidget",
            supports: |target| {
                detached_build(|| {
                    (openapp_widgets::image(openapp_paint::ImageSource::Bytes(
                        std::sync::Arc::from(include_bytes!("image_witness_48x24.png").as_slice()),
                    ))
                    .width(40.0)
                    .height(40.0))
                    .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::image(openapp_paint::ImageSource::Bytes(
                        std::sync::Arc::from(include_bytes!("image_witness_48x24.png").as_slice()),
                    ))
                    .width(40.0)
                    .height(40.0),
                    target,
                );
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(
                    openapp_widgets::image(openapp_paint::ImageSource::Bytes(
                        std::sync::Arc::from(include_bytes!("image_witness_48x24.png").as_slice()),
                    ))
                    .width(40.0)
                    .height(40.0),
                    cfg,
                )
                .accessibility_label(LABEL);
                Box::new(widget)
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "CalendarView",
            supports: |target| {
                detached_build(|| {
                    openapp_widgets::calendar_view(Signal::new(CalendarDate::from_ymd(2026, 1, 15)))
                        .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::calendar_view(Signal::new(CalendarDate::from_ymd(
                        2026, 1, 15,
                    ))),
                    target,
                );
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            // A month grid is taller than the park band, so it sits right of a
            // leading gap: the parked pointer lies outside it.
            build: |cfg| {
                Box::new(
                    openapp_widgets::row()
                        .child(openapp_widgets::spacer_of(12.0))
                        .child(
                            apply_slots(
                                openapp_widgets::calendar_view(Signal::new(
                                    CalendarDate::from_ymd(2026, 1, 15),
                                ))
                                .width(240.0),
                                cfg,
                            )
                            .accessibility_label(LABEL),
                        ),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "ColorPicker",
            supports: |target| {
                detached_build(|| {
                    openapp_widgets::color_picker(Signal::new(Color::rgb(0x33, 0x99, 0x66)))
                        .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::color_picker(Signal::new(Color::rgb(0x33, 0x99, 0x66))),
                    target,
                );
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                Box::new(
                    apply_slots(
                        openapp_widgets::color_picker(Signal::new(Color::rgb(0x33, 0x99, 0x66))),
                        cfg,
                    )
                    .accessibility_label(LABEL),
                )
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "DateTimePicker",
            supports: |target| {
                detached_build(|| {
                    openapp_widgets::date_time_picker(Signal::new(slot_date_time()))
                        .supports(target)
                })
            },
            declare: |target| {
                detached_build(|| {
                    let _ = state_slot(
                        openapp_widgets::date_time_picker(Signal::new(slot_date_time())),
                        target,
                    );
                });
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(
                    openapp_widgets::date_time_picker(Signal::new(slot_date_time())),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "LcdDisplay",
            supports: |target| {
                detached_build(|| (openapp_widgets::lcd_display("42")).supports(target))
            },
            declare: |target| {
                let _ = state_slot(openapp_widgets::lcd_display("42"), target);
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget =
                    apply_slots(openapp_widgets::lcd_display("42"), cfg).accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::AxItem {
                role: openapp_a11y::AxRole::RadioButton,
                label: "B",
            },
            observed_type: None,
            locator: Locator::Ax,
            name: "RadioGroup",
            supports: |target| {
                detached_build(|| {
                    (openapp_widgets::radio_group(Signal::new(0u8))
                        .option(0u8, "A")
                        .option(1u8, "B"))
                    .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::radio_group(Signal::new(0u8))
                        .option(0u8, "A")
                        .option(1u8, "B"),
                    target,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(
                    openapp_widgets::radio_group(Signal::new(0u8))
                        .option(0u8, "A")
                        .option(1u8, "B"),
                    cfg,
                )
                .accessibility_label(LABEL);
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::FontRaster(doc_font_fixture),
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "RichDocArea",
            supports: |target| detached_build(|| (populated_doc()).supports(target)),
            declare: |target| {
                let _ = state_slot(populated_doc(), target);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(populated_doc(), cfg).accessibility_label(LABEL);
                Box::new(widget)
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedType,
            name: "Row",
            supports: |target| {
                detached_build(|| {
                    (openapp_widgets::row().child(text(LABEL).accessibility_label(LABEL)))
                        .supports(target)
                })
            },
            declare: |target| {
                let _ = state_slot(
                    openapp_widgets::row().child(text(LABEL).accessibility_label(LABEL)),
                    target,
                );
            },
            no_disabled_builder: false,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(
                    openapp_widgets::row().child(text(LABEL).accessibility_label(LABEL)),
                    cfg,
                );
                if cfg.disabled() {
                    Box::new(widget.disabled(true))
                } else {
                    Box::new(widget)
                }
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::MountedType,
            name: "Text",
            supports: |target| detached_build(|| (text("Hello")).supports(target)),
            declare: |target| {
                let _ = state_slot(text("Hello"), target);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(text("Hello"), cfg).accessibility_label(LABEL);
                Box::new(widget)
            },
        },
        Case {
            base_observation: BaseObservation::Sentinel,
            pointer_target: PointerTarget::Center,
            observed_type: None,
            locator: Locator::Ax,
            name: "Toolbar",
            supports: |target| {
                detached_build(|| (openapp_widgets::toolbar().child(button("A"))).supports(target))
            },
            declare: |target| {
                let _ = state_slot(openapp_widgets::toolbar().child(button("A")), target);
            },
            no_disabled_builder: true,
            state_scope: StateScope::Node,
            role: None,
            build: |cfg| {
                let widget = apply_slots(openapp_widgets::toolbar().child(button("A")), cfg)
                    .accessibility_label(LABEL);
                Box::new(widget)
            },
        },
    ]
}

// ─────────────────────────────────────────────────────────────────────────────
// THE HARNESS DRIVE
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) fn slot_glyph() -> openapp_paint::Icon {
    openapp_paint::Icon::template(r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20" fill="currentColor"/></svg>"##).expect("parse slot glyph")
}

/// The date-time the `DateTimePicker` slot fixture binds.
fn slot_date_time() -> openapp_widgets::DateTime {
    openapp_widgets::DateTime::new(
        CalendarDate::from_ymd(2026, 1, 15),
        openapp_widgets::Time::from_hms(10, 30, 0),
    )
}
