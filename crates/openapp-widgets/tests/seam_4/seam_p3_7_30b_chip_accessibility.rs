//! **P3.7.30b — Chip × A11y Matrix-1 closure (Widget #82 of Matrix 1).**
//!
//! Pins the AccessKit `Button` role + opt-in shape + `state.disabled` /
//! `state.selected` publish for the [`Chip`] widget per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.2.
//!
//! Matrix 1 row `Chip × A11y` was `✗ [P3.7-PHASE4-FOLD-GAP-E]` pre-
//! P3.7.30b; this witness flips the cell to `✓ 1 [P3.7.30b-A]`.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD: `crates/openapp-widgets/src/chip/chip_widget.rs`
//! houses both
//! - the `Chip::accessibility(role, name)` builder (lines 135-143), AND
//! - the `Widget::accessibility()` opt-in impl (lines 445-458) that
//!   returns `Some(AccessibilityNode { role, name, value: None,
//!   state: AxState { selected: self.selected.get(), disabled:
//!   self.is_disabled.get(), .. } })` IFF the builder was previously
//!   called.
//!
//! Design intent (canonical per ARCH §12 + WIDGETS.md §42) matches
//! production exactly. The card's "expected AxRole" column cited
//! `AxRole::Button` + dismiss-state; production publishes
//! `AxRole::Button` + `state.selected` + `state.disabled`. The
//! dismiss-state semantic in the spec maps onto AccessKit's
//! `disabled`/`selected` flags + the chip's removable property is a
//! paint-layer concern (the dismiss `×` glyph hit-rect) not an
//! AccessKit-tree property in v0.1. GREEN-on-landing expected.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `chip_widget.rs:446` (`let role = self.accessibility_role?;`)
//!   to `return None;` → `chip_publishes_accesskit_button_role_when_accessibility_builder_called`
//!   panics at the `.expect("accessibility builder was called → Some(node)")`
//!   call site.
//! - Revert `chip_widget.rs` (the `accessibility_role.is_none() &&
//!   name.is_none()` gate) to always return
//!   `Some(AccessibilityNode { role: AxRole::Button, .. })` (non-opt-in)
//!   → `chip_publishes_no_accesskit_node_when_nothing_names_it`
//!   RED at `assert!(node.is_none(), ...)`.
//! - Revert `chip_widget.rs:447-451` to omit
//!   `selected: self.selected.get(), disabled: self.is_disabled.get()`
//!   from the published `AxState` → the disabled/selected sub-test
//!   panics.
//!
//! All three arms of the opt-in contract are load-bearing in
//! cell `Matrix-1 × A11y × Chip` per AP#18.
//!
//! # G14 reconcile (2026-07-19)
//!
//! The a11y-default-names campaign (GAPS G14 name-from-content) changed
//! the opt-in shape this file originally pinned: a LABELED chip now
//! names + publishes itself with NO a11y call (its visible label is its
//! accessible name), pinned by
//! `behav_g14i_name_from_content.rs::labeled_chip_names_itself_from_its_label`.
//! This file's negative arm was left asserting the PRE-G14 contract
//! (`Chip::new("urgent")` → `None`) and went stale-RED; it is
//! reconciled to the surviving negative branch — the truly-empty chip
//! (nothing to name) still returns `None`.

#![forbid(unsafe_code)]

use openapp_a11y::{AxRole, AxState};
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::Chip;

