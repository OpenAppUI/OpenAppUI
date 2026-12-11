//! **Phase 4.9 — P4.9.3 translator-unit witnesses (ax-chk-1 / ax-num-5 /
//! ax-live-8).**
//!
//! Heat 1 / U6-2: Group A is re-pinned to the one "is this on" carry —
//! `AxState::checked: Option<AxToggle>` reaches `toggled` for every `Some` on
//! every role; the role gate the A-arm notes below describe is deleted.
//!
//! These tests exercise [`openapp_a11y::ax_node_to_accesskit`] in
//! ISOLATION on hand-built [`AccessibilityNode`]s — the translator is the
//! unit under test, so no widget producer is needed (the per-widget
//! producer→translator round-trips live in
//! `openapp-widgets/tests/ax_widget_round_through_translation.rs`). Every
//! assertion reads a real `accesskit::Node` getter
//! (`toggled()`/`numeric_value()`/`min_numeric_value()`/`max_numeric_value()`/
//! `numeric_value_step()`/`live()`/`role()`/`is_disabled()`) — never a
//! source-presence grep (TEST DOCTRINE (3)).
//!
//! # What this file pins (the per-arm load-bearing witnesses)
//!
//! - **A4 (ax-chk-1, ship-gate):** a plain `Button` with `checked == None`
//!   must NOT get `set_toggled` — the role-aware gate must not announce a
//!   non-toggle Button as mixed-state. Validated RED against a deliberately
//!   broadened gate (confirmed by the maker); the correct gate keeps it
//!   green forever.
//! - **D1 (ax-live-8, diagnostic):** `Some(Off) → Live::Off`,
//!   `Some(Assertive) → Live::Assertive` through translation. RED via the
//!   arm-swap mutation (`Assertive => Live::Polite`).
//! - **D2 (ax-live-8, ship-gate):** `None` and `Some(Off)` both produce a
//!   node that is never announced as Polite/Assertive (the `Off ≡ None`
//!   equivalence, `lib.rs:165-169`).
//! - **Translator-unit toggled/numeric probes (ax-chk-1 / ax-num-5,
//!   diagnostic):** confirm the translator emits `Toggled` for the
//!   checkable roles and the four numeric setters from the framework
//!   carrier. RED-on-disk against today's dropping translator (confirmed
//!   via the scratch probe: `toggled()`/`numeric_value()` were `None`).
//!
//! # AP#15 RED-on-disk-first / AP#18 revert-replay
//!
//! - The toggled probes (`*_maps_to_toggled_*`) were RED on disk against
//!   today's translator — `node.toggled()` was `None` because
//!   `ax_node_to_accesskit` never called `set_toggled`. They go GREEN with
//!   the role-aware `set_toggled` branch; **reverting that branch (delete
//!   the `if let Some(toggled) = toggled_for_role(..) { ak.set_toggled(..) }`
//!   block in `lib.rs`) re-REDs them.**
//! - The numeric probes (`numeric_carrier_*`) were RED on disk — the
//!   `numeric_value()`/min/max/step getters returned `None` because there
//!   was no numeric carrier on `AccessibilityNode` and the translator never
//!   called the numeric setters. GREEN with the carrier + setters;
//!   **reverting the numeric setter block (or the `AxNumeric` carrier)
//!   re-REDs them.**
//! - **A4** (`plain_button_none_checked_never_publishes_toggled`): load-
//!   bearing mutation = broadening the gate to
//!   `if let Some(t) = node.state.checked` unconditionally (dropping the
//!   role/Some check) makes the plain Button carry `Toggled::False` →
//!   re-RED. Written RED-on-disk first against that broadened gate per
//!   AP#15.
//! - **D1**: arm-swap mutation in the translator's `AxLiveRegion → Live`
//!   match (`Assertive => Live::Polite`) re-REDs it.
//! - **D2**: setting `Live::Assertive` on the `None`/`Off` path re-REDs it.

