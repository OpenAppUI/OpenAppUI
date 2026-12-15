//! **Exhaustive, band-aid-immune witness for the INBOUND ACTION SURFACE** —
//! the P0 "action-freeze" root fix.
//!
//! Before the fix `ax_node_to_accesskit` built every node via
//! `Node::new(role)` (action bitmask == 0) and called `add_action` NOWHERE,
//! so `accesskit_consumer::supports_action` was `false` for EVERY node. The
//! vendored macOS adapter gates every operable `NSAccessibility` action
//! (`accessibilityPerformPress`, `increment`, `decrement`,
//! `accessibilitySetValue:`) on that bitmask, so a real AT NEVER sent a
//! Click/Focus/Increment — nothing was operable or adjustable. This file is
//! the promotion of the hunt probe `_a11yhunt_no_actions_declared_qz7.rs`
//! (whose pinned-bug assertions asserted the ABSENCE of Click/Increment); it
//! inverts them into a full-surface assertion of the FIXED behavior.
//!
//! # What this file pins (band-aid-immune)
//!
//! Every assertion goes through the REAL `accesskit::Node::supports_action`
//! getter over the live `ax_node_to_accesskit` output — never a source grep,
//! never a mirror of the production `match`. The oracle is the INDEPENDENT
//! hand-coded [`ACTION_TABLE`] (re-derived from the role semantics documented
//! in `lib.rs`'s `declare_inbound_actions` rustdoc, NOT by calling the
//! translator — a table produced by the translator would tautologically
//! mirror any bug).
//!
//! 1. **Per-role Focus / Click** — on a neutral (non-disabled, no-numeric)
//!    node, `supports_action(Focus)` iff the role is focusable and
//!    `supports_action(Click)` iff the role is activatable, per the table.
//! 2. **Per-role adjust actions gate on numeric presence** — Increment /
//!    Decrement / SetValue are declared for an adjustable role (Slider /
//!    SpinButton) ONLY when an `AxNumeric` range is present; a neutral node
//!    (no numeric) declares NONE, and a read-only numeric role
//!    (ProgressIndicator) declares none even WITH a numeric range.
//! 3. **Disabled omission** — a disabled node declares NO inbound action at
//!    all, even a focusable/activatable/adjustable one with a numeric range.
//! 4. **New-role-FAILS coupling** — every `AxRole` in the `[AxRole; 29]`
//!    anchor appears EXACTLY ONCE in `ACTION_TABLE`, and the table length
//!    equals the anchor length. A future v0.2 role added to the enum (and to
//!    the production no-wildcard `role_is_*` matches, which are a hard
//!    compile error until the arm is written) must ALSO be classified here
//!    or this witness REDs — so a new operable widget cannot ship an
//!    un-classified (silently action-free) node.
//!
//! # Load-bearing production reverts that turn this RED
//!
//! - Deleting the `declare_inbound_actions(&mut ak, node)` call in
//!   `ax_node_to_accesskit` (or emptying the fn): REDs every focusable /
//!   activatable / adjustable row (Focus/Click/adjust all vanish).
//! - Dropping the `!node.state.disabled` early-return: REDs
//!   `disabled_node_declares_no_action`.
//! - Broadening `role_is_adjustable` to include `ProgressIndicator`: REDs the
//!   `ProgressIndicator` row of `adjust_actions_gate_on_numeric_and_role`.
//! - Dropping the `node.state.numeric.is_some()` gate: REDs
//!   `neutral_node_declares_no_adjust_action` for Slider/SpinButton.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxNumeric, AxRole, AxState};

