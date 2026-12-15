//! Accessibility vocabulary: the roles, states and node payloads widgets
//! publish, and their translation into AccessKit nodes.
//!
//! # Public API
//!
//! - [`AxRole`] — the closed set of accessibility roles (button, checkbox,
//!   text field, slider, dialog, menu, list, tree, table, tab, heading, …).
//!   `#[non_exhaustive]`, so roles can be added without breaking a `match`.
//! - [`AxState`] — boolean / tri-state accessibility flags (focused, selected,
//!   checked, disabled, expanded, modal, live region, numeric value). Derives
//!   `Default` — the neutral starting state.
//! - [`AxToggle`] — the ONE "is this on" verdict (`Off` / `On` / `Mixed`)
//!   every checkable control carries in [`AxState::checked`].
//! - [`AxLiveRegion`] — politeness level for live-region announcements
//!   (Off / Polite / Assertive).
//! - [`AccessibilityNode`] — the per-widget payload a widget's
//!   `accessibility()` returns: role, optional name, optional value, and an
//!   [`AxState`].
//! - The item, grid and text vocabularies ([`AxItem`], [`AxItemCollection`],
//!   [`AxGrid`], [`AxTextSurface`], …) that collection and text widgets
//!   publish for their rows, cells and text runs.
//!
//! # Foreign-type discipline
//!
//! No AccessKit type appears in the public API. The translation into
//! `accesskit::Node` is crate-internal and reached by the widget runtime's
//! publish path, which hands the nodes to the platform accessibility adapter.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

/// Accessibility node produced by `openapp_widget::Widget::accessibility()`.
///
/// A `role` + `name` + `value` + `state` shape. The framework translates it
/// into the node the platform accessibility adapter publishes.
///
/// `AccessibilityNode` does **not** derive [`Default`] — the default
/// would be a `Decorative` node with no name / value, which is a footgun
/// (silently strips a widget from the AX tree). [`AccessibilityNode::new`]
/// takes the role explicitly; the `with_*` setters add the rest. See
/// [`AxState`] which DOES derive `Default`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AccessibilityNode {
    /// Semantic role of this node.
    pub role: AxRole,
    /// Accessible name (e.g., button label, alt text).
    pub name: Option<String>,
    /// Accessible value (e.g., text-field contents, slider value).
    pub value: Option<String>,
    /// Boolean / tri-state flags (focused, selected, checked, etc.).
    pub state: AxState,
}

impl AccessibilityNode {
    /// A node of `role` with no name, no value and default state.
    pub fn new(role: AxRole) -> Self {
        AccessibilityNode {
            role,
            name: None,
            value: None,
            state: AxState::default(),
        }
    }

    /// The accessible name (a `String`, or `None` for no name).
    pub fn with_name(mut self, name: impl Into<Option<String>>) -> Self {
        self.name = name.into();
        self
    }

    /// The accessible value (a `String`, or `None` for no value).
    pub fn with_value(mut self, value: impl Into<Option<String>>) -> Self {
        self.value = value.into();
        self
    }

    /// The boolean / tri-state flags.
    pub fn with_state(mut self, state: AxState) -> Self {
        self.state = state;
        self
    }
}

/// The accessibility roles a widget can publish.
///
/// `#[non_exhaustive]` so roles can be added without breaking downstream
/// `match`es.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum AxRole {
    /// Push-button.
    Button,
    /// Tri-state checkbox (also covers two-state).
    Checkbox,
    /// A single radio button inside a mutually-exclusive group
    /// ([`crate::AxRole::RadioButton`]). Maps to
    /// `accesskit::Role::RadioButton`. The one
    /// AX role the basic-controls family adds; published by
    /// `RadioGroup` so AT clients announce "radio button, selected, N of M".
    RadioButton,
    /// Single-line or multi-line text field.
    TextField,
    /// Slider control over a numeric range.
    Slider,
    /// Two-state on/off switch.
    Switch,
    /// Modal or non-modal dialog window.
    Dialog,
    /// Menu container (drop-down, context, app menu).
    Menu,
    /// Single item inside a menu.
    MenuItem,
    /// Single item inside a list / collection.
    ListItem,
    /// Heading at any level (the level, when known, rides on
    /// [`AxState::level`]).
    Heading,
    /// Read-only text paragraph.
    Paragraph,
    /// Read-only text whose characters assistive tech can navigate and
    /// select — a selectable label (`Text::selectable`). It
    /// publishes text runs and a text selection; the platform role is the
    /// same static text as [`Self::Paragraph`] (macOS `AXStaticText`), but
    /// only this role exposes the runs as text ranges.
    Label,
    /// A widget with no semantic role; used for layout-only containers.
    Generic,
    /// Explicit semantic group, including unnamed sibling text containers.
    Group,
    /// Ignored by the accessibility tree (decorative imagery, etc.).
    Decorative,
    /// Separator / divider between logical regions. Maps to
    /// `accesskit::Role::Splitter` (the AccessKit 0.23 spelling of the
    /// ARIA `separator` role).
    Separator,
    /// Container for a tablist (e.g. SegmentedControl). Maps to
    /// `accesskit::Role::TabList`.
    TabList,
    /// A single tab inside a `TabList`. Maps to
    /// `accesskit::Role::Tab`.
    Tab,
    /// Toolbar landmark. Maps to `accesskit::Role::Toolbar`.
    Toolbar,
    /// Numeric stepper input. Maps to `accesskit::Role::SpinButton`.
    SpinButton,
    /// Navigation landmark (Breadcrumb / nav-bar). Maps to
    /// `accesskit::Role::Navigation`.
    Navigation,
    /// Combobox input. Maps to `accesskit::Role::ComboBox`.
    ComboBox,
    /// Listbox container of selectable rows. Maps to
    /// `accesskit::Role::ListBox`.
    ListBox,
    /// A single option inside a `ListBox`. Maps to
    /// `accesskit::Role::ListBoxOption`.
    ListBoxOption,
    /// Tree container of hierarchical rows. Maps to
    /// `accesskit::Role::Tree`.
    Tree,
    /// Hierarchical table with rows, cells and expandable row state.
    TreeGrid,
    /// A single item inside a `Tree`. Maps to
    /// `accesskit::Role::TreeItem`.
    TreeItem,
    /// Time-sensitive alert (Toast). Maps to
    /// `accesskit::Role::Alert`.
    Alert,
    /// Determinate or indeterminate progress indicator. Maps to
    /// `accesskit::Role::ProgressIndicator` (`accesskit-0.23.0/src/lib.rs:170`).
    /// Published by `ProgressBar` so AT clients announce a
    /// determinate fraction (numeric value/min/max) or a busy indicator.
    ProgressIndicator,
    /// Color-well control (a color picker / swatch). Maps to
    /// `accesskit::Role::ColorWell` (`accesskit-0.24.1/src/lib.rs:129`). The
    /// ONE AX role the Pickers & Visual Controls
    /// family needs; published by `ColorPicker` so AT clients announce a color
    /// well carrying the current color string. The `#[non_exhaustive]` enum
    /// permits this additive variant.
    ColorWell,
    /// Multi-line editable text surface (code editor / document editor).
    /// Maps to `accesskit::Role::MultilineTextInput`. [`AxRole::TextField`]
    /// maps to the single-line `Role::TextInput`, so a multi-line editor
    /// publishes this role instead and AT clients announce it as multi-line.
    /// Published by `TextArea`, `RichTextArea`, `CodeArea` and `RichDocArea`.
    MultilineTextField,
    /// Container for a group of mutually-exclusive radio buttons. Maps to
    /// `accesskit::Role::RadioGroup` (`accesskit-0.24.1/src/lib.rs:176`; the
    /// vendored macOS adapter maps it to `NSAccessibilityRadioGroupRole`).
    /// a11y-airtight NS-tier fix — a `RadioGroup` container is a STRUCTURAL
    /// grouping role, NOT itself a `RadioButton`: the group used to publish
    /// `AxRole::RadioButton` (a radio button CONTAINING radio buttons, its
    /// label echoing the selected child), which made VoiceOver double-announce
    /// the selected option. The selection now travels ONLY in the per-option
    /// [`AxRole::RadioButton`] item nodes (their `selected` state); the
    /// container carries no `selected` bit and is named only by an EXPLICIT
    /// accessibility label. Not focusable / activatable / adjustable — the
    /// per-option items carry those.
    RadioGroup,
    /// Container for a two-dimensional editable data grid (spreadsheet / sheet
    /// / data table). Maps to `accesskit::Role::Grid`
    /// (`accesskit-0.24.1/src/lib.rs:150`). phase7.7 GR3-e — published by the
    /// grid host (SheetView / DocTable) as the enumerable root under which the
    /// visible [`AxRole::Row`] / [`AxRole::Cell`] / [`AxRole::ColumnHeader`]
    /// item nodes hang, so an AT can navigate a Word/Excel/Notion-class grid
    /// by row and cell.
    Grid,
    /// A single row inside a [`AxRole::Grid`]. Maps to `accesskit::Role::Row`
    /// (`accesskit-0.24.1/src/lib.rs:70`). phase7.7 GR3-e — published by the
    /// grid host (SheetView / DocTable) as a structural child of the grid,
    /// parenting the row's [`AxRole::Cell`] item nodes.
    Row,
    /// A single data cell inside a [`AxRole::Row`] / [`AxRole::Grid`]. Maps to
    /// `accesskit::Role::Cell` (`accesskit-0.24.1/src/lib.rs:66`). phase7.7
    /// GR3-e — published by the grid host (SheetView / DocTable) with
    /// [`AxState::row_index`] / [`AxState::col_index`] stamped from the
    /// GR2-resolved address, marked editable, and focused on `begin_edit`.
    Cell,
    /// A header cell labelling a column of a [`AxRole::Grid`]. Maps to
    /// `accesskit::Role::ColumnHeader` (`accesskit-0.24.1/src/lib.rs:94`).
    /// phase7.7 GR3-e — published by the grid host (SheetView / DocTable) for
    /// a header row so an AT announces the column a data cell belongs to.
    ColumnHeader,
    /// Informative image / pictorial content carrying alt text. Maps to
    /// `accesskit::Role::Image` (the vendored macOS adapter's upstream
    /// `NSAccessibilityImageRole` arm). a11y-airtight live-VO follow-up —
    /// alt-texted imagery (`Avatar`, named `ImageWidget`) used to publish
    /// [`AxRole::Generic`] and ride the named-Generic → `Role::Group`
    /// promotion, so VoiceOver announced "Alice Cooper, group" instead of
    /// "Alice Cooper, image". `Role::Image` is NOT hoisted by
    /// accesskit_consumer's `common_filter` (only `GenericContainer` is), so
    /// no promotion is needed — the role survives to the platform tree as-is.
    /// UNLABELED imagery stays decorative-by-default (publishes no node at
    /// all — the documented dev-supplies-alt-text exception to the opt-out
    /// doctrine). The `#[non_exhaustive]` enum permits this additive variant.
    Image,
    /// An OPERABLE separator: a divider the user moves (Splitter, SplitView).
    /// Maps to `accesskit::Role::Splitter`, like the structural
    /// [`AxRole::Separator`] (AccessKit has ONE role for the ARIA
    /// `separator`). What tells them apart for an AT is what it is offered: a
    /// `Splitter` is focusable and adjustable (Focus, and Increment /
    /// Decrement / SetValue over its `AxNumeric` position). A `Separator` is
    /// offered nothing: a divider published as `Separator` could not be
    /// focused or moved by an AT.
    Splitter,
    /// A single-line text field whose job is a search query (launch-widgets
    /// lane A, `SearchField`). Maps to `accesskit::Role::SearchInput`, so a
    /// screen reader announces "search field", not "text field".
    SearchField,
    /// A modal dialog that interrupts with a message and asks for an answer
    /// (launch-widgets lane B, `alert` / `confirm`). Maps to
    /// `accesskit::Role::AlertDialog`.
    AlertDialog,
    /// A navigation target: activating it goes somewhere (launch-widgets lane C,
    /// `Text` link runs and the link-style `Button`). Maps to
    /// `accesskit::Role::Link`.
    Link,
}

