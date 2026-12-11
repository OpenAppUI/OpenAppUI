//! Shared oracle module for the `openapp-a11y` translation witness suite.
//!
//! This module is **pure test infrastructure** — it has NO `#[test]`
//! functions. It is the SINGLE source for two things every witness file in
//! `crates/openapp-a11y/tests/` consumes via `mod common;`:
//!
//! 1. The canonical **variant lists** ([`all_ax_roles`], [`all_live_regions`])
//!    so no witness re-rolls the enum membership by hand (one place to update
//!    when Phase 5+ adds a role).
//! 2. The **INDEPENDENT hand-coded reference tables** ([`ROLE_TABLE`],
//!    [`LIVE_TABLE`]) — written by reading the human-readable mapping spec in
//!    `crates/openapp-a11y/src/lib.rs:265-340` (the `ax_role_to_accesskit`
//!    rustdoc) and the `AxLiveRegion → accesskit::Live` arms at
//!    `lib.rs:436-440`, **NOT** by calling the production translator. A table
//!    produced by calling `ax_node_to_accesskit` would be a tautology (it
//!    would mirror whatever the production match currently does, including a
//!    bug); the witnesses gain their band-aid-immunity precisely because this
//!    table is an independent re-derivation that disagrees with a mutated
//!    production arm.
//!
//! Plus two small node constructors ([`neutral_node`], [`node_with_checked`])
//! so witnesses build hand-made [`AccessibilityNode`]s without repeating the
//! `name: None, value: None, state: AxState::default()` boilerplate.
//!
//! # HONESTY NOTE — what the `[AxRole; 35]` literal does and does NOT do
//!
//! [`all_ax_roles`] returns a **fixed-length array literal** of all 35 roles
//! in `lib.rs` declaration order. Iterating it gives every downstream matrix
//! test **deterministic per-arm COVERAGE** (each of the 35 production match
//! arms is exercised on every run, reproducibly — no RNG).
//!
//! It does **NOT**, by itself, force a compile error when a 32nd `AxRole`
//! variant is added. A fixed-length array literal that simply omits the new
//! variant still compiles to `[AxRole; 35]` and the suite would silently fail
//! to cover the new arm. The GENUINE exhaustiveness anchor lives in
//! production: `ax_role_to_accesskit` (`lib.rs:302-340`) is a **no-wildcard
//! `match`** over `AxRole`, so adding a variant there is a hard compile error
//! until the new arm is written. We do not overclaim that this oracle enforces
//! exhaustiveness — it enforces *coverage of the known set*; the *closed-set

//! guarantee* is the production match's job.

use openapp_a11y::{AccessibilityNode, AxLiveRegion, AxRole, AxState};

/// Every [`AxRole`] variant, in `lib.rs` declaration order
/// (`crates/openapp-a11y/src/lib.rs:92-166`).
///
/// Hand-written fixed-length literal. See the module HONESTY NOTE: this gives
/// deterministic per-arm coverage but is not itself the exhaustiveness anchor
/// (the no-wildcard production match is).
pub fn all_ax_roles() -> [AxRole; 40] {
    [
        AxRole::Button,
        AxRole::Checkbox,
        AxRole::RadioButton,
        AxRole::TextField,
        AxRole::Slider,
        AxRole::Switch,
        AxRole::Dialog,
        AxRole::Menu,
        AxRole::MenuItem,
        AxRole::ListItem,
        AxRole::Heading,
        AxRole::Paragraph,
        AxRole::Generic,
        AxRole::Decorative,
        AxRole::Separator,
        AxRole::TabList,
        AxRole::Tab,
        AxRole::Toolbar,
        AxRole::SpinButton,
        AxRole::Navigation,
        AxRole::ComboBox,
        AxRole::ListBox,
        AxRole::ListBoxOption,
        AxRole::Tree,
        AxRole::TreeGrid,
        AxRole::TreeItem,
        AxRole::Alert,
        AxRole::ProgressIndicator,
        AxRole::ColorWell,
        AxRole::MultilineTextField,
        AxRole::RadioGroup,
        // phase7.7 GR3-e — the four grid roles (Grid container -> Row -> Cell,
        // plus ColumnHeader for sheet/table headers).
        AxRole::Grid,
        AxRole::Row,
        AxRole::Cell,
        AxRole::ColumnHeader,
        AxRole::Image,
        // w3-19 — the operable separator (a divider the user moves).
        AxRole::Splitter,
        // launch-widgets Phase 0.
        AxRole::SearchField,
        AxRole::AlertDialog,
        AxRole::Link,
    ]
}

/// Every [`AxLiveRegion`] variant, in declaration order
/// (`crates/openapp-a11y/src/lib.rs:213-220`): `[Off, Polite, Assertive]`.
pub fn all_live_regions() -> [AxLiveRegion; 3] {
    [
        AxLiveRegion::Off,
        AxLiveRegion::Polite,
        AxLiveRegion::Assertive,
    ]
}

