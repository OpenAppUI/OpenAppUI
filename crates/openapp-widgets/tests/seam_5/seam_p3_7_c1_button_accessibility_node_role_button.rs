//! **P3.7.5 — Button × A11y Matrix-1 closure (T1).**
//!
//! Pins the AccessKit `Button` role + opt-in shape for the Button
//! widget. Matrix 1 row `Button × A11y` was `✗` pre-Phase-3.7; the
//! P3.7.5 closure (per `docs/build/phase3.7/p3-7-5-button-buttonvariant-
//! matrix1-closure.md` §2 + §3.1) lifts it to `✓` via this witness.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD: `crates/openapp-widgets/src/button.rs`
//! already houses both
//! - the `Button::accessibility(role, name)` builder (lines 388-393), AND
//! - the `Widget::accessibility()` opt-in impl (lines 885-902) that
//!   returns `Some(AccessibilityNode { role, name, value: None,
//!   state: AxState { disabled: is_disabled.peek(), .. } })` IFF the
//!   builder was previously called.
//!
//! Design intent (canonical per ARCH §12 + WIDGETS.md §2) matches
//! production exactly; this witness lands GREEN-on-landing per the
//! Phase 3.7 D1 BINDING for Wave C coverage tests.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `button.rs:886` (`let role = self.accessibility_role?;`)
//!   → `return None;` flips
//!   `button_publishes_accesskit_button_role_when_accessibility_builder_called`
//!   RED at the `.expect("accessibility builder was called → Some(node)")`
//!   call site.
//! - Revert `button.rs:886` to always return
//!   `Some(AccessibilityNode { role: AxRole::Button, .. })` (i.e., make
//!   the surface non-opt-in) flips
//!   `button_publishes_no_accesskit_node_when_accessibility_builder_not_called`
//!   RED at the `assert!(node.is_none(), ...)` line.
//!
//! Both halves of the opt-in contract are load-bearing in
//! cell `D7×L3` per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::{AxRole, AxState};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::Button;

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Button::accessibility() returns AccessibilityNode { role: AxRole::Button, name, value: None, state.disabled = is_disabled.peek() } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/button.rs:885-902
#[test]
fn button_publishes_accesskit_button_role_when_accessibility_builder_called() {
    let btn = Button::new("Click me")
        .accessibility_role(AxRole::Button)
        .accessibility_label("Click me");
    // Use fully-qualified syntax to disambiguate from
    // `Button::accessibility(role, name)` builder. The trait-method
    // path `<Button as Widget>::accessibility(&btn)` resolves to the
    // `Widget::accessibility(&self) -> Option<AccessibilityNode>`
    // signature unambiguously.
    let node = <Button as Widget>::accessibility(&btn)
        .expect("accessibility builder was called → Some(node)");
    assert_eq!(
        node.role,
        AxRole::Button,
        "P3.7.5 — Button::accessibility(AxRole::Button, ...) must \
         publish AccessibilityNode with role = AxRole::Button. \
         Got role = {role:?}.",
        role = node.role,
    );
    assert_eq!(
        node.name.as_deref(),
        Some("Click me"),
        "P3.7.5 — Some(name) must propagate verbatim onto \
         AccessibilityNode.name. Got name = {name:?}.",
        name = node.name,
    );
    assert!(
        node.value.is_none(),
        "P3.7.5 — Button AccessibilityNode.value must be None (a \
         button has no AT value in v0.1; value is reserved for \
         TextField / Slider). Got value = {value:?}.",
        value = node.value,
    );
    let default_state = AxState::default();
    assert_eq!(
        node.state.disabled,
        default_state.disabled,
        "P3.7.5 — default (non-disabled) button must publish \
         state.disabled = false. Got disabled = {disabled}.",
        disabled = node.state.disabled,
    );
    assert_eq!(
        node.state.focused, default_state.focused,
        "P3.7.5 — Widget::accessibility() does NOT publish focus on \
         the per-Node level (focus is a TreeUpdate-level property per \
         openapp-a11y::lib.rs §Focus handling). state.focused must \
         default to false."
    );
    assert_eq!(
        node.state.selected, default_state.selected,
        "P3.7.5 — Button has no selectable semantic; state.selected \
         must default to false."
    );
    assert_eq!(
        node.state.checked, default_state.checked,
        "P3.7.5 — Button has no checked semantic (Checkbox does); \
         state.checked must default to None."
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Button::accessibility() folds is_disabled.get()==true into AxState.disabled==true (the disabled-mirror TRUE branch) per crates/openapp-widgets/src/button.rs:993
#[test]
fn button_publishes_disabled_state_true_when_disabled_builder_called() {
    // The FALSE branch (default, non-disabled button → state.disabled
    // == false) is covered by
    // `button_publishes_accesskit_button_role_when_accessibility_builder_called`.
    // This companion pins the load-bearing TRUE branch of the disabled
    // mirror at button.rs:993 (`disabled: self.is_disabled.get()`):
    // a `.disabled(true)` button MUST publish state.disabled == true so
    // openapp-a11y's `Node::set_disabled` announces "unavailable" to AT
    // clients. Dropping the mirror (`disabled: false`) flips this RED.
    let btn = Button::new("X")
        .disabled(true)
        .accessibility_role(AxRole::Button)
        .accessibility_label("X");
    let node = <Button as Widget>::accessibility(&btn)
        .expect("accessibility builder was called → Some(node)");
    assert!(
        node.state.disabled,
        "P3.7.5 — a `.disabled(true)` button must publish \
         AxState.disabled == true (the TRUE branch of the disabled \
         mirror at button.rs:993, `disabled: self.is_disabled.get()`). \
         Got disabled = {disabled}. If this fires, the disabled mirror \
         was dropped to a constant `disabled: false` — AT clients would \
         no longer announce the button as unavailable.",
        disabled = node.state.disabled,
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Button::accessibility() publishes a DEFAULT node named from the visible label when no builder was called — G14 name-from-content default (a11y-default-names campaign)
#[test]
fn button_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    // CONTRACT FLIP (2026-07-20). The original P3.7.5 witness pinned the
    // opt-in shape (`None` without `.accessibility(...)`). The GAPS G14
    // a11y-default-names campaign (468b48f76) deliberately superseded it:
    // every label-bearing Button now publishes a DEFAULT node whose name
    // resolves from the visible text (name-from-content), so AT users get
    // a sensible announcement with zero builder calls. This witness now
    // pins THAT contract; reverting to opt-in (returning None here)
    // re-REDs it.
    let btn = Button::new("Click me");
    let node = <Button as Widget>::accessibility(&btn)
        .expect("G14: a label-bearing Button must publish a DEFAULT accessibility node");
    assert_eq!(
        node.role,
        openapp_a11y::AxRole::Button,
        "G14 default node must carry the Button role"
    );
    assert_eq!(
        node.name.as_deref(),
        Some("Click me"),
        "G14 name-from-content: the default node's name must resolve from \
         the visible label"
    );
}