impl AxRole {
    /// The short lowercase word an AT announces for this role (`"button"`,
    /// `"menu item"`, `"text area"`), as a row label in an inspector shows it.
    /// The two layout roles ([`Self::Generic`], [`Self::Group`]) both read
    /// `"group"`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Checkbox => "checkbox",
            Self::RadioButton => "radio",
            Self::TextField => "text field",
            Self::Slider => "slider",
            Self::Switch => "switch",
            Self::Dialog => "dialog",
            Self::Menu => "menu",
            Self::MenuItem => "menu item",
            Self::ListItem => "list item",
            Self::Heading => "heading",
            Self::Paragraph => "paragraph",
            Self::Label => "label",
            Self::Generic | Self::Group => "group",
            Self::Decorative => "decorative",
            Self::Separator => "separator",
            Self::Splitter => "splitter",
            Self::TabList => "tablist",
            Self::Tab => "tab",
            Self::Toolbar => "toolbar",
            Self::SpinButton => "spin button",
            Self::Navigation => "navigation",
            Self::ComboBox => "combobox",
            Self::ListBox => "listbox",
            Self::ListBoxOption => "option",
            Self::Tree => "tree",
            Self::TreeGrid => "tree grid",
            Self::TreeItem => "tree item",
            Self::Alert => "alert",
            Self::ProgressIndicator => "progress",
            Self::ColorWell => "color well",
            Self::MultilineTextField => "text area",
            Self::RadioGroup => "radio group",
            Self::Grid => "grid",
            Self::Row => "row",
            Self::Cell => "cell",
            Self::ColumnHeader => "column header",
            Self::Image => "image",
            Self::SearchField => "search field",
            Self::AlertDialog => "alert dialog",
            Self::Link => "link",
        }
    }
}

/// Numeric range carrier for navigable numeric controls (Slider /
/// SpinButton).
///
/// The framework's `value: Option<String>`
/// path carries only the human-readable readout (e.g. `"0.5 (min 0, max 1)"`);
/// AccessKit models the navigable numeric range separately via
/// `set_numeric_value` / `set_min_numeric_value` / `set_max_numeric_value` /
/// `set_numeric_value_step` (all `f64`,
/// `accesskit-0.23.0/src/lib.rs:1902-1905`). Without these, VoiceOver
/// announces a slider/spinbutton as **opaque text**, not a control with
/// increment/decrement + percent.
///
/// This additive carrier (lives on [`AxState::numeric`], default `None`)
/// lets a producer publish the numeric range **in addition to** the string
/// `value` (the two coexist — string for the spoken readout, numeric for
/// navigation). Each sub-field is independently optional: a continuous
/// slider sets `step = None`. `ax_node_to_accesskit` maps each present
/// sub-field onto the corresponding accesskit setter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct AxNumeric {
    /// Current numeric value → `accesskit::Node::set_numeric_value`.
    pub value: Option<f64>,
    /// Inclusive lower bound → `set_min_numeric_value`.
    pub min: Option<f64>,
    /// Inclusive upper bound → `set_max_numeric_value`.
    pub max: Option<f64>,
    /// Quantization step → `set_numeric_value_step`. `None` for a
    /// continuous control.
    pub step: Option<f64>,
}

impl AxNumeric {
    /// The current numeric value.
    pub fn with_value(mut self, value: impl Into<Option<f64>>) -> Self {
        self.value = value.into();
        self
    }

    /// The inclusive lower bound.
    pub fn with_min(mut self, min: impl Into<Option<f64>>) -> Self {
        self.min = min.into();
        self
    }

    /// The inclusive upper bound.
    pub fn with_max(mut self, max: impl Into<Option<f64>>) -> Self {
        self.max = max.into();
        self
    }

    /// The quantization step; `None` for a continuous control.
    pub fn with_step(mut self, step: impl Into<Option<f64>>) -> Self {
        self.step = step.into();
        self
    }
}

/// An INBOUND request from an assistive technology to CHANGE a numeric
/// control's value — the operable counterpart to the outbound [`AxNumeric`]
/// range.
///
/// The macOS AccessKit adapter turns a VoiceOver / Voice Control "adjust"
/// gesture (or `AXIncrement` / `AXDecrement` / `accessibilitySetValue:`)
/// into an accesskit `Action::Increment` / `Action::Decrement` /
/// `Action::SetValue` `ActionRequest`. The runtime resolves the target
/// `NodeId` back to a `WidgetId` and hands this enum to the owning widget
/// via `Widget::accessibility_adjust_value` (the numeric sibling of the
/// `Widget::set_accessibility_text_selection` inbound-text leg). The widget
/// steps or sets its own value `Signal` (clamped to its `[min, max]`),
/// which republishes the updated [`AxNumeric`] on the next frame — so the
/// declared adjust action is never a silently-inert gesture.
///
/// A control declares which of these it accepts by exposing an [`AxNumeric`]
/// on an *adjustable* role (`Slider` / `SpinButton`); `ax_node_to_accesskit`
/// then declares the corresponding accesskit `Action`s so a real AT actually
/// SENDS the request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxValueAction {
    /// Increase the value by one step (accesskit `Action::Increment`).
    Increment,
    /// Decrease the value by one step (accesskit `Action::Decrement`).
    Decrement,
    /// Replace the value with `f64` (accesskit `Action::SetValue` carrying
    /// `ActionData::NumericValue` / a parsed `ActionData::Value`). The
    /// runtime guarantees the payload is finite before it reaches the
    /// widget; the widget clamps it into its own `[min, max]`.
    SetValue(f64),
}

/// An INBOUND request from an assistive technology to EXPAND or COLLAPSE a
/// collapsible control — the operable counterpart to the outbound
/// [`AxState::expanded`] tri-state readout.
///
/// The macOS AccessKit adapter turns a VoiceOver disclosure gesture (or
/// `AXExpand` / `AXCollapse` / an ARIA `aria-expanded` toggle) into an
/// accesskit `Action::Expand` / `Action::Collapse` `ActionRequest`. The
/// runtime resolves the target `NodeId` back to a `WidgetId` and hands this
/// enum to the owning widget via [`crate`]'s `Widget::set_accessibility_expand_action`
/// (the collapsible sibling of [`AxValueAction`] / the text-selection inbound
/// leg). The widget flips its own disclosure / open `Signal`
/// (reactive-by-design — no callback), which republishes the updated
/// [`AxState::expanded`] on the next frame — so the declared expand/collapse
/// action is never a silently-inert gesture.
///
/// A control declares which of these it accepts by publishing an
/// [`AxState::expanded`] tri-state (`Some(false)` ⇒ the node can EXPAND, so
/// `ax_node_to_accesskit` declares `Action::Expand`; `Some(true)` ⇒ it can
/// COLLAPSE, so it declares `Action::Collapse`) — the direction offered always
/// matches the current state, so a real AT only ever SENDS the action that
/// actually changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxExpandAction {
    /// Reveal the collapsible region (accesskit `Action::Expand`). Declared
    /// only when the node is currently `expanded == Some(false)`.
    Expand,
    /// Hide the collapsible region (accesskit `Action::Collapse`). Declared
    /// only when the node is currently `expanded == Some(true)`.
    Collapse,
}

/// An INBOUND request from an assistive technology targeting a single
/// SYNTHETIC COLLECTION ITEM (a materialized row/cell published via
/// [`AxItemCollection`]), the operable counterpart to the outbound per-item
/// nodes.
///
/// A collection widget (list / table / tree / virtual list) publishes its
/// visible items as synthetic `accesskit::Node` children keyed by a STABLE
/// per-item `key` (see [`AxItem::key`]); the items carry no backing `WidgetId`,
/// so an `Action::Click` / `Action::ScrollIntoView` on one cannot be resolved
/// through the widget-id ⇒ node-id identity the runtime uses for real widgets.
/// Instead the publish engine records a reverse edge (item NodeId → `(owning
/// widget, key)`); the runtime resolves an inbound request against it and hands
/// this enum to the owning widget via `Widget::accessibility_item_action` (the
/// collection sibling of [`AxValueAction`] / the text-selection inbound leg).
/// The widget reacts by writing its own selection / scroll `Signal`
/// (reactive-by-design — no callback), which republishes the updated item
/// state next frame.
///
/// A control declares which items accept `Click` implicitly: the item's role
/// (`ListItem` / `TreeItem` / `ListBoxOption`) drives `ax_node_to_accesskit`
/// to `add_action(Action::Click)` on the item node, so a real AT only SENDS the
/// request to an activatable item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxItemAction {
    /// Activate the item (accesskit `Action::Click` — the VoiceOver "press" on
    /// a row). The widget typically selects / opens the keyed item.
    Click,
    /// Bring the item into view (accesskit `Action::ScrollIntoView`). The
    /// widget scrolls its viewport so the keyed item is visible — the operable
    /// path for a virtualized collection whose target row is not currently
    /// materialized.
    ScrollIntoView,
}

/// Live-region politeness level.
///
/// Mirrors the ARIA `aria-live` enumeration; consumed by AccessKit via
/// the `Node::set_live(Live::Polite | Live::Assertive)` setter. The
/// `Off` variant is structurally equivalent to "no live region" — call
/// sites should set [`AxState::live_region`] to `None` rather than
/// `Some(AxLiveRegion::Off)` in that case (the translator treats both
/// shapes the same).
///
/// Used by Toast (`AxRole::Alert`). AT clients announce
/// `Polite` regions when idle and `Assertive` regions immediately,
/// interrupting any in-progress announcement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AxLiveRegion {
    /// Live-region announcements suppressed.
    Off,
    /// Announce when the AT client is idle. Toast default.
    Polite,
    /// Announce immediately, interrupting any in-progress announcement.
    Assertive,
}

/// The ONE "is this on" verdict: a checkbox, a switch, a
/// toggle button, a radio option, a pressed chip and a checkable menu row all
/// carry their state as `Some(AxToggle)` in [`AxState::checked`], which the
/// translator emits as AccessKit `toggled` on EVERY role — the property the
/// platform adapters read (macOS AXValue, UIA Toggle / SelectionItem, AT-SPI
/// Checked). `None` in `checked` means only "not checkable".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxToggle {
    /// Not checked / not pressed / not the chosen option.
    Off,
    /// Checked / pressed / the chosen option.
    On,
    /// Indeterminate — a tri-state checkbox summarizing mixed children.
    Mixed,
}

impl From<bool> for AxToggle {
    fn from(on: bool) -> Self {
        if on {
            AxToggle::On
        } else {
            AxToggle::Off
        }
    }
}