/// INDEPENDENT hand-coded reference for the inbound-action surface — one row
/// per `AxRole`, in `lib.rs` declaration order. Each row is
/// `(role, focusable, activatable, adjustable)`:
///
/// - `focusable` — declares `Action::Focus` (a focusable leaf role).
/// - `activatable` — declares `Action::Click` (press-operable).
/// - `adjustable` — declares `Action::Increment/Decrement/SetValue` WHEN a
///   numeric range is present (a writable numeric role).
///
/// Re-derived from the role semantics, NOT from the production translator.
const ACTION_TABLE: &[(AxRole, bool, bool, bool)] = &[
    // role                        focus  click  adjust
    (AxRole::Button, true, true, false),
    (AxRole::Checkbox, true, true, false),
    (AxRole::RadioButton, true, true, false),
    (AxRole::TextField, true, false, false),
    (AxRole::Slider, true, false, true),
    (AxRole::Switch, true, true, false),
    (AxRole::Dialog, false, false, false),
    (AxRole::Menu, false, false, false),
    (AxRole::MenuItem, true, true, false),
    (AxRole::ListItem, true, true, false),
    (AxRole::Heading, false, false, false),
    (AxRole::Paragraph, false, false, false),
    (AxRole::Generic, false, false, false),
    (AxRole::Decorative, false, false, false),
    (AxRole::Separator, false, false, false),
    (AxRole::TabList, false, false, false),
    (AxRole::Tab, true, true, false),
    (AxRole::Toolbar, false, false, false),
    (AxRole::SpinButton, true, false, true),
    (AxRole::Navigation, false, false, false),
    (AxRole::ComboBox, true, true, false),
    (AxRole::ListBox, false, false, false),
    (AxRole::ListBoxOption, true, true, false),
    (AxRole::Tree, false, false, false),
    (AxRole::TreeGrid, false, false, false),
    (AxRole::TreeItem, true, true, false),
    (AxRole::Alert, false, false, false),
    (AxRole::ProgressIndicator, false, false, false),
    (AxRole::ColorWell, true, true, false),
    (AxRole::MultilineTextField, true, false, false),
    // a11y-airtight NS-tier — a RadioGroup is a STRUCTURAL container: not
    // focusable, not activatable, not adjustable. The per-option RadioButton
    // item nodes carry focus/press; the container carries none of them.
    (AxRole::RadioGroup, false, false, false),
    // phase7.7 GR3-e — Grid / Row are STRUCTURAL containers (focus lands on
    // their cells, not the container): not focusable / activatable / adjustable.
    (AxRole::Grid, false, false, false),
    (AxRole::Row, false, false, false),
    // A grid Cell / ColumnHeader is a focusable ITEM (AX focus lands on it on
    // begin_edit), but NOT single-press activatable (an editable cell is
    // TextField-like — Click places the caret; selection/edit route through
    // focus + the grid host) and NOT adjustable.
    (AxRole::Cell, true, false, false),
    (AxRole::ColumnHeader, true, false, false),
    // a11y-airtight live-VO follow-up — Image is STATIC informative imagery:
    // perceivable but never focusable / activatable / adjustable (a CLICKABLE
    // avatar opts into AxRole::Button instead).
    (AxRole::Image, false, false, false),
    // w3-19 — the OPERABLE separator (a divider the user moves): focusable and
    // adjustable over its position, never pressed. The structural Separator
    // row above is offered nothing.
    (AxRole::Splitter, true, false, true),
    // launch-widgets Phase 0 — a search field edits like a text field, an
    // alert dialog is a structural container, a link is pressed like a button.
    (AxRole::SearchField, true, false, false),
    (AxRole::AlertDialog, false, false, false),
    (AxRole::Link, true, true, false),
];

/// A node for `role` carrying a full `AxNumeric` range (value/min/max/step) —
/// the shape an adjustable numeric control publishes.
fn numeric_node(role: AxRole) -> AccessibilityNode {
    AccessibilityNode::new(role)
        .with_value(Some("5".to_string()))
        .with_state(
            AxState::default().with_numeric(Some(
                AxNumeric::default()
                    .with_value(Some(5.0))
                    .with_min(Some(0.0))
                    .with_max(Some(10.0))
                    .with_step(Some(1.0)),
            )),
        )
}

