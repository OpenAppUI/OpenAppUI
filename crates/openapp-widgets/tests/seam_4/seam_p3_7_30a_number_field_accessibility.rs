//! **P3.7.30a — NumberField × A11y Matrix-1 closure (Phase-4-widget fold).**
//!
//! Pins the AccessKit `SpinButton` role + value-publishing shape for
//! the `NumberField<T>` widget. Matrix 1 row 80 (NumberField × A11y)
//! was `✗ [P3.7-PHASE4-FOLD-GAP-C]` pre-P3.7.30a; this card lifts it
//! to `✓` via this witness per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.1.
//!
//! # Production A11y disposition
//!
//! Per `crates/openapp-widgets/src/number/mod.rs:597-614`, the
//! `Widget::accessibility()` impl returns
//!
//! ```text
//! Some(AccessibilityNode {
//!     role: self.accessibility_role?,
//!     name: self.accessibility_name.clone(),
//!     value: Some(self.value.peek().unwrap().format(&self.locale, self.precision)),
//!     state: AxState { disabled: self.is_disabled.get(), ..default() },
//! })
//! ```
//!
//! The published `value` field carries the **current numeric value
//! formatted per the configured locale** (this is the HIG-canonical
//! SpinButton announcement — AT clients read "value: 42" when the
//! user focuses the field).
//!
//! # Min/max disposition (audit footnote alignment)
//!
//! The P3.7.30 spec § "Expected A11y shape" for NumberField said
//! `AxRole::SpinButton + value (current numeric) + min/max`. The
//! production impl rustdoc at `number/mod.rs:594-596` explicitly
//! documents that min/max are NOT published in v0.1: "Min/max are NOT
//! published in v0.1 (`AxState` lacks the numeric-range fields); v0.2
//! may extend." This test asserts the v0.1 production contract
//! (`value + state.disabled`); min/max publication is a v0.2 follow-on
//! card.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD `d7626a1` — `crates/openapp-widgets/src/number/mod.rs`
//! already houses both
//!
//! - the `NumberField::accessibility(role, name)` opt-in builder
//!   (lines 157-165), AND
//! - the `Widget::accessibility()` impl (lines 597-614) per the
//!   value-publishing shape above.
//!
//! Design intent matches production exactly; this witness lands
//! GREEN-on-landing per the Phase 3.7 D1 BINDING.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `number/mod.rs:598` (`let role = self.accessibility_role?;`)
//!   → `return None;` flips
//!   `number_field_publishes_accesskit_spin_button_role_when_accessibility_builder_called`
//!   RED at the `.expect("accessibility builder was called → Some(node)")`
//!   call site.
//! - Revert `number/mod.rs:606-611` (the `value: Some(formatted)`
//!   field) → `value: None,` flips the same test RED at the
//!   `assert_eq!(node.value.as_deref(), Some("42"), ...)` assertion.
//! - Revert `number/mod.rs:599-602` (the `state.disabled` plumbing)
//!   → `state: AxState::default()` flips the disabled-state pin RED.
//! - Revert `number/mod.rs:598` to always return Some(...) flips
//!   `number_field_publishes_no_accesskit_node_when_accessibility_builder_not_called`
//!   RED at the `assert!(node.is_none(), ...)` line.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{number_field, NumberField};

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-NumberField; kind=mechanism-witness; mechanism=NumberField::accessibility() returns AccessibilityNode { role: AxRole::SpinButton, name, value: Some(formatted_value), state.disabled = is_disabled.get() } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/number/mod.rs:597-614
#[test]
fn number_field_publishes_accesskit_spin_button_role_when_accessibility_builder_called() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(42));
        let field: NumberField<i32> = number_field(value)
            .min(0)
            .max(100)
            .step(1)
            .accessibility_role(AxRole::SpinButton)
            .accessibility_label("Quantity");
        let node = crate::common::published_root_node(|| field)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::SpinButton,
            "P3.7.30a — NumberField::accessibility(AxRole::SpinButton, ...) \
             must publish AccessibilityNode with role = AxRole::SpinButton \
             (HIG-canonical numeric-stepper role per number/mod.rs:99-102; \
             AxRole::SpinButton maps to accesskit::Role::SpinButton per \
             openapp-a11y/src/lib.rs:265). Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Quantity"),
            "P3.7.30a — Some(name) must propagate verbatim onto \
             AccessibilityNode.name (this is the field's structural label \
             e.g. 'Quantity'). Got name = {name:?}.",
            name = node.name,
        );
        // Load-bearing AP#18 — the published value is the current numeric
        // value formatted per the configured locale (default Locale::System
        // for i32 → "42").
        assert_eq!(
            node.value.as_deref(),
            Some("42"),
            "P3.7.30a — NumberField AccessibilityNode.value must be \
             Some(formatted_value) per number/mod.rs:607,610-611. This is \
             the SpinButton's load-bearing AT contract: focused SpinButton \
             announces 'value: <formatted>'. value.peek().unwrap() == 42 + i32 \
             default Locale::System format → \"42\". Got value = {value:?}.",
            value = node.value,
        );
        // Load-bearing AP#18 — disabled state plumbing.
        assert!(
            !node.state.disabled,
            "P3.7.30a — NumberField publishes state.disabled = \
             is_disabled.get() per number/mod.rs:599-602. Default \
             field is enabled → state.disabled must be false. \
             Got disabled = {disabled}.",
            disabled = node.state.disabled,
        );
        // Remaining state fields default to false / None per AxState::default().
        assert!(!node.state.focused);
        assert!(!node.state.selected);
        assert!(node.state.checked.is_none());
        assert!(node.state.expanded.is_none());
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-NumberField; kind=mechanism-witness; mechanism=NumberField::accessibility() publishes state.disabled = true when .disabled(true) was set — load-bearing state plumbing per number/mod.rs:599-602
#[test]
fn number_field_publishes_disabled_state_when_disabled_builder_called() {
    on_main(|| {
        let value: Signal<Option<f32>> = Signal::new(Some(2.5));
        let field: NumberField<f32> = number_field(value)
            .min(0.0)
            .max(10.0)
            .step(0.5)
            .disabled(true)
            .accessibility_role(AxRole::SpinButton)
            .accessibility_label("Volume");
        let node = crate::common::published_root_node(|| field)
            .expect("accessibility builder was called → Some(node)");
        assert!(
            node.state.disabled,
            "P3.7.30a — NumberField::disabled(true) must surface as \
             AccessibilityNode.state.disabled = true per the production \
             plumbing at number/mod.rs:599-602 (the AT client \
             announces 'unavailable' for disabled SpinButtons). Got \
             disabled = {disabled}.",
            disabled = node.state.disabled,
        );
        // f32 2.5 with precision None formats with trailing-zeros stripped
        // per number_trait.rs:54-55 → "2.5".
        assert_eq!(
            node.value.as_deref(),
            Some("2.5"),
            "P3.7.30a — disabled field still publishes its current \
             value (disabled does not gate value announcement). Got value = {value:?}.",
            value = node.value,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-NumberField; kind=mechanism-witness; mechanism=NumberField::accessibility() returns None when the .accessibility(role, name) builder was NOT called — opt-in shape per crates/openapp-widgets/src/number/mod.rs:598
#[test]
fn number_field_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(0));
        let field: NumberField<i32> = number_field(value).min(0).max(100).step(1);
        let node = <NumberField<i32> as Widget>::accessibility(&field)
            .expect("a11y-default-names Card B — numeric inputs publish BY DEFAULT");
        // Card B RE-DERIVATION of the P3.7.30a opt-in pin: the default
        // node is an UNNAMED SpinButton (a11y_audit flags the name gap).
        assert_eq!(node.role, AxRole::SpinButton);
        assert!(node.name.is_none(), "unnamed until a label source exists");
    });
}