/// Orientation announced by assistive technology. For a splitter this is the
/// divider's own direction, perpendicular to the pane arrangement axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxOrientation {
    /// Runs from left to right.
    Horizontal,
    /// Runs from top to bottom.
    Vertical,
}

/// Boolean / tri-state accessibility flags.
///
/// All fields default to `false` / `None` — call sites that want a
/// neutral starting state start from `AxState::default()` and chain the
/// `with_*` setters for only the fields that matter.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct AxState {
    /// Direction of an oriented control; None when unspecified.
    pub orientation: Option<AxOrientation>,
    /// Has keyboard focus.
    pub focused: bool,
    /// Selected (e.g., list item, tab).
    pub selected: bool,
    /// The "is this on" verdict of a checkable node ([`AxToggle`]); `None`
    /// means the node is not checkable. Emitted as AccessKit `toggled` for
    /// every `Some`, on every role.
    pub checked: Option<AxToggle>,
    /// Disabled — events ignored, AX clients announce as unavailable.
    pub disabled: bool,
    /// Read-only editor: selectable and copyable, but user mutation is refused.
    pub read_only: bool,
    /// The input must be completed; validation remains the app's contract.
    pub required: bool,
    /// Validation has failed for the currently presented field value.
    pub invalid: bool,
    /// Tri-state expanded for collapsible disclosures: `Some(true)` =
    /// expanded, `Some(false)` = collapsed, `None` = not expandable.
    pub expanded: Option<bool>,
    /// Modal dialog flag — `true` when this node is a modal dialog
    /// (Dialog / FormDialog / ModalDialog). AT clients consume this
    /// flag to confine focus traversal to the modal subtree per the
    /// AccessKit modal-flag semantic. Maps to `accesskit::Node::set_modal(true)`
    /// in `ax_node_to_accesskit`.
    pub is_modal: bool,
    /// Live-region politeness. `None` = not a live region; `Some(_)`
    /// = announce on update with the given politeness. Used by Toast
    /// (`AxRole::Alert`) — Toast nodes carry
    /// `Some(AxLiveRegion::Polite)` so AT clients announce when idle.
    /// Maps to `accesskit::Node::set_live(Live::Polite | Live::Assertive)`
    /// in `ax_node_to_accesskit`.
    pub live_region: Option<AxLiveRegion>,
    /// Optional navigable numeric range
    /// for Slider / SpinButton controls. `None` (the default) = not a
    /// numeric control. `Some(_)` carries the value/min/max/step that
    /// `ax_node_to_accesskit` maps onto the accesskit
    /// `set_numeric_value*` setters — **in addition to** the human-readable
    /// [`AccessibilityNode::value`] string (the two coexist). Additive
    /// (`numeric: None` default). See [`AxNumeric`].
    pub numeric: Option<AxNumeric>,
    /// **Set-membership position** — the 1-based index of this node inside its
    /// containing set (accesskit `PositionInSet`). `None` (the default) = not a
    /// set member; public zero emits no position. Encodes as a zero-based
    /// `accesskit::Node::set_position_in_set` in
    /// `ax_node_to_accesskit`. AT clients announce "N of M" when a node
    /// carries this + [`Self::size_of_set`]; without it a list/radio/tab item
    /// lacks this explicit ordinal metadata. Native AT speech must be verified
    /// separately from the AccessKit property encoding. The synthetic per-item
    /// publish path
    /// (`Widget::accessibility_items`) STAMPS this derived from the item's
    /// absolute model index, but any widget publishing a set member directly
    /// (a `RadioButton`, a `Tab`) may also set it. Additive (`None` default).
    pub position_in_set: Option<usize>,
    /// **Set cardinality** — the total number of items in the set this node
    /// belongs to (or, on a container node, the set it owns) — accesskit
    /// `SizeOfSet`. `None` (default) = not a set / unknown. Maps onto
    /// `accesskit::Node::set_size_of_set`. Paired with [`Self::position_in_set`]
    /// for the "N of M" announcement; on a *container* (ListBox / Tree) it is
    /// the total count even when only a virtualized window is materialized — so
    /// an AT reports "30 items" while only 10 rows exist as nodes. Additive
    /// (`None` default).
    pub size_of_set: Option<usize>,
    /// **Hierarchy level** — the 1-based depth of this node in a hierarchical
    /// structure (tree item nesting depth, heading level) — accesskit `Level`.
    /// `None` (default) = no explicit level. Encodes as a zero-based
    /// `accesskit::Node::set_level`. Public zero emits no level. A `TreeItem`
    /// carries its nesting depth; a `Heading` may carry its H1–H6 level.
    /// Additive (`None` default).
    pub level: Option<usize>,
    /// **Placeholder / ghost-text** — the hint text an editable control shows
    /// when empty (e.g. `text_field(..).placeholder("you@example.com")`).
    /// `None` (the default) = no placeholder. Maps onto
    /// `accesskit::Node::set_placeholder` in `ax_node_to_accesskit`.
    ///
    /// a11y-airtight NS-tier fix — a placeholder is a HINT, **not** the
    /// control's accessible NAME. AccessKit models it as a first-class property
    /// distinct from `label`: *"If a text input has placeholder text, it should
    /// be exposed through this property rather than `label`"* (accesskit
    /// `0.24.1/src/lib.rs:1944`). The editable-text widgets used to fold the
    /// placeholder into [`AccessibilityNode::name`] as a "zero-API name floor",
    /// which made VoiceOver announce the field's LABEL as its placeholder — and
    /// keep doing so once other, properly-labelled fields had content. The
    /// placeholder now travels here (the accesskit placeholder channel), leaving
    /// `name` to carry ONLY an explicit accessibility label / `labelled_by`
    /// relation (or `None`).
    ///
    /// This is NOT redacted for a secure field: a placeholder is authored hint
    /// text, never user content, so a `password(true)` field still publishes it
    /// (only the `value` is masked and the text runs are withheld).
    ///
    /// Additive optional carrier (mirrors [`Self::numeric`] /
    /// [`Self::position_in_set`]; `None` default).
    pub placeholder: Option<String>,
    /// **Grid-cell row address** — the 0-based row index of this cell inside its
    /// containing [`AxRole::Grid`] — accesskit `RowIndex`. `None` (the default)
    /// = not a grid cell. Maps onto `accesskit::Node::set_row_index`
    /// (`accesskit-0.24.1/src/lib.rs:1995`) in `ax_node_to_accesskit`, so an
    /// AT announces "row 202" for a virtualized cell that materializes far from
    /// the model origin.
    ///
    /// phase7.7 GR3-e — STAMPED by the grid host onto each synthetic
    /// [`AxRole::Cell`] / [`AxRole::ColumnHeader`] item node (`AxItem::node`)
    /// from the GR2-resolved cell address, paired with [`Self::col_index`].
    /// Additive optional carrier (mirrors [`Self::position_in_set`]; `None`
    /// default).
    pub row_index: Option<usize>,
    /// **Grid-cell column address** — the 0-based column index of this cell
    /// inside its containing [`AxRole::Grid`] — accesskit `ColumnIndex`. `None`
    /// (the default) = not a grid cell. Maps onto
    /// `accesskit::Node::set_column_index` (`accesskit-0.24.1/src/lib.rs:1996`)
    /// in `ax_node_to_accesskit`.
    ///
    /// phase7.7 GR3-e — STAMPED by the grid host alongside [`Self::row_index`]
    /// so an AT resolves the exact (row, column) address of a cell.
    /// Additive optional carrier (`None` default).
    pub col_index: Option<usize>,
    /// Original logical row extent of a merged grid anchor.
    pub row_span: Option<usize>,
    /// Original logical column extent of a merged grid anchor.
    pub col_span: Option<usize>,
}

impl AxState {
    /// Has keyboard focus.
    pub const fn with_focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Selected.
    pub const fn with_selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// The toggle verdict of a checkable node; `None` when not checkable.
    pub fn with_checked(mut self, checked: impl Into<Option<AxToggle>>) -> Self {
        self.checked = checked.into();
        self
    }

    /// Disabled.
    pub const fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Read-only editor.
    pub const fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// The input must be completed.
    pub const fn with_required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Expanded (`true`) or collapsed (`false`); `None` when not expandable.
    pub fn with_expanded(mut self, expanded: impl Into<Option<bool>>) -> Self {
        self.expanded = expanded.into();
        self
    }

    /// A modal dialog.
    pub const fn with_is_modal(mut self, is_modal: bool) -> Self {
        self.is_modal = is_modal;
        self
    }

    /// Live-region politeness; `None` when not a live region.
    pub fn with_live_region(mut self, live_region: impl Into<Option<AxLiveRegion>>) -> Self {
        self.live_region = live_region.into();
        self
    }

    /// Set the control's announced orientation.
    pub fn with_orientation(mut self, orientation: impl Into<Option<AxOrientation>>) -> Self {
        self.orientation = orientation.into();
        self
    }

    /// The navigable numeric range; `None` when not a numeric control.
    pub fn with_numeric(mut self, numeric: impl Into<Option<AxNumeric>>) -> Self {
        self.numeric = numeric.into();
        self
    }

    /// The 1-based position inside the containing set.
    pub fn with_position_in_set(mut self, position_in_set: impl Into<Option<usize>>) -> Self {
        self.position_in_set = position_in_set.into();
        self
    }

    /// The number of items in the set.
    pub fn with_size_of_set(mut self, size_of_set: impl Into<Option<usize>>) -> Self {
        self.size_of_set = size_of_set.into();
        self
    }

    /// The 1-based hierarchy level.
    pub fn with_level(mut self, level: impl Into<Option<usize>>) -> Self {
        self.level = level.into();
        self
    }