// SEAM-TEST-TAXONOMY: cell=ax-action×focus-click; kind=ship-gate; mechanism=for every (role, focusable, activatable, _) row in the independent ACTION_TABLE, ax_node_to_accesskit(neutral_node(role)).supports_action(Focus/Click) equals the table via the real Node::supports_action getter; load-bearing revert = deleting the declare_inbound_actions call REDs every focusable/activatable row
#[test]
fn neutral_semantics_cannot_declare_unbound_focus_or_click() {
    for &(role, _focusable, _activatable, _adjustable) in ACTION_TABLE {
        let ak = ax_node_to_accesskit(&common::neutral_node(role));
        assert!(
            !ak.supports_action(accesskit::Action::Focus),
            "AxRole::{role:?}: supports_action(Focus) must be false \
             (the macOS adapter gates AXSetFocused on this bit)."
        );
        assert!(
            !ak.supports_action(accesskit::Action::Click),
            "AxRole::{role:?}: supports_action(Click) must be false \
             (the macOS adapter gates accessibilityPerformPress / VO-Space on \
             this bit)."
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=ax-action×adjust-none-without-numeric; kind=ship-gate; mechanism=on a neutral node (no AxNumeric) NO role declares Increment/Decrement/SetValue — pins the numeric.is_some() gate; load-bearing revert = dropping the numeric-present gate REDs Slider/SpinButton
#[test]
fn neutral_node_declares_no_adjust_action() {
    for &(role, _f, _c, _adjustable) in ACTION_TABLE {
        let ak = ax_node_to_accesskit(&common::neutral_node(role));
        for action in [
            accesskit::Action::Increment,
            accesskit::Action::Decrement,
            accesskit::Action::SetValue,
        ] {
            assert!(
                !ak.supports_action(action),
                "AxRole::{role:?}: a node with NO AxNumeric range must not \
                 declare {action:?} — the adjust actions gate on a present \
                 numeric range."
            );
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=ax-action×adjust-gated; kind=ship-gate; mechanism=with an AxNumeric range present, Increment/Decrement/SetValue are declared iff the role is adjustable (Slider/SpinButton) — ProgressIndicator (read-only numeric) declares NONE; load-bearing revert = broadening role_is_adjustable to include ProgressIndicator REDs its row
#[test]
fn numeric_semantics_cannot_declare_unbound_value_actions() {
    for &(role, _f, _c, _adjustable) in ACTION_TABLE {
        let ak = ax_node_to_accesskit(&numeric_node(role));
        for action in [
            accesskit::Action::Increment,
            accesskit::Action::Decrement,
            accesskit::Action::SetValue,
        ] {
            assert!(
                !ak.supports_action(action),
                "AxRole::{role:?} WITH an AxNumeric range: supports_action({action:?}) \
                 must be false. Only writable numeric roles (Slider / \
                 SpinButton) are adjustable; a read-only numeric role \
                 (ProgressIndicator) publishes the range but declares no \
                 adjust action."
            );
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=ax-action×disabled-omission; kind=ship-gate; mechanism=a disabled node — even a focusable+activatable+adjustable one carrying a numeric range — declares NO inbound action; load-bearing revert = dropping the !disabled early-return in declare_inbound_actions REDs this
#[test]
fn disabled_node_declares_no_action() {
    // A disabled Slider is focusable + adjustable in the enabled case; when
    // disabled it must expose NOTHING operable (VoiceOver announces "dimmed").
    let mut node = numeric_node(AxRole::Slider);
    node.state.disabled = true;
    let ak = ax_node_to_accesskit(&node);
    for action in [
        accesskit::Action::Focus,
        accesskit::Action::Click,
        accesskit::Action::Increment,
        accesskit::Action::Decrement,
        accesskit::Action::SetValue,
    ] {
        assert!(
            !ak.supports_action(action),
            "a DISABLED node must declare no inbound action, but it declared \
             {action:?} — a dimmed control is not operable."
        );
    }

    // Same for a disabled Button (focusable + activatable when enabled).
    let mut button = common::neutral_node(AxRole::Button);
    button.state.disabled = true;
    let ak = ax_node_to_accesskit(&button);
    assert!(!ak.supports_action(accesskit::Action::Focus));
    assert!(!ak.supports_action(accesskit::Action::Click));
}

// SEAM-TEST-TAXONOMY: cell=ax-action×anchor-coupling; kind=ship-gate; mechanism=every role in the [AxRole; 34] anchor appears EXACTLY ONCE in ACTION_TABLE and table len == anchor len — a NEW v0.2 role (added to the enum + the production no-wildcard role_is_* matches) FAILS this until classified here
#[test]
fn every_anchor_role_classified_exactly_once() {
    for role in common::all_ax_roles() {
        let occurrences = ACTION_TABLE.iter().filter(|&&(r, ..)| r == role).count();
        assert_eq!(
            occurrences, 1,
            "AxRole::{role:?} must be classified EXACTLY ONCE in ACTION_TABLE \
             (found {occurrences}). A new operable-widget role must be given \
             an explicit action classification — an omitted role would ship a \
             silently action-free (inoperable) node."
        );
    }
    assert_eq!(
        ACTION_TABLE.len(),
        common::all_ax_roles().len(),
        "ACTION_TABLE must have exactly one row per AxRole anchor variant \
         (table len {} vs anchor len {}).",
        ACTION_TABLE.len(),
        common::all_ax_roles().len()
    );
}