#![forbid(unsafe_code)]

use accesskit::{Live, Role, Toggled};
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxLiveRegion, AxNumeric, AxRole, AxState, AxToggle};

/// Hand-build an `AccessibilityNode` with a role + checked bit; default
/// everything else.
fn node_with_checked(role: AxRole, checked: Option<AxToggle>) -> AccessibilityNode {
    AccessibilityNode::new(role).with_state(AxState::default().with_checked(checked))
}

// ── Group A — checked/toggled (translator-unit, the role-aware gate) ──

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit emits set_toggled(Toggled::True/False) for a Checkbox-role node whose AxState.checked == Some(true/false) — RED-on-disk (toggled() was None; translator never called set_toggled); GREEN at the role-aware set_toggled branch; AP#18 revert the branch → re-RED
#[test]
fn checkbox_role_checked_some_maps_to_toggled_through_translation() {
    let on = ax_node_to_accesskit(&node_with_checked(AxRole::Checkbox, Some(AxToggle::On)));
    assert_eq!(
        on.toggled(),
        Some(Toggled::True),
        "ax-chk-1: a Checkbox-role node with checked == Some(true) must \
         translate to Toggled::True (the role-aware set_toggled branch)."
    );
    let off = ax_node_to_accesskit(&node_with_checked(AxRole::Checkbox, Some(AxToggle::Off)));
    assert_eq!(
        off.toggled(),
        Some(Toggled::False),
        "ax-chk-1: checked == Some(false) must translate to Toggled::False."
    );
}