    /// The placeholder hint text (a `String`).
    pub fn with_placeholder(mut self, placeholder: impl Into<Option<String>>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// The 0-based grid row of a cell.
    pub fn with_row_index(mut self, row_index: impl Into<Option<usize>>) -> Self {
        self.row_index = row_index.into();
        self
    }

    /// The 0-based grid column of a cell.
    pub fn with_col_index(mut self, col_index: impl Into<Option<usize>>) -> Self {
        self.col_index = col_index.into();
        self
    }

    /// The row extent of a merged grid anchor.
    pub fn with_row_span(mut self, row_span: impl Into<Option<usize>>) -> Self {
        self.row_span = row_span.into();
        self
    }

    /// The column extent of a merged grid anchor.
    pub fn with_col_span(mut self, col_span: impl Into<Option<usize>>) -> Self {
        self.col_span = col_span.into();
        self
    }
}

/// Map an [`AxRole`] to the closest `accesskit::Role` analogue.
///
/// The accesskit `Role` enum is much larger than the framework's role
/// set; this function picks the closest semantic match. The mapping
/// pins:
///
/// - `Button` → `accesskit::Role::Button`
/// - `Checkbox` → `accesskit::Role::CheckBox`
/// - `RadioButton` → `accesskit::Role::RadioButton` (the one
///   basic-controls family AX role beyond the core set; published by `RadioGroup`)
/// - `TextField` → `accesskit::Role::TextInput`
/// - `Slider` → `accesskit::Role::Slider`
/// - `Switch` → `accesskit::Role::Switch`
/// - `Dialog` → `accesskit::Role::Dialog`
/// - `Menu` → `accesskit::Role::Menu`
/// - `MenuItem` → `accesskit::Role::MenuItem`
/// - `ListItem` → `accesskit::Role::ListItem`
/// - `Heading` → `accesskit::Role::Heading`
/// - `Paragraph` → `accesskit::Role::Paragraph`
/// - `Label` → `accesskit::Role::Label` (the static-text role accesskit
///   exposes text ranges on)
/// - `Generic` → `accesskit::Role::GenericContainer`
/// - `Decorative` → `accesskit::Role::Unknown` (AT clients ignore)
/// - `Separator` → `accesskit::Role::Splitter` (AccessKit
///   0.23 spells the ARIA `separator` role as `Splitter`)
/// - `TabList` → `accesskit::Role::TabList`
/// - `Tab` → `accesskit::Role::Tab`
/// - `Toolbar` → `accesskit::Role::Toolbar`
/// - `SpinButton` → `accesskit::Role::SpinButton`
/// - `Navigation` → `accesskit::Role::Navigation`
/// - `ComboBox` → `accesskit::Role::ComboBox`
/// - `ListBox` → `accesskit::Role::ListBox`
/// - `ListBoxOption` → `accesskit::Role::ListBoxOption`
/// - `Tree` → `accesskit::Role::Tree`
/// - `TreeItem` → `accesskit::Role::TreeItem`
/// - `Alert` → `accesskit::Role::Alert` (Toast live region)
/// - `ProgressIndicator` → `accesskit::Role::ProgressIndicator` (published
///   by `ProgressBar`)
/// - `ColorWell` → `accesskit::Role::ColorWell` (published
///   by `ColorPicker`)
/// - `MultilineTextField` → `accesskit::Role::MultilineTextInput`
///   (CodeArea seam #5)
/// - `RadioGroup` → `accesskit::Role::RadioGroup` (a11y-airtight — the
///   structural container for a mutually-exclusive radio set, published by
///   `RadioGroup` so AT clients announce a radio group, not a radio button)
/// - `Grid` → `accesskit::Role::Grid` (phase7.7 GR3-e — the editable data-grid
///   container; `accesskit-0.24.1/src/lib.rs:150`; published by the grid host
///   SheetView / DocTable)
/// - `Row` → `accesskit::Role::Row` (phase7.7 GR3-e —
///   `accesskit-0.24.1/src/lib.rs:70`)
/// - `Cell` → `accesskit::Role::Cell` (phase7.7 GR3-e —
///   `accesskit-0.24.1/src/lib.rs:66`)
/// - `ColumnHeader` → `accesskit::Role::ColumnHeader` (phase7.7 GR3-e —
///   `accesskit-0.24.1/src/lib.rs:94`)
/// - `Image` → `accesskit::Role::Image` (a11y-airtight live-VO follow-up —
///   alt-texted imagery published by `Avatar` / named `ImageWidget`; the
///   vendored macOS adapter maps it to `AXImage` so VoiceOver announces
///   "name, image" instead of the pre-fix "name, group")
fn ax_role_to_accesskit(role: AxRole) -> accesskit::Role {
    match role {
        AxRole::Button => accesskit::Role::Button,
        AxRole::Checkbox => accesskit::Role::CheckBox,
        // Phase 4.6 (P4.6.3, D5) — `RadioButton` is the one net-new AX role
        // the basic-controls family needs; `accesskit-0.23.0/src/lib.rs:83`
        // defines `Role::RadioButton`. AP#18: reverting THIS arm drives the
        // RadioGroup a11y-mapping behavioral test RED.
        AxRole::RadioButton => accesskit::Role::RadioButton,
        AxRole::TextField => accesskit::Role::TextInput,
        AxRole::Slider => accesskit::Role::Slider,
        AxRole::Switch => accesskit::Role::Switch,
        AxRole::Dialog => accesskit::Role::Dialog,
        AxRole::Menu => accesskit::Role::Menu,
        AxRole::MenuItem => accesskit::Role::MenuItem,
        AxRole::ListItem => accesskit::Role::ListItem,
        AxRole::Heading => accesskit::Role::Heading,
        AxRole::Paragraph => accesskit::Role::Paragraph,
        AxRole::Label => accesskit::Role::Label,
        // ANONYMOUS generic wrappers only — a NAMED Generic is promoted to
        // accesskit::Role::Group by `ax_node_to_accesskit` (which sees the
        // name; this pure-role fn cannot). accesskit_consumer's common_filter
        // unconditionally hoists GenericContainer nodes out of the platform
        // tree (filters.rs:32) — exactly right for unlabeled layout wrappers
        // (column/container noise vanishes for AT), but it erased labeled
        // section groups and made childless labeled generics (avatars)
        // VANISH from the AT tree entirely (live-VoiceOver finding #3).
        AxRole::Generic => accesskit::Role::GenericContainer,
        AxRole::Group => accesskit::Role::Group,
        // Informative imagery — survives the consumer filter as-is (only
        // GenericContainer is hoisted), so no name-based promotion applies.
        // AP#18: reverting THIS arm to `Role::GenericContainer` drives
        // behav_a11y_image_role_survives_to_platform_tree RED.
        AxRole::Image => accesskit::Role::Image,
        AxRole::Decorative => accesskit::Role::Unknown,
        AxRole::Separator => accesskit::Role::Splitter,
        // The operable separator shares the platform role; its Focus / adjust
        // actions (declare_inbound_actions) are what make it a moving divider.
        AxRole::Splitter => accesskit::Role::Splitter,
        // launch-widgets Phase 0 — the three launch roles.
        AxRole::SearchField => accesskit::Role::SearchInput,
        AxRole::AlertDialog => accesskit::Role::AlertDialog,
        AxRole::Link => accesskit::Role::Link,
        AxRole::TabList => accesskit::Role::TabList,
        AxRole::Tab => accesskit::Role::Tab,
        AxRole::Toolbar => accesskit::Role::Toolbar,
        AxRole::SpinButton => accesskit::Role::SpinButton,
        AxRole::Navigation => accesskit::Role::Navigation,
        AxRole::ComboBox => accesskit::Role::ComboBox,
        AxRole::ListBox => accesskit::Role::ListBox,
        AxRole::ListBoxOption => accesskit::Role::ListBoxOption,
        AxRole::Tree => accesskit::Role::Tree,
        AxRole::TreeGrid => accesskit::Role::TreeGrid,
        AxRole::TreeItem => accesskit::Role::TreeItem,
        AxRole::Alert => accesskit::Role::Alert,
        // P4.12 / ax-prog-9 — net-new progress role. accesskit-0.23 defines
        // Role::ProgressIndicator at src/lib.rs:170. AP#18: reverting THIS arm
        // drives ax_progress_round_through_translation.rs:137
        // (role()==ProgressIndicator) RED.
        AxRole::ProgressIndicator => accesskit::Role::ProgressIndicator,
        // Phase 6.3 (p63-07) — net-new color-well role. accesskit-0.24.1
        // defines Role::ColorWell at src/lib.rs:129. AP#18: reverting THIS arm
        // drives the ColorPicker a11y-mapping behavioral test RED (the
        // published role fails to translate to accesskit::Role::ColorWell).
        AxRole::ColorWell => accesskit::Role::ColorWell,
        // CodeArea seam #5 — net-new multiline-text role. accesskit-0.24.1
        // defines Role::MultilineTextInput at src/lib.rs:104. AP#18:
        // reverting THIS arm (e.g. to Role::TextInput) drives the
        // exhaustive-table row and the CodeArea a11y-mapping gate RED.
        AxRole::MultilineTextField => accesskit::Role::MultilineTextInput,
        // a11y-airtight NS-tier — net-new structural container role for a
        // mutually-exclusive radio set. accesskit-0.24.1 defines
        // Role::RadioGroup at src/lib.rs:176 (vendored macOS adapter maps it
        // to NSAccessibilityRadioGroupRole). AP#18: reverting THIS arm (e.g.
        // to Role::RadioButton) drives the RadioGroup container-role behavioral
        // test RED (the group announces as a radio button again).
        AxRole::RadioGroup => accesskit::Role::RadioGroup,
        // phase7.7 GR3-e — the four net-new grid roles so a Word/Excel/Notion
        // -class editable grid is enumerable (Grid container -> Row -> Cell,
        // plus ColumnHeader for sheet/table headers). accesskit-0.24.1 defines
        // Role::Grid at src/lib.rs:150, Role::Row at :70, Role::Cell at :66,
        // Role::ColumnHeader at :94. AP#18: reverting ANY of these arms re-REDs
        // the ax_role_to_accesskit_maps_each_grid_role source-presence witness
        // AND the exhaustive-table row for that role; reverting the enum
        // variants they map ALSO hard-fails this no-wildcard match's
        // exhaustiveness (the closed-set anchor), so the arms cannot outlive
        // the variants.
        AxRole::Grid => accesskit::Role::Grid,
        AxRole::Row => accesskit::Role::Row,
        AxRole::Cell => accesskit::Role::Cell,
        AxRole::ColumnHeader => accesskit::Role::ColumnHeader,
    }
}

/// Per-line text run for browse-mode text semantics (CodeArea seam #5,
/// full-a11y leg).
///
/// One `AxTextRun` per **visual line** of an editable text surface. The
/// publish engine expands each run into a synthetic `accesskit::Node` with
/// `Role::TextRun`, parented under the widget's own node — the structure
/// `accesskit_consumer::supports_text_ranges` requires before ANY macOS
/// text attribute (`AXSelectedTextRange`, `AXNumberOfCharacters`,
/// `AXStringForRange`, caret line reporting) is exposed. With no on-line
/// sibling relations, each run IS its own line (the consumer treats a run
/// with no `previous_on_line` as a line start), which is exactly the
/// one-run-per-line contract here.
///
/// v1 publishes the selection/caret-critical property set only: `text` +
/// `character_lengths` (+ LTR direction stamped by the translator). The
/// pixel-geometry properties (`bounds`, `character_positions`,
/// `character_widths` — needed only by `AXBoundsForRange` and
/// point-hit-testing) are a follow-on: absent, selection/caret/line
/// reporting all still work (`accesskit_consumer` degrades those two
/// attributes to empty, nothing panics).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AxTextRun {
    /// Optional stable producer key for an inline semantic activation. The same
    /// published text-run owner routes Click to AxActionTarget::InlineText.
    /// A key advertises nothing unless the widget also binds that action.
    pub activation: Option<u64>,
    /// Optional semantic explanation for this run, independent of its value.
    /// The converter forwards it to the native text run's description. Producers
    /// with contextual explanations must include this metadata in their version
    /// fingerprint or use `version: None` so changes are published even when the
    /// displayed text and selectable-character packing stay unchanged.
    pub description: Option<String>,
    /// **The run's writing direction.** A run is ONE
    /// direction run of its line (resolved bidi level parity, neutrals
    /// included — an AX run is a painted run): accesskit measures
    /// `character_positions` from the run bounds' LEFT edge for
    /// [`AxTextDirection::LeftToRight`] and from its RIGHT edge for
    /// [`AxTextDirection::RightToLeft`], and a range inside one run is one
    /// interval, so a run must never mix directions.
    ///
    /// Crate-private (audit A36): the wire vocabulary stays off the app
    /// surface. An app sets it through the bridge's
    /// `AxTextRunDirection::with_layout_direction` (openapp-widget, from the
    /// one reading direction); the bridge reaches it through [`__private`].
    pub(crate) direction: AxTextDirection,
    /// `true` when this run CONTINUES the previous run's
    /// line (a direction change inside one line). The publish engine chains the
    /// two with `previous_on_line` / `next_on_line`, so the AT still reads ONE
    /// line; `false` starts a new line (the first run, and every run after a
    /// hard break).
    pub continues_line: bool,
    /// The line's text, UTF-8, INCLUDING the trailing `\n` on hard-break
    /// lines (the consumer's paragraph/global-index math reads the break
    /// out of the run's value; a run with no value panics in
    /// `to_global_utf16_index` — the translator therefore always sets it,
    /// even when empty).
    pub text: String,
    /// UTF-8 byte length of each selectable character (grapheme cluster)
    /// in `text`, in order. MUST sum to `text.len()`: this array is the
    /// indexing basis for every text position (`AxTextPosition::character`
    /// indexes it). A trailing hard line break is ONE character.
    ///
    /// A grapheme cluster longer than `u8::MAX` bytes (a Zalgo combining
    /// flood, a long ZWJ emoji sequence) is UNREPRESENTABLE as one `u8`
    /// and MUST be split by the producer into consecutive `<=255`-byte
    /// entries whose splits land on UTF-8 char boundaries (so the array
    /// still sums to the run byte length and every prefix sum is a valid
    /// slice point). `ax_text_run_to_accesskit` is the belt-and-braces
    /// floor: a run whose `character_lengths` fails that contract is
    /// re-packed per-UTF-8-scalar before it reaches the consumer.
    pub character_lengths: Vec<u8>,
    /// Word-boundary starts as CHARACTER indices into `character_lengths`
    /// (accesskit `word_starts`), sorted ascending. Each entry is the first
    /// character of a UAX-29 word segment; every character belongs to exactly
    /// one word (the end of a word is the start of the next). Empty when the
    /// producer emits no word segmentation (word-by-word AT navigation then
    /// degrades to character navigation — no panic). Because accesskit packs
    /// these as `u8`, starts past character index 255 are unrepresentable and
    /// omitted by the producer.
    pub word_starts: Vec<u8>,
    /// WIDGET-LOCAL logical-pixel rect `[x, y, w, h]` of this run's ink
    /// (compliance leg: "position of displayed text" — Section 508 502.3.1 /
    /// EN 301 549 clause 11.5.2.5). The publish engine composes it with the
    /// widget's window transform + scale into the run node's physical
    /// `bounds` (the `AXBoundsForRange` source — screen magnifiers' caret
    /// tracking, Voice Control overlays). `None` (e.g. an off-screen
    /// line whose geometry the producer chose not to compute) degrades
    /// exactly per the accesskit contract: selection/caret/line
    /// reporting keep working; bounds queries covering this run return
    /// empty.
    pub bounds: Option<[f32; 4]>,
    /// Per-character x offset from the run's LEADING edge, run-local
    /// logical px, same length as `character_lengths` → accesskit
    /// `character_positions`. Paired with [`Self::character_widths`];
    /// both present or both `None` (the consumer requires the pair for
    /// any bounds/hit-test query).
    pub character_positions: Option<Vec<f32>>,
    /// Per-character advance width, run-local logical px → accesskit
    /// `character_widths`. A trailing line break may carry width 0.
    pub character_widths: Option<Vec<f32>>,
    /// **The incremental re-attach gate.** An OPTIONAL
    /// producer-computed fingerprint that folds EVERYTHING affecting this run's
    /// emitted `accesskit` node — its `description` / `text` / `character_lengths` /
    /// `word_starts` and all three geometry legs (`bounds` /
    /// `character_positions` / `character_widths`). When `Some(v)`, the
    /// INCREMENTAL publisher ([`crate::AxTextContent`] → `attach_text_runs`)
    /// keeps this run's previously-emitted node — skipping the
    /// `ax_text_run_to_accesskit` rebuild — whenever `v` equals the version it
    /// emitted last publish for the SAME run id (the run's structure is
    /// preserved regardless, because the parent re-lists every child id). That
    /// is what stops an active-VoiceOver keystroke from re-attaching the whole
    /// document's text runs when only one paragraph changed (G76: the
    /// `attach_text_runs` + `ax_text_run_to_accesskit` book-scale cost).
    ///
    /// `None` — the default for producers that do not compute it (`TextField`,
    /// `RichTextArea`, `CodeArea`) — means "always rebuild", the pre-P4
    /// behavior, so a producer that does not opt in is byte-identical.
    ///
    /// # Producer contract
    ///
    /// The fold MUST include every input to the emitted node. A version that is
    /// stale-but-unequal costs only a spurious (correct) rebuild; a version that
    /// is equal across genuinely-different content ships a STALE node to the AT
    /// client. A producer whose run text can change WITHOUT a fold input moving
    /// (e.g. renderer-supplied alt text spliced into an object run) MUST emit
    /// `None` for that run.
    pub version: Option<u64>,
}