/// INDEPENDENT hand-coded reference for the [`AxRole`] → `accesskit::Role`
/// mapping — 35 rows, one per variant, in `lib.rs` declaration order.
///
/// Transcribed from the `ax_role_to_accesskit` rustdoc spec
/// (`crates/openapp-a11y/src/lib.rs:265-340`), **never** produced by calling
/// the production translator (that would be a tautology). Note the non-obvious
/// accesskit spellings: `Checkbox → CheckBox`, `TextField → TextInput`,
/// `Generic → GenericContainer`, `Decorative → Unknown`,
/// `Separator → Splitter`.
pub const ROLE_TABLE: &[(AxRole, accesskit::Role)] = &[
    (AxRole::Button, accesskit::Role::Button),
    (AxRole::Checkbox, accesskit::Role::CheckBox),
    (AxRole::RadioButton, accesskit::Role::RadioButton),
    (AxRole::TextField, accesskit::Role::TextInput),
    (AxRole::Slider, accesskit::Role::Slider),
    (AxRole::Switch, accesskit::Role::Switch),
    (AxRole::Dialog, accesskit::Role::Dialog),
    (AxRole::Menu, accesskit::Role::Menu),
    (AxRole::MenuItem, accesskit::Role::MenuItem),
    (AxRole::ListItem, accesskit::Role::ListItem),
    (AxRole::Heading, accesskit::Role::Heading),
    (AxRole::Paragraph, accesskit::Role::Paragraph),
    (AxRole::Generic, accesskit::Role::GenericContainer),
    (AxRole::Decorative, accesskit::Role::Unknown),
    (AxRole::Separator, accesskit::Role::Splitter),
    (AxRole::TabList, accesskit::Role::TabList),
    (AxRole::Tab, accesskit::Role::Tab),
    (AxRole::Toolbar, accesskit::Role::Toolbar),
    (AxRole::SpinButton, accesskit::Role::SpinButton),
    (AxRole::Navigation, accesskit::Role::Navigation),
    (AxRole::ComboBox, accesskit::Role::ComboBox),
    (AxRole::ListBox, accesskit::Role::ListBox),
    (AxRole::ListBoxOption, accesskit::Role::ListBoxOption),
    (AxRole::Tree, accesskit::Role::Tree),
    (AxRole::TreeGrid, accesskit::Role::TreeGrid),
    (AxRole::TreeItem, accesskit::Role::TreeItem),
    (AxRole::Alert, accesskit::Role::Alert),
    (
        AxRole::ProgressIndicator,
        accesskit::Role::ProgressIndicator,
    ),
    // Phase 6.3 ColorWell — BACKFILLED alongside the MultilineTextField
    // add: p63-07 landed the variant without updating this table or the
    // anchor (exactly the drift the module HONESTY NOTE warns about), so
    // ColorWell had NO deterministic per-arm coverage until now.
    (AxRole::ColorWell, accesskit::Role::ColorWell),
    // CodeArea seam #5.
    (
        AxRole::MultilineTextField,
        accesskit::Role::MultilineTextInput,
    ),
    // a11y-airtight NS-tier — the structural radio-set container role.
    (AxRole::RadioGroup, accesskit::Role::RadioGroup),
    // phase7.7 GR3-e — the four grid roles (accesskit-0.24.1: Grid src/lib.rs:150,
    // Row :70, Cell :66, ColumnHeader :94).
    (AxRole::Grid, accesskit::Role::Grid),
    (AxRole::Row, accesskit::Role::Row),
    (AxRole::Cell, accesskit::Role::Cell),
    (AxRole::ColumnHeader, accesskit::Role::ColumnHeader),
    // a11y-airtight live-VO follow-up — alt-texted imagery (Avatar / named
    // ImageWidget); survives common_filter as-is, no name-based promotion.
    (AxRole::Image, accesskit::Role::Image),
    // w3-19 — the operable separator shares AccessKit's one separator role;
    // its Focus / adjust actions set it apart (see ACTION_TABLE).
    (AxRole::Splitter, accesskit::Role::Splitter),
    // launch-widgets Phase 0 — the three launch roles.
    (AxRole::SearchField, accesskit::Role::SearchInput),
    (AxRole::AlertDialog, accesskit::Role::AlertDialog),
    (AxRole::Link, accesskit::Role::Link),
];

/// INDEPENDENT hand-coded reference for the [`AxLiveRegion`] →
/// `accesskit::Live` mapping — 3 rows.
///
/// Transcribed from the translator's match arms
/// (`crates/openapp-a11y/src/lib.rs:436-440`): `Off → Off`,
/// `Polite → Polite`, `Assertive → Assertive`. Hand-written, not produced by
/// the production translator.
pub const LIVE_TABLE: &[(AxLiveRegion, accesskit::Live)] = &[
    (AxLiveRegion::Off, accesskit::Live::Off),
    (AxLiveRegion::Polite, accesskit::Live::Polite),
    (AxLiveRegion::Assertive, accesskit::Live::Assertive),
];

/// Build a neutral [`AccessibilityNode`] for `role`: no name, no value, and a
/// default [`AxState`] (all flags `false` / `None`).
///
/// The minimal carrier for role-mapping witnesses — only the `role` field is
/// load-bearing; everything else is the documented default.
pub fn neutral_node(role: AxRole) -> AccessibilityNode {
    AccessibilityNode::new(role)
}

/// Build a node for `role` whose only non-default state is `checked`.
///
/// Defined FRESH here (the existing
/// `crates/openapp-a11y/tests/ax_translation_checked_numeric_live.rs` keeps
/// its own private copy — this is purely additive, no edit to that file).
pub fn node_with_checked(
    role: AxRole,
    checked: Option<openapp_a11y::AxToggle>,
) -> AccessibilityNode {
    AccessibilityNode::new(role).with_state(AxState::default().with_checked(checked))
}