// SEAM-TEST-TAXONOMY: cell=U6-2×translator-unit; kind=diagnostic; mechanism=an indeterminate Checkbox says so (checked == Some(AxToggle::Mixed)) and translates to Toggled::Mixed; checked == None (not checkable) translates to no toggled — Mixed is never inferred from None
#[test]
fn checkbox_role_checked_mixed_maps_to_toggled_mixed_and_none_to_nothing() {
    let n = ax_node_to_accesskit(&node_with_checked(AxRole::Checkbox, Some(AxToggle::Mixed)));
    assert_eq!(
        n.toggled(),
        Some(Toggled::Mixed),
        "U6-2: an indeterminate Checkbox publishes Some(AxToggle::Mixed) → Toggled::Mixed"
    );
    let none = ax_node_to_accesskit(&node_with_checked(AxRole::Checkbox, None));
    assert_eq!(
        none.toggled(),
        None,
        "U6-2: checked == None means not checkable — no toggled, whatever the role"
    );
}

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit emits set_toggled for a Switch-role node (Some(true/false) → Toggled::True/False) — RED-on-disk; AP#18 revert the set_toggled branch → re-RED
#[test]
fn switch_role_checked_some_maps_to_toggled_through_translation() {
    let on = ax_node_to_accesskit(&node_with_checked(AxRole::Switch, Some(AxToggle::On)));
    assert_eq!(on.toggled(), Some(Toggled::True));
    let off = ax_node_to_accesskit(&node_with_checked(AxRole::Switch, Some(AxToggle::Off)));
    assert_eq!(off.toggled(), Some(Toggled::False));
}

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit emits set_toggled for a Button-role node ONLY WHEN checked == Some(_) (the ToggleButton-is-a-Button-with-a-latch case, button.rs:1022-1041) → Toggled::True/False — RED-on-disk; AP#18 revert the Button-arm inclusion in the role gate → re-RED
#[test]
fn button_role_with_some_checked_maps_to_toggled_through_translation() {
    let on = ax_node_to_accesskit(&node_with_checked(AxRole::Button, Some(AxToggle::On)));
    assert_eq!(
        on.toggled(),
        Some(Toggled::True),
        "ax-chk-1: a Button-role node WITH checked == Some(true) is a \
         ToggleButton latch — it must announce Toggled::True. Without the \
         Button-arm inclusion in the role gate, a ToggleButton announces \
         role-only, state-blind (the exact defect)."
    );
    let off = ax_node_to_accesskit(&node_with_checked(AxRole::Button, Some(AxToggle::Off)));
    assert_eq!(off.toggled(), Some(Toggled::False));
    assert_eq!(on.role(), Role::Button);
}

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit does NOT emit set_toggled for a plain Button (AxRole::Button, checked == None) — the role-aware gate must not announce a non-toggle Button as mixed-state; load-bearing mutation = broadening the gate to `if let Some(t) = node.state.checked` unconditionally makes this FAIL (plain Button would get Toggled). Written RED-on-disk first against the broadened gate per AP#15
#[test]
fn plain_button_none_checked_never_publishes_toggled() {
    let n = ax_node_to_accesskit(&node_with_checked(AxRole::Button, None));
    assert_eq!(
        n.toggled(),
        None,
        "ax-chk-1 negative guard: a plain Button (checked == None) is NOT \
         a toggle and must NOT get set_toggled — otherwise every Button \
         announces 'mixed state'. Broadening the gate to emit on every \
         checked (dropping the role/Some check) re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=U6-2×translator-unit; kind=ship-gate; mechanism=a checked carry on a role the old gate dropped (MenuItem, Heading) reaches toggled — there is no role gate (heat 1 / U6-2: a checked_when menu row and any custom checkable node are announced)
#[test]
fn every_role_publishes_its_checked_carry() {
    for role in [AxRole::MenuItem, AxRole::Heading, AxRole::RadioButton] {
        let n = ax_node_to_accesskit(&node_with_checked(role, Some(AxToggle::On)));
        assert_eq!(n.toggled(), Some(Toggled::True), "U6-2: {role:?} with checked == Some(On) must translate to Toggled::True (no role gate)");
    }
}

// ── Group B — numeric value (translator-unit) ──

// SEAM-TEST-TAXONOMY: cell=ax-num-5×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit maps AxState.numeric = Some(AxNumeric { value, min, max, step }) onto set_numeric_value/min/max/step — RED-on-disk (no numeric carrier existed; getters all None); GREEN at the carrier + setter branch; AP#18 revert the numeric-setter branch → re-RED
#[test]
fn numeric_carrier_maps_through_translation() {
    let node = AccessibilityNode::new(AxRole::Slider)
        .with_value(Some("0.5 (min 0, max 1)".to_string()))
        .with_state(
            AxState::default().with_numeric(Some(
                AxNumeric::default()
                    .with_value(Some(0.5))
                    .with_min(Some(0.0))
                    .with_max(Some(1.0))
                    .with_step(Some(0.1)),
            )),
        );
    let n = ax_node_to_accesskit(&node);
    assert_eq!(
        n.numeric_value(),
        Some(0.5),
        "ax-num-5: AxNumeric.value must map to set_numeric_value."
    );
    assert_eq!(n.min_numeric_value(), Some(0.0));
    assert_eq!(n.max_numeric_value(), Some(1.0));
    assert_eq!(n.numeric_value_step(), Some(0.1));
    // The human-readable string value coexists (additive, not replacement).
    assert_eq!(n.value(), Some("0.5 (min 0, max 1)"));
}

// SEAM-TEST-TAXONOMY: cell=ax-num-5×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit emits only the PRESENT numeric sub-fields — a continuous slider with step == None must produce numeric_value_step() == None while value/min/max are present (additive, per-field optional)
#[test]
fn numeric_carrier_omits_absent_step() {
    let node = AccessibilityNode::new(AxRole::Slider).with_state(
        AxState::default().with_numeric(Some(
            AxNumeric::default()
                .with_value(Some(0.25))
                .with_min(Some(0.0))
                .with_max(Some(1.0)),
        )),
    );
    let n = ax_node_to_accesskit(&node);
    assert_eq!(n.numeric_value(), Some(0.25));
    assert_eq!(n.min_numeric_value(), Some(0.0));
    assert_eq!(n.max_numeric_value(), Some(1.0));
    assert_eq!(
        n.numeric_value_step(),
        None,
        "ax-num-5: a continuous slider (step == None) must NOT emit a \
         numeric-value-step property — only the present sub-fields map."
    );
}

// SEAM-TEST-TAXONOMY: cell=ax-num-5×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit emits NO numeric property when AxState.numeric == None (the default) — non-numeric widgets are unaffected by the additive carrier
#[test]
fn no_numeric_carrier_emits_no_numeric_property() {
    let node = AccessibilityNode::new(AxRole::Button).with_name(Some("Go".to_string()));
    let n = ax_node_to_accesskit(&node);
    assert_eq!(n.numeric_value(), None);
    assert_eq!(n.min_numeric_value(), None);
    assert_eq!(n.max_numeric_value(), None);
    assert_eq!(n.numeric_value_step(), None);
}

// ── Group D — live-region politeness ──

// SEAM-TEST-TAXONOMY: cell=ax-live-8×D1; kind=diagnostic; mechanism=ax_node_to_accesskit maps Some(AxLiveRegion::Off) → Live::Off and Some(AxLiveRegion::Assertive) → Live::Assertive through node.live(); load-bearing mutation = swapping the Off/Assertive match arms (e.g. Assertive => Live::Polite) in the translator re-REDs this (the arms exist but were unwitnessed)
#[test]
fn live_region_off_and_assertive_map_through_translation() {
    let off = AccessibilityNode::new(AxRole::Alert)
        .with_name(Some("Saved".to_string()))
        .with_state(AxState::default().with_live_region(Some(AxLiveRegion::Off)));
    assert_eq!(
        ax_node_to_accesskit(&off).live(),
        Some(Live::Off),
        "ax-live-8: Some(AxLiveRegion::Off) must map to Live::Off. \
         Swapping the Off arm re-REDs this."
    );

    let assertive = AccessibilityNode::new(AxRole::Alert)
        .with_name(Some("Error".to_string()))
        .with_state(AxState::default().with_live_region(Some(AxLiveRegion::Assertive)));
    assert_eq!(
        ax_node_to_accesskit(&assertive).live(),
        Some(Live::Assertive),
        "ax-live-8: Some(AxLiveRegion::Assertive) must map to \
         Live::Assertive (NOT degrade to Polite). Swapping the Assertive \
         arm to Live::Polite re-REDs this — the regression the witness \
         catches."
    );
}

// SEAM-TEST-TAXONOMY: cell=ax-live-8×D2; kind=ship-gate; mechanism=ax_node_to_accesskit produces a node that is NEVER announced as Polite/Assertive for live_region == None AND live_region == Some(Off) (the documented Off ≡ None equivalence, lib.rs:165-169); load-bearing mutation = setting Live::Assertive on the None path makes this FAIL
#[test]
fn live_off_equivalent_to_none_through_translation() {
    // None input — the translator emits no live property (Off ≡ None).
    let none_node = AccessibilityNode::new(AxRole::Paragraph);
    let none_live = ax_node_to_accesskit(&none_node).live();
    assert!(
        !matches!(none_live, Some(Live::Polite) | Some(Live::Assertive)),
        "ax-live-8 (Off ≡ None): a node with live_region == None must NEVER \
         be announced as Polite/Assertive. Got {none_live:?}."
    );

    // Off input — also never Polite/Assertive (the equivalent shape).
    let off_node = AccessibilityNode::new(AxRole::Paragraph)
        .with_state(AxState::default().with_live_region(Some(AxLiveRegion::Off)));
    let off_live = ax_node_to_accesskit(&off_node).live();
    assert!(
        !matches!(off_live, Some(Live::Polite) | Some(Live::Assertive)),
        "ax-live-8 (Off ≡ None): a node with live_region == Some(Off) must \
         NEVER be announced as Polite/Assertive. Got {off_live:?}."
    );
}