impl AxTextRun {
    /// A left-to-right run of `text` whose selectable characters have the
    /// given UTF-8 byte lengths; every optional property is absent.
    pub fn new(text: impl Into<String>, character_lengths: Vec<u8>) -> Self {
        AxTextRun {
            activation: None,
            description: None,
            direction: AxTextDirection::LeftToRight,
            continues_line: false,
            text: text.into(),
            character_lengths,
            word_starts: Vec::new(),
            bounds: None,
            character_positions: None,
            character_widths: None,
            version: None,
        }
    }

    /// The stable producer key of an inline semantic activation.
    pub fn with_activation(mut self, activation: impl Into<Option<u64>>) -> Self {
        self.activation = activation.into();
        self
    }

    /// The semantic explanation of this run (a `String`).
    pub fn with_description(mut self, description: impl Into<Option<String>>) -> Self {
        self.description = description.into();
        self
    }

    /// The writing direction of the run.
    pub(crate) fn with_direction(mut self, direction: AxTextDirection) -> Self {
        self.direction = direction;
        self
    }

    /// Whether this run continues the previous run's line.
    pub fn with_continues_line(mut self, continues_line: bool) -> Self {
        self.continues_line = continues_line;
        self
    }

    /// The word-boundary starts, as character indices.
    pub fn with_word_starts(mut self, word_starts: Vec<u8>) -> Self {
        self.word_starts = word_starts;
        self
    }

    /// The widget-local `[x, y, w, h]` ink rect.
    pub fn with_bounds(mut self, bounds: impl Into<Option<[f32; 4]>>) -> Self {
        self.bounds = bounds.into();
        self
    }

    /// The per-character x offsets from the leading edge.
    pub fn with_character_positions(
        mut self,
        character_positions: impl Into<Option<Vec<f32>>>,
    ) -> Self {
        self.character_positions = character_positions.into();
        self
    }

    /// The per-character advance widths.
    pub fn with_character_widths(mut self, character_widths: impl Into<Option<Vec<f32>>>) -> Self {
        self.character_widths = character_widths.into();
        self
    }

    /// The incremental re-attach fingerprint; `None` always rebuilds.
    pub fn with_version(mut self, version: impl Into<Option<u64>>) -> Self {
        self.version = version.into();
        self
    }
}

/// The writing direction of one [`AxTextRun`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxTextDirection {
    /// Characters advance to the right; positions run from the left edge.
    #[default]
    LeftToRight,
    /// Characters advance to the left; positions run from the right edge.
    RightToLeft,
}

impl AxTextDirection {
    /// `true` for [`AxTextDirection::RightToLeft`] (matched here, at home: the
    /// enum is growable).
    pub fn is_right_to_left(self) -> bool {
        match self {
            AxTextDirection::LeftToRight => false,
            AxTextDirection::RightToLeft => true,
        }
    }
}

/// A caret endpoint inside an [`AxTextContent`]: `run` indexes
/// [`AxTextContent::runs`], `character` indexes that run's
/// `character_lengths` (`0..=len` — `len` means end-of-run). The publish
/// engine resolves this to an `accesskit::TextPosition` referencing the
/// run's synthetic NodeId (positions must reference `Role::TextRun`
/// nodes, never the parent input node).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct AxTextPosition {
    /// Index into [`AxTextContent::runs`].
    pub run: usize,
    /// Character index within the run (`0..=character_lengths.len()`).
    pub character: usize,
}

impl AxTextPosition {
    /// The position `character` inside run `run`.
    pub const fn new(run: usize, character: usize) -> Self {
        AxTextPosition { run, character }
    }
}

/// Browse-mode text semantics for an editable text surface: the per-line
/// runs plus the live selection (anchor, focus). A collapsed selection
/// (`anchor == focus`) is the caret. Delivered via the
/// `Widget::accessibility_text` hook (a SEPARATE carrier from
/// [`AccessibilityNode`], which deliberately has no `Default`; an additive
/// hook breaks nothing).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AxTextContent {
    /// One run per visual line, in document order.
    pub runs: Vec<AxTextRun>,
    /// `(anchor, focus)` — `focus` is the caret / moving end. `None` when
    /// the surface is unfocused (no caret to report).
    pub selection: Option<(AxTextPosition, AxTextPosition)>,
}

impl AxTextContent {
    /// The given runs, with no selection.
    pub fn new(runs: Vec<AxTextRun>) -> Self {
        AxTextContent {
            runs,
            selection: None,
        }
    }

    /// The `(anchor, focus)` selection; `None` when unfocused.
    pub fn with_selection(
        mut self,
        selection: impl Into<Option<(AxTextPosition, AxTextPosition)>>,
    ) -> Self {
        self.selection = selection.into();
        self
    }
}

/// A semantic heading over existing runs in a widget's current text stream.
/// The publisher wraps those same TextRun IDs; it never duplicates their text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AxTextHeading {
    /// Stable producer key within this widget's heading namespace.
    pub key: u64,
    /// Semantic depth, one through six. Invalid metadata falls back to plain text.
    pub level: usize,
    /// Nonempty half-open run-index range in the supplied [`AxTextContent`].
    /// Ranges must be disjoint and in bounds; run/character indices stay intact.
    pub runs: std::ops::Range<usize>,
}

impl AxTextHeading {
    /// A heading of `level` over the half-open run range `runs`.
    pub fn new(key: u64, level: usize, runs: std::ops::Range<usize>) -> Self {
        AxTextHeading { key, level, runs }
    }
}

/// One additional editable text source, shared by every visual occurrence.
/// Its stable source key joins canonical text, selection, headings and optional local geometry
/// across repeated visual copies.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AxTextSurface {
    /// Stable source identity within the owning widget; never a page index.
    pub key: u64,
    /// This source's canonical semantic descriptor and text value.
    pub node: AccessibilityNode,
    /// Widget-local [x, y, width, height], in the same origin as its text runs.
    /// None retains logical text and actions while clearing all text geometry.
    pub rect: Option<[f32; 4]>,
    /// The same source's canonical runs and native selection.
    pub content: AxTextContent,
    /// Semantic wrappers over this source's existing runs.
    pub headings: Vec<AxTextHeading>,
}

impl AxTextSurface {
    /// The source `key` with its descriptor and content, no geometry and no
    /// headings.
    pub fn new(key: u64, node: AccessibilityNode, content: AxTextContent) -> Self {
        AxTextSurface {
            key,
            node,
            rect: None,
            content,
            headings: Vec::new(),
        }
    }

    /// The widget-local `[x, y, width, height]`; `None` clears the text geometry.
    pub fn with_rect(mut self, rect: impl Into<Option<[f32; 4]>>) -> Self {
        self.rect = rect.into();
        self
    }