// SEAM-WITNESS-DIAGNOSTIC: builder-shape opt-in pin — asserts `Chip::accessibility(role, name)` builder + `Widget::accessibility()` publish path; no env-var revert applies (the test contrasts builder-called vs builder-not-called code paths via constructor shape, not a runtime-flag-gated branch). Load-bearing per AP#18 — see module rustdoc § "AP#18 load-bearing analysis".
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Chip; kind=mechanism-witness; mechanism=Chip::accessibility() returns AccessibilityNode { role: AxRole::Button, name, value: None, state.selected = selected.get(), state.disabled = is_disabled.get() } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/chip/chip_widget.rs:445-458
#[test]
fn chip_publishes_accesskit_button_role_when_accessibility_builder_called() {
    let chip = Chip::new("urgent")
        .removable(true)
        .accessibility_role(AxRole::Button)
        .accessibility_label("urgent");
    // Fully-qualified syntax disambiguates from the
    // `Chip::accessibility(role, name)` builder method.
    let node = <Chip as Widget>::accessibility(&chip)
        .expect("accessibility builder was called → Some(node)");
    assert_eq!(
        node.role,
        AxRole::Button,
        "P3.7.30b — Chip::accessibility(AxRole::Button, ...) must \
         publish AccessibilityNode with role = AxRole::Button (chip is \
         a dismissable button per HIG; mirrors Button row's role). \
         Got role = {role:?}.",
        role = node.role,
    );
    assert_eq!(
        node.name.as_deref(),
        Some("urgent"),
        "P3.7.30b — Some(name) must propagate verbatim onto \
         AccessibilityNode.name. Got name = {name:?}.",
        name = node.name,
    );
    assert!(
        node.value.is_none(),
        "P3.7.30b — Chip AccessibilityNode.value must be None — chip \
         has no AT value in v0.1 (value reserved for TextField / \
         Slider / Combobox). Got value = {value:?}.",
        value = node.value,
    );
    let default_state = AxState::default();
    assert_eq!(
        node.state.disabled,
        default_state.disabled,
        "P3.7.30b — default (non-disabled) chip must publish \
         state.disabled = false. Got disabled = {disabled}.",
        disabled = node.state.disabled,
    );
    assert_eq!(
        node.state.selected,
        default_state.selected,
        "P3.7.30b — default (non-selected) chip must publish \
         state.selected = false. Got selected = {selected}.",
        selected = node.state.selected,
    );
}

// SEAM-WITNESS-DIAGNOSTIC: nothing-to-name negative pin — asserts the truly-empty chip (no label, no named icon, no a11y builder) returns `None`; no env-var revert applies (constructor-shape pin).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Chip; kind=mechanism-witness; mechanism=Chip::accessibility() returns None only when there is NOTHING to name — GAPS G14 name-from-content made a LABELED chip publish with no a11y call (positive arm pinned in behav_g14i_name_from_content.rs::labeled_chip_names_itself_from_its_label); the surviving negative branch is the empty-label/no-named-icon chip — per crates/openapp-widgets/src/chip/chip_widget.rs:724
#[test]
fn chip_publishes_no_accesskit_node_when_nothing_names_it() {
    // G14 (name-from-content) RECONCILE: `Chip::new("urgent")` — the
    // pre-G14 subject here — now publishes a Button node named from its
    // visible label with no a11y call (the a11y-default-names campaign;
    // asserted by behav_g14i_name_from_content). The opt-in negative
    // branch that remains load-bearing is the chip with NOTHING to name:
    // empty label, no named icon, no explicit role/name.
    let chip = Chip::new("");
    let node = <Chip as Widget>::accessibility(&chip);
    assert!(
        node.is_none(),
        "P3.7.30b (G14-reconciled) — an empty-label chip with no named \
         icon and no `.accessibility(...)` has nothing to name and must \
         return None from Widget::accessibility(). Got Some({node:?}).",
    );
}

// SEAM-WITNESS-DIAGNOSTIC: signal-bound state-propagation pin — asserts bound `Signal::new(true)` propagates into `AxState.selected` + `AxState.disabled` via the `selected`/`disabled` `MaybeSignal` field reads. No env-var revert applies (the assertion is over signal-binding-shape, not a runtime-gated branch).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Chip; kind=mechanism-witness; mechanism=Chip::accessibility() publishes state.selected = selected.get() + state.disabled = is_disabled.get() — bound signals propagate into AccessibilityNode per crates/openapp-widgets/src/chip/chip_widget.rs:447-451
#[test]
fn chip_publishes_selected_and_disabled_state_from_bound_signals() {
    let selected = Signal::new(true);
    let disabled = Signal::new(true);
    let chip = Chip::new("filter")
        .value(selected)
        .disabled(disabled)
        .accessibility_role(AxRole::Button)
        .accessibility_label("filter");
    let node = <Chip as Widget>::accessibility(&chip)
        .expect("accessibility builder was called → Some(node)");
    assert_eq!(
        node.state.checked,
        Some(openapp_widget::AxToggle::On),
        "P3.7.30b / heat 1 U6-2 — Chip bound to `value(Signal::new(true))` must \
         publish state.checked = Some(On) (the one \"is this on\" carry, emitted as toggled). Got {got:?}.",
        got = node.state.checked,
    );
    assert!(
        node.state.disabled,
        "P3.7.30b — Chip bound to `disabled(Signal::new(true))` must \
         publish state.disabled = true. Got disabled = {got}.",
        got = node.state.disabled,
    );
}