    /// The semantic headings over this source's runs.
    pub fn with_headings(mut self, headings: Vec<AxTextHeading>) -> Self {
        self.headings = headings;
        self
    }
}

/// The focused text source under a widget's explicit semantic container.
/// Focus can identify the existing primary source or one additional stable source key without
/// promoting a visual page copy to a new editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxTextSurfaceTarget {
    /// The existing accessibility_text() source.
    Primary,
    /// One distinct additional source, addressed by its stable key.
    Source(u64),
}

/// Additional editable sources under an explicit Group container.
/// Primary semantics, content and headings still come from the existing hooks.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AxTextSurfaces {
    /// An explicit Group descriptor with no aggregate text value.
    pub container: AccessibilityNode,
    /// A nonempty collection of distinct source keys; zero is valid.
    pub additional: Vec<AxTextSurface>,
    /// Projected only while the owning real widget has GUI focus.
    /// None focuses the container; a missing source key never aliases another.
    pub focus: Option<AxTextSurfaceTarget>,
}

impl AxTextSurfaces {
    /// The additional sources under `container`, with the container focused.
    pub fn new(container: AccessibilityNode, additional: Vec<AxTextSurface>) -> Self {
        AxTextSurfaces {
            container,
            additional,
            focus: None,
        }
    }

    /// The focused source; `None` focuses the container.
    pub fn with_focus(mut self, focus: impl Into<Option<AxTextSurfaceTarget>>) -> Self {
        self.focus = focus.into();
        self
    }
}

/// One MATERIALIZED accessibility item inside an [`AxItemCollection`] — a
/// single visible row / cell / option of a collection widget (list, table,
/// tree, virtual list) published as a synthetic `accesskit::Node` child of the
/// container.
///
/// The publish engine mints a STABLE `accesskit::NodeId` per `(owning widget,
/// key)` and parents this item's translated node under the widget's own node.
/// It STAMPS raw AccessKit `position_in_set = position` and `size_of_set =
/// AxItemCollection::total` onto the node (accesskit `PositionInSet` /
/// `SizeOfSet`), so an AT announces "N of M" even when only a virtualized
/// window is materialized.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AxItem {
    /// STABLE per-item identity — NOT the slot / window index. The publish
    /// engine maps `(owning widget, key)` to a persistent NodeId, so an item
    /// that survives a scroll or a sibling's removal keeps its NodeId (AT
    /// cursor / selection state survives); a positional `base + i` scheme would
    /// re-key every survivor when the window shifts (the toast lesson). The
    /// producer chooses a domain-stable key (a model element id, a row's stable
    /// hash) — reused verbatim in the INBOUND [`AxItemAction`] routing.
    pub key: u64,
    /// ABSOLUTE 0-based index of this item in the FULL model (not the
    /// materialized window). Drives the raw AccessKit `position_in_set = position`
    /// so a virtualized row 200 announces "201 of `total`", not "1 of 10".
    pub position: usize,
    /// The item's own accessibility payload (role + name + value + state),
    /// translated via `ax_node_to_accesskit`. A transiently-built row widget
    /// can hand back its own `Widget::accessibility()` node here, so item names
    /// come for free (opt-out doctrine). The item's role drives inbound
    /// `Action::Click` declaration.
    pub node: AccessibilityNode,
    /// WIDGET-LOCAL logical-pixel rect `[x, y, w, h]` of this item's on-screen
    /// band, relative to the OWNING CONTAINER's own box — the EXACT convention
    /// [`AxTextRun::bounds`] uses. The publish engine composes it with the
    /// container's window transform + scale into the item node's physical
    /// `bounds` (see `openapp_widget::accessibility_publish::attach_items`).
    ///
    /// `None` degrades to a FRAMELESS node. The accesskit contract permits it
    /// — nothing panics and the node stays enumerable — but macOS reports
    /// `NSRect::ZERO` for a boundless node (`accesskit_macos`'s
    /// `accessibilityFrame` is `node.bounding_box().map_or(ZERO, ..)`), and a
    /// zero-frame element is SKIPPED by the accessibility-cursor arrows,
    /// unclickable by Voice Control and untrackable by the zoom/magnifier. So
    /// every REAL collection supplies it; `None` is for a producer with
    /// genuinely no geometry (an item outside the materialized paint window).
    pub rect: Option<[f32; 4]>,
}

impl AxItem {
    /// The item `key` at absolute model `position`, with no rect.
    pub fn new(key: u64, position: usize, node: AccessibilityNode) -> Self {
        AxItem {
            key,
            position,
            node,
            rect: None,
        }
    }

    /// The widget-local `[x, y, w, h]` band; `None` publishes a frameless node.
    pub fn with_rect(mut self, rect: impl Into<Option<[f32; 4]>>) -> Self {
        self.rect = rect.into();
        self
    }
}

/// The per-widget SYNTHETIC-ITEM payload returned by
/// `Widget::accessibility_items` — the MATERIALIZED (visible) accessibility
/// items of a collection widget plus the honest FULL model size.
///
/// A SEPARATE hook from [`AccessibilityNode`] / [`AxTextContent`] for the same
/// append-only reason (that struct deliberately has no `Default`):
/// a collection widget publishes ONE container node via `Widget::accessibility`
/// and its visible rows here. The publish engine expands [`Self::items`] into
/// stable synthetic child nodes (one per materialized item) parented under the
/// container in item order, stamps each item's `position_in_set` /
/// `size_of_set`, and ALSO stamps `size_of_set = total` on the container node —
/// so an AT reports the true collection cardinality while only a virtualized
/// window exists as nodes.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AxItemCollection {
    /// The honest FULL model size (all items, not just the materialized
    /// window). Stamped as `size_of_set` on the container node AND on every
    /// item node, so an AT announces "row 201 of `total`" even for a
    /// virtualized list that materializes ten rows.
    pub total: usize,
    /// The materialized / visible items, in reading order. A virtualized
    /// collection lists only its on-screen window here; the publish engine
    /// evicts the NodeIds of items whose `key` disappears from this list
    /// (scroll-out / removal) via the container's re-published children list —
    /// the accesskit-0.37 removal signal.
    pub items: Vec<AxItem>,
    /// The [`AxItem::key`] of the item that holds the owning widget's keyboard
    /// position — a `Text`'s focused link run. Projected as the tree's focus
    /// ONLY while the owning widget has GUI focus (else the widget's own node
    /// or nothing is focused, as before); a key not among [`Self::items`]
    /// falls back to the widget's node. `None` keeps the focus on the
    /// container — every collection whose position is a selection, not a
    /// focus of its own.
    pub focus: Option<u64>,
}

impl AxItemCollection {
    /// `items` out of a collection of `total`.
    pub fn new(total: usize, items: Vec<AxItem>) -> Self {
        AxItemCollection {
            total,
            items,
            focus: None,
        }
    }
    /// This collection with [`Self::focus`] set: the key of the item that
    /// holds the owning widget's keyboard position, or `None`.
    #[must_use]
    pub fn with_focus(mut self, focus: Option<u64>) -> Self {
        self.focus = focus;
        self
    }
}

/// A two-level SYNTHETIC GRID subtree a widget publishes for a 2D grid / table
/// region (phase7.7 GR5 — the DocTable AX story): an [`AxRole::Grid`] container
/// node over one [`AxGridRow`] per row (row-major / document order), each row
/// parenting its cells as an [`AxItemCollection`] of [`AxRole::Cell`] item
/// nodes.
///
/// The `AxItemCollection`-per-item flat hook (`Widget::accessibility_items`)
/// cannot express the Grid → Row → Cell nesting a table needs (its items are
/// direct children of the ONE container node). This carrier is the SEPARATE
/// hook (`Widget::accessibility_grids`) for a widget that must publish a nested
/// grid subtree — a doc host with one or more embedded tables. The publish
/// engine mints STABLE `accesskit::NodeId`s per `(owning widget, key)` for the
/// grid, each row, and each cell, wires the parent → child edges, and preserves
/// each node's own `AxState` semantics through translation (`position_in_set` /
/// `size_of_set` / `row_index` / `col_index`) — unlike the flat item path it does NOT
/// overwrite the set-membership fields, because a grid's per-level cardinalities
/// (row_count on the container + rows, col_count on the cells) are already
/// stamped by the producer.
///
/// Invents no new AX field — it composes the grid vocabulary
/// (`AxRole::Grid` / `Row` / `Cell`) with the existing per-item stamping.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AxGrid {
    /// The container node — `role = AxRole::Grid`. Its `state.size_of_set`
    /// carries the row count (a grid is a set of rows).
    pub grid: AccessibilityNode,
    /// One entry per grid row, in row-major (document) order.
    pub rows: Vec<AxGridRow>,
}

impl AxGrid {
    /// The grid container node over `rows`.
    pub fn new(grid: AccessibilityNode, rows: Vec<AxGridRow>) -> Self {
        AxGrid { grid, rows }
    }
}

/// One row of an [`AxGrid`] — an [`AxRole::Row`] node parenting its cells
/// (phase7.7 GR5). The publish engine parents the row node under the grid
/// container and each cell node under the row.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AxGridRow {
    /// Producer-owned stable row identity: the row keeps its
    /// published node for as long as its key lives — through a scroll that
    /// moves it to another visible place.
    pub key: u64,
    /// The row container node — `role = AxRole::Row`, `state.position_in_set =
    /// row + 1`, `state.size_of_set = row_count`.
    pub row: AccessibilityNode,
    /// The row's cells as an [`AxItemCollection`]: `total = col_count`, one
    /// [`AxItem`] per column whose `node.role = AxRole::Cell` carries
    /// `row_index` / `col_index` + the `position_in_set` / `size_of_set` column
    /// stamps. The `AxItem::key` is the producer-owned stable cell identity;
    /// it is independent of the cell's current row and column positions.
    pub cells: AxItemCollection,
}

impl AxGridRow {
    /// The row `key` with its node and cells.
    pub fn new(key: u64, row: AccessibilityNode, cells: AxItemCollection) -> Self {
        AxGridRow { key, row, cells }
    }
}

/// Is `lens` a valid accesskit `character_lengths` packing of `text`? It must
/// sum EXACTLY to `text.len()` and every prefix sum must land on a UTF-8 char
/// boundary (each entry is inherently `<= 255`, being a `u8`). accesskit's text
/// engine slices `value` at these prefix sums, so a non-boundary cut panics the
/// consumer in-process the moment the macOS adapter answers a text-range query.
fn is_valid_packing(text: &str, lens: &[u8]) -> bool {
    let mut sum = 0usize;
    for &l in lens {
        sum += l as usize;
        if sum > text.len() || !text.is_char_boundary(sum) {
            return false;
        }
    }
    sum == text.len()
}

/// The `character_lengths` actually handed to accesskit for `run`: the
/// producer's own packing when it is a valid packing of `run.text`, else a
/// per-UTF-8-scalar re-packing (each scalar is `1..=4` bytes — `<= 255` — and
/// ends on a char boundary, so it always satisfies the contract).
///
/// The producer (e.g. `CodeArea::accessibility_text`) packs grapheme clusters,
/// splitting any `>255`-byte cluster; this is the defensive floor so a
/// malformed run — a bug in this or a future producer — degrades to
/// per-character navigation instead of crashing the consumer in-process.
fn sanitized_character_lengths(run: &AxTextRun) -> Vec<u8> {
    if is_valid_packing(&run.text, &run.character_lengths) {
        return run.character_lengths.clone();
    }
    let text = run.text.as_str();
    let mut lens = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, _)) = chars.next() {
        let end = chars.peek().map(|&(i, _)| i).unwrap_or(text.len());
        lens.push((end - start) as u8);
    }
    lens
}

/// Convert one [`AxTextRun`] into its synthetic `accesskit::Node`.
///
/// `Role::TextRun` + `value` + `character_lengths` + the run's
/// `text_direction` (without a direction the consumer's
/// bounds / hit-test paths silently no-op, and a right-to-left run's positions
/// are measured from its right edge). The caller (publish engine) owns NodeId
/// minting, parenting and the `previous_on_line` / `next_on_line` chain.
pub(crate) fn ax_text_run_to_accesskit(run: &AxTextRun) -> accesskit::Node {
    let mut node = accesskit::Node::new(accesskit::Role::TextRun);
    node.set_value(run.text.as_str());
    if let Some(description) = &run.description {
        node.set_description(description.as_str());
    }
    node.set_character_lengths(sanitized_character_lengths(run));
    if !run.word_starts.is_empty() {
        node.set_word_starts(run.word_starts.clone());
    }
    node.set_text_direction(match run.direction {
        AxTextDirection::LeftToRight => accesskit::TextDirection::LeftToRight,
        AxTextDirection::RightToLeft => accesskit::TextDirection::RightToLeft,
    });
    // Geometry legs (positions/widths are run-local; the caller scales
    // them into the same physical-px units as the run `bounds` it
    // attaches — accesskit measures positions within the bounds rect).
    node
}

/// Convert an [`AccessibilityNode`] into an `accesskit::Node`.
///
/// Maps:
///
/// - `role` → `accesskit::Role` via `ax_role_to_accesskit`.
/// - `name` (if `Some`) → `Node::set_label`.
/// - `value` (if `Some`) → `Node::set_value`.
/// - `state.placeholder` (if `Some`) → `Node::set_placeholder` — the ghost-text
///   HINT, exposed through the dedicated accesskit Placeholder property rather
///   than `label` (a11y-airtight NS-tier: a placeholder is not the name).
/// - For `Tab`, `ListBoxOption` and `TreeItem`, `state.selected` →
///   `Node::set_selected(bool)`, including false. Other roles publish this
///   property only when selected is true.
/// - `state.disabled == true` → `Node::set_disabled` (flag, no arg).
/// - `state.expanded == Some(b)` → `Node::set_expanded(b)` (bool-property).
/// - `state.is_modal == true` → `Node::set_modal` (flag, no arg) for a
///   modal dialog; AT clients confine focus
///   traversal to the modal subtree.
/// - `state.live_region == Some(level)` → `Node::set_live(level)` per
///   the [`AxLiveRegion` → `accesskit::Live`] mapping. A Toast
///   announces via `AxRole::Alert` + `AxLiveRegion::Polite`.
/// - `state.checked == Some(t)` → `Node::set_toggled(t)` on every role
///   (see below).
/// - `state.numeric == Some(n)` → `set_numeric_value` / `set_min_numeric_value`
///   / `set_max_numeric_value` / `set_numeric_value_step` for each present
///   sub-field. Additive to (not a replacement for) the
///   string `value`.
///
/// # Focus handling — at the `TreeUpdate` level, not the `Node` level
///
/// `state.focused` is **NOT** mapped onto the `accesskit::Node`. Per
/// the accesskit-0.23 model (`accesskit-0.23/src/lib.rs:2803` —
/// `TreeUpdate.focus: NodeId`), focus is a tree-wide property
/// carried by [`accesskit::TreeUpdate`], not a per-node flag. The
/// publish-step body
/// (`openapp_widget::accessibility_publish::publish_ax_incremental_with_lookup`)
/// reads `state.focused` indirectly through the per-window
/// `WindowAxState::focus_changed_this_frame` flag + the focused
/// `WidgetId` from the runtime's `FocusManager`. This function focuses
/// on per-node attributes only.
///
/// # Checked → `Toggled`, one carry
///
/// `state.checked` is the ONE "is this on" carry ([`AxToggle`]). Every
/// `Some(t)` is emitted as `accesskit::Toggled` via `set_toggled` — on every
/// role (Checkbox, Switch, a ToggleButton's Button, a RadioButton option, a
/// pressed Chip's Button, a checkable MenuItem); every `None` emits nothing,
/// so a plain Button or Heading is never announced as a toggle. `Mixed` is
/// only ever what the producer says it is — `None` no longer doubles as
/// "indeterminate".
///
/// This is the `set_toggled` mapping the prior doc deferred ("reserved for
/// the future `Toggled` mapping … requires role-aware context"); it now
/// ships so VoiceOver announces toggleable controls with their state
/// instead of state-blind.
///
/// # Why a function and not `From<AccessibilityNode> for accesskit::Node`
///
/// A `From<AccessibilityNode> for accesskit::Node` impl would also
/// work. The function form
/// is preferred because:
///
/// 1. The translator is non-trivial (10+ getter calls + tri-state
///    state mapping); a `From` impl would hide that surface from rustdoc.
/// 2. A free function is searchable + linkable in rustdoc; an `impl
///    From` is not.
/// 3. The proptest over the translator names the function explicitly; the
///    name is the test surface.
///
/// The `From` impl can ship later as a thin wrapper if downstream code
/// wants the `.into()` ergonomics; the function is the canonical entry.
pub(crate) fn ax_node_to_accesskit(node: &AccessibilityNode) -> accesskit::Node {
    // NAMED-GENERIC PROMOTION (live-VoiceOver finding #3): a Generic node
    // carrying a name is a REAL group (a section card, an avatar, the toast
    // overlay container) and must survive accesskit_consumer's common_filter,
    // which unconditionally hoists Role::GenericContainer out of the platform
    // tree. Promote it to Role::Group (AXGroup on macOS, navigable, name
    // announced). An ANONYMOUS Generic stays GenericContainer and keeps being
    // hoisted — that filtering is what erases layout-wrapper noise for AT.
    let role = if node.role == AxRole::Generic && node.name.is_some() {
        accesskit::Role::Group
    } else {
        ax_role_to_accesskit(node.role)
    };
    let mut ak = accesskit::Node::new(role);
    if let Some(name) = node.name.as_deref() {
        ak.set_label(name);
    }
    if let Some(value) = node.value.as_deref() {
        ak.set_value(value);
    }
    // a11y-airtight NS-tier — the placeholder is a HINT, exposed through the
    // dedicated accesskit Placeholder property, NEVER folded into `label`
    // (accesskit `0.24.1/src/lib.rs:1944`: "exposed through this property
    // rather than [`label`]"). Guarded like name/value: `None` emits NOTHING
    // (the property is ABSENT, not present-but-empty). AP#18: removing this
    // block re-REDs the placeholder omission witnesses + the widget
    // placeholder-not-name regressions.
    if let Some(orientation) = node.state.orientation {
        ak.set_orientation(match orientation {
            AxOrientation::Horizontal => accesskit::Orientation::Horizontal,
            AxOrientation::Vertical => accesskit::Orientation::Vertical,
        });
    }
    if let Some(placeholder) = node.state.placeholder.as_deref() {
        ak.set_placeholder(placeholder);
    }
    // Tabs, listbox options and tree items remain selectable while unselected.
    // AccessKit Windows requires Selected to be present for SelectionItem;
    // omission would hide the false verdict and the first selection action.
    // Generic ListItem can also represent nonselectable breadcrumb content,
    // so it and other unselected roles retain default omission.
    if node.state.selected
        || matches!(
            node.role,
            AxRole::Tab | AxRole::ListBoxOption | AxRole::TreeItem
        )
        // TreeGrid rows carry a hierarchy level. Ordinary grid rows remain
        // structural; their cells own selection, as before.
        || (node.role == AxRole::Row && node.state.level.is_some())
    {
        ak.set_selected(node.state.selected);
    }
    if node.state.disabled {
        ak.set_disabled();
    }
    if node.state.read_only {
        ak.set_read_only();
    }
    if node.state.invalid {
        ak.set_invalid(accesskit::Invalid::True);
    }
    if node.state.required {
        ak.set_required();
    }
    if let Some(expanded) = node.state.expanded {
        ak.set_expanded(expanded);
    }
    if node.state.is_modal {
        ak.set_modal();
    }
    if let Some(live) = node.state.live_region {
        let mapped = match live {
            AxLiveRegion::Off => accesskit::Live::Off,
            AxLiveRegion::Polite => accesskit::Live::Polite,
            AxLiveRegion::Assertive => accesskit::Live::Assertive,
        };
        ak.set_live(mapped);
    }
    // Heat 1 / U6-2 — the one "is this on" carry: every `Some` reaches
    // `toggled`, on every role (a radio option's chosen verdict included);
    // `None` (not checkable) emits nothing.
    if let Some(toggle) = node.state.checked {
        ak.set_toggled(match toggle {
            AxToggle::Off => accesskit::Toggled::False,
            AxToggle::On => accesskit::Toggled::True,
            AxToggle::Mixed => accesskit::Toggled::Mixed,
        });
    }
    // P4.9.3 / ax-num-5 — additive numeric range for Slider / SpinButton.
    // Each present sub-field maps onto the corresponding accesskit setter
    // (the string `value` above coexists for the spoken readout). AP#18:
    // removing this block re-REDs B1/B3.
    if let Some(n) = node.state.numeric {
        if let Some(v) = n.value {
            ak.set_numeric_value(v);
        }
        if let Some(min) = n.min {
            ak.set_min_numeric_value(min);
        }
        if let Some(max) = n.max {
            ak.set_max_numeric_value(max);
        }
        if let Some(step) = n.step {
            ak.set_numeric_value_step(step);
        }
    }
    // Set-membership / hierarchy properties (accesskit PositionInSet /
    // SizeOfSet / Level). Public ordinals are one-based; AccessKit indices are
    // zero-based. Invalid public zero emits no ordinal; cardinality is unchanged.
    // Each valid present sub-field maps onto its usize setter so
    // an AT announces "N of M" (list/radio/tab items) and tree/heading depth.
    // The synthetic per-item publish path derives + re-stamps
    // position_in_set/size_of_set on materialized collection items, but a
    // widget publishing a set member directly may carry them here too. AP#18:
    // removing this block re-REDs the set-membership translation witnesses.
    if let Some(pos) = node.state.position_in_set.and_then(|v| v.checked_sub(1)) {
        ak.set_position_in_set(pos);
    }
    if let Some(size) = node.state.size_of_set {
        ak.set_size_of_set(size);
    }
    if let Some(level) = node.state.level.and_then(|v| v.checked_sub(1)) {
        ak.set_level(level);
    }
    // Grid-cell address (accesskit RowIndex / ColumnIndex) — phase7.7 GR3-e.
    // A synthetic grid Cell / ColumnHeader item node carries its (row, col)
    // model address so an AT resolves the exact cell coordinate even when only
    // a virtualized window is materialized. Same additive `if let Some` pattern
    // as position_in_set / level above (a non-grid node's None short-circuits,
    // leaving the property cleared). AP#18: removing either arm re-REDs
    // behav_gr3_grid_cell_index_translation.rs.
    if let Some(row) = node.state.row_index {
        ak.set_row_index(row);
    }
    if let Some(col) = node.state.col_index {
        ak.set_column_index(col);
    }
    if let Some(span) = node.state.row_span {
        ak.set_row_span(span);
    }
    if let Some(span) = node.state.col_span {
        ak.set_column_span(span);
    }
    ak
}

/// Does a node of `role` accept programmatic keyboard focus (accesskit
/// `Action::Focus`)? The interactive leaf roles do; static text
/// (`Heading` / `Paragraph`), decoration, separators, live-region alerts,
/// read-only progress, and pure CONTAINER roles (`Menu` / `TabList` /
/// `ListBox` / `Tree` / `RadioGroup` / `Toolbar` / `Navigation` / `Dialog`) do
/// not — focus lands on their *items*, published as their own focusable nodes.
///
/// A `#[non_exhaustive]`-safe explicit `match` (no wildcard) so a future
/// `AxRole` variant is a hard compile error here until it is classified —
/// the exhaustiveness anchor the action-surface witness relies on.
///
/// **SSOT for the interactive-vs-structural partition.** This is
/// the single closed set that `openapp_widget::a11y_audit` /
/// `debug_warn_unnamed_interactive` delegate to when deciding whether an unnamed
/// control is a defect: a node an AT can focus but not identify by name is the
/// unnamed-interactive-control hole. Previously that audit kept a hand-maintained
/// `matches!` wildcard that drifted from this set (omitting `SpinButton`,
/// `ColorWell`, `MultilineTextField`, `ListItem`, `ListBoxOption`, `TreeItem`,
/// `Cell`); delegating here makes drift impossible. `pub` for exactly that
/// cross-crate delegation.
pub fn role_is_focusable(role: AxRole) -> bool {
    match role {
        AxRole::Button
        | AxRole::Checkbox
        | AxRole::RadioButton
        | AxRole::TextField
        | AxRole::Slider
        | AxRole::Switch
        | AxRole::MenuItem
        | AxRole::ListItem
        | AxRole::Tab
        | AxRole::SpinButton
        | AxRole::ComboBox
        | AxRole::ListBoxOption
        | AxRole::TreeItem
        | AxRole::ColorWell
        | AxRole::MultilineTextField
        // phase7.7 GR3-e — a grid Cell / ColumnHeader is an ITEM node: AX focus
        // lands on it (the cell is focused on `begin_edit`), so it is focusable.
        | AxRole::Cell
        | AxRole::ColumnHeader
        // w3-19 — the operable divider takes keyboard focus.
        | AxRole::Splitter
        // U6-7 — a selectable label takes focus (its selection is operable).
        | AxRole::Label
        // launch-widgets — a search field edits like a text field; a link is
        // pressed like a button.
        | AxRole::SearchField
        | AxRole::Link => true,
        AxRole::Dialog
        | AxRole::AlertDialog
        | AxRole::Menu
        | AxRole::Heading
        | AxRole::Paragraph
        | AxRole::Generic
        | AxRole::Group
        | AxRole::Decorative
        | AxRole::Separator
        | AxRole::TabList
        | AxRole::Toolbar
        | AxRole::Navigation
        | AxRole::ListBox
        | AxRole::Tree
        | AxRole::TreeGrid
        | AxRole::Alert
        | AxRole::RadioGroup
        // phase7.7 GR3-e — Grid / Row are CONTAINER roles: focus lands on their
        // cells (published as their own focusable item nodes), not the container.
        | AxRole::Grid
        | AxRole::Row
        // Static informative imagery — perceivable, never focus-bearing.
        | AxRole::Image
        | AxRole::ProgressIndicator => false,
    }
}

/// Whether a content-derived name on a node of `role` yields to a
/// `labelled_by` relation. Text-bearing roles keep their content: a
/// paragraph, heading or static-text node labelled by another node still
/// carries its own text, which is what it presents.
fn content_name_yields(role: accesskit::Role) -> bool {
    !matches!(
        role,
        accesskit::Role::Label | accesskit::Role::Paragraph | accesskit::Role::Heading
    )
}

/// Workspace-only plumbing — **OUTSIDE semver**.
///
/// The `AccessibilityNode` / `AxTextRun` → `accesskit::Node` translators the
/// publish engine in openapp-widget runs. The umbrella never re-exports
/// `__private` (pinned by
/// `tests/misc_13/conf_foreign_crates_off_the_umbrella.rs`); the shape may
/// change in any release.
#[doc(hidden)]
pub mod __private {
    /// Translate one node (see the "Translator" section of the crate docs).
    pub fn ax_node_to_accesskit(node: &super::AccessibilityNode) -> accesskit::Node {
        super::ax_node_to_accesskit(node)
    }
    /// Associate a translated node with the node that labels it (the
    /// `labelled_by` relation, the web's `aria-labelledby`), with the ARIA
    /// name precedence: `aria-labelledby` > `aria-label` > content. A name a
    /// control derived from its own content (`name_declared == false`)
    /// yields to the label node, so the direct label is dropped and the
    /// consumer names the node from the relation; a name the app declared
    /// (the `aria-label` analogue) stays beside the relation and wins. A
    /// text-bearing node (static text, paragraph, heading) keeps its content
    /// name: there the content is the information, not a label for it.
    pub fn attach_labelled_by(
        node: &mut accesskit::Node,
        label: accesskit::NodeId,
        name_declared: bool,
    ) {
        if !name_declared && super::content_name_yields(node.role()) {
            node.clear_label();
        }
        node.push_labelled_by(label);
    }
    /// Whether a node of `role` whose name came from its own content yields
    /// that name to a `labelled_by` relation (the same rule
    /// [`attach_labelled_by`] applies): controls do, text-bearing nodes do
    /// not.
    pub fn content_name_yields_to_relation(role: super::AxRole) -> bool {
        super::content_name_yields(super::ax_role_to_accesskit(role))
    }
    /// Translate one text run into its synthetic `Role::TextRun` node.
    pub fn ax_text_run_to_accesskit(run: &super::AxTextRun) -> accesskit::Node {
        super::ax_text_run_to_accesskit(run)
    }
    /// The run with its wire direction set — the a11y bridge's conversion
    /// target (audit A36: an app sets it from `LayoutDirection` through the
    /// bridge, openapp-widget's `AxTextRunDirection`).
    pub fn with_run_direction(
        run: super::AxTextRun,
        direction: super::AxTextDirection,
    ) -> super::AxTextRun {
        run.with_direction(direction)
    }
    /// The run's wire direction (the publish engine chains lines by it).
    pub fn run_direction(run: &super::AxTextRun) -> super::AxTextDirection {
        run.direction
    }
}

/// Finalize a translated readout for an accesskit `value` slot.
///
/// The widget bundle resolves with Fluent's `use_isolating(true)`, wrapping
/// every interpolated placeable (the counts / positions here) in FSI (U+2068)
/// … PDI (U+2069) BiDi isolates. Those control characters are correct for a
/// VISUAL layout context, but an accesskit `value` is a SEMANTIC string an AT
/// engine speaks — the isolates are display-layer noise there (and the exact
/// readout is what the AT verbalizes), so they are stripped. Other characters
/// pass through verbatim, so the localized template words are preserved.
///
/// Shared by scene and widget AX-string producers.
pub fn ax_readout(cow: std::borrow::Cow<'static, str>) -> String {
    if cow.contains(['\u{2068}', '\u{2069}', '\u{2066}', '\u{2067}']) {
        cow.chars()
            .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}' | '\u{2066}' | '\u{2067}'))
            .collect()
    } else {
        cow.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ax_node_to_accesskit_button_has_label_and_role() {
        let node = AccessibilityNode {
            role: AxRole::Button,
            name: Some("Increment".to_string()),
            value: None,
            state: AxState::default(),
        };
        let ak = ax_node_to_accesskit(&node);
        assert_eq!(ak.role(), accesskit::Role::Button);
        assert_eq!(ak.label(), Some("Increment"));
        assert_eq!(ak.value(), None);
    }

    #[test]
    fn ax_node_to_accesskit_textfield_has_value() {
        let node = AccessibilityNode {
            role: AxRole::TextField,
            name: Some("Search".to_string()),
            value: Some("hello".to_string()),
            state: AxState::default(),
        };
        let ak = ax_node_to_accesskit(&node);
        assert_eq!(ak.role(), accesskit::Role::TextInput);
        assert_eq!(ak.label(), Some("Search"));
        assert_eq!(ak.value(), Some("hello"));
    }

    #[test]
    fn ax_node_to_accesskit_selected_flag_propagates() {
        let state = AxState {
            selected: true,
            ..AxState::default()
        };
        let node = AccessibilityNode {
            role: AxRole::ListItem,
            name: Some("Item 1".to_string()),
            value: None,
            state,
        };
        let ak = ax_node_to_accesskit(&node);
        assert_eq!(ak.is_selected(), Some(true));
    }

    #[test]
    fn ax_node_to_accesskit_disabled_flag_propagates() {
        let state = AxState {
            disabled: true,
            ..AxState::default()
        };
        let node = AccessibilityNode {
            role: AxRole::Button,
            name: Some("Submit".to_string()),
            value: None,
            state,
        };
        let ak = ax_node_to_accesskit(&node);
        assert!(ak.is_disabled());
    }

    /// **The net-new `AxRole::RadioButton`
    /// maps to `accesskit::Role::RadioButton`.** Revert-replay arm:
    /// reverting the `AxRole::RadioButton => accesskit::Role::RadioButton`
    /// match arm in [`ax_role_to_accesskit`] drives this test RED (the build
    /// also fails the `#[non_exhaustive]` exhaustive `match` without the
    /// arm). This is the a11y-mapping half of the RadioGroup acceptance gate.
    #[test]
    fn ax_role_radio_button_maps_to_radio_button() {
        let node = AccessibilityNode {
            role: AxRole::RadioButton,
            name: Some("Medium".to_string()),
            value: None,
            state: AxState {
                selected: true,
                ..AxState::default()
            },
        };
        let ak = ax_node_to_accesskit(&node);
        assert_eq!(
            ak.role(),
            accesskit::Role::RadioButton,
            "P4.6.3 AC#6 — AxRole::RadioButton must map to \
             accesskit::Role::RadioButton (the net-new D5 role + mapping arm)"
        );
        assert_eq!(ak.label(), Some("Medium"));
        // The selected option publishes selected=true through the existing
        // selected-flag mapping.
        assert_eq!(ak.is_selected(), Some(true));
    }

    #[test]
    fn ax_role_decorative_maps_to_unknown() {
        let node = AccessibilityNode {
            role: AxRole::Decorative,
            name: None,
            value: None,
            state: AxState::default(),
        };
        let ak = ax_node_to_accesskit(&node);
        assert_eq!(ak.role(), accesskit::Role::Unknown);
    }
}

#[cfg(test)]
mod orientation_tests {
    use super::*;
    #[test]
    fn oriented_controls_publish_direction_and_neutral_controls_omit_it() {
        let mut node = AccessibilityNode::new(AxRole::Splitter);
        assert_eq!(ax_node_to_accesskit(&node).orientation(), None);
        node.state.orientation = Some(AxOrientation::Vertical);
        assert_eq!(
            ax_node_to_accesskit(&node).orientation(),
            Some(accesskit::Orientation::Vertical)
        );
        node.state.orientation = Some(AxOrientation::Horizontal);
        assert_eq!(
            ax_node_to_accesskit(&node).orientation(),
            Some(accesskit::Orientation::Horizontal)
        );
    }
}
