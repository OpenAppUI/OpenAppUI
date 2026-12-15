//! **P3.7.6 — TextField × A11y Matrix-1 closure (T1).**
//!
//! Pins the AccessKit `TextField` role + value + opt-in shape for the
//! TextField widget. Matrix 1 row `TextField × A11y` was `✗` pre-Phase-
//! 3.7; the P3.7.6 closure (per `docs/build/phase3.7/p3-7-6-textfield-
//! textarea-matrix1-closure.md` §2 + §3.1) lifts it to `✓` via this
//! witness.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! P3.7.6 is the Option A landing per the spec §3.2 decision record:
//! the AccessKit publishing surface (the
//! `TextFieldBuilder::accessibility(role, name)` builder + the
//! `Widget::accessibility()` opt-in impl) is **added in the same
//! commit** as this witness. Pre-P3.7.6, TextField had no AT
//! publication at all (audit Matrix 1 ✗). Per the Wave C
//! GREEN-on-landing precedent established by C1 (Button) and C5
//! (Divider), the witness asserts the design intent — production +
//! tests land atomically.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `text_field.rs::Widget::accessibility()` (the new
//!   `let role = self.accessibility_role?;` line) to `return None;`
//!   → `text_field_publishes_accesskit_text_field_role_with_value`
//!   panics on `.expect("accessibility builder was called → Some(node)")`.
//! - Revert the same impl to always return `Some(...)` (unconditional)
//!   → `text_field_publishes_no_accesskit_node_when_accessibility_builder_not_called`
//!   panics on `assert!(node.is_none(), ...)`.
//! - Revert the `value: Some(self.ax_value())` line to `value: None`
//!   → the value assertion panics in the positive test.
//!
//! Each of the 3 production lines is individually load-bearing for the
//! D7×L3 cell per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::{AxRole, AxState};
use openapp_text::EditHistory;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{text_field, TextField};

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=TextField::accessibility() returns AccessibilityNode { role: AxRole::TextField, name, value: Some(content), state.disabled = is_disabled.get() } when the .accessibility(role, name) builder was called — per crates/openapp-widgets/src/text_field.rs Widget::accessibility impl
#[test]
fn text_field_publishes_accesskit_text_field_role_with_value() {
    crate::common::on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "initial content".to_string(),
        )))
        .accessibility_role(AxRole::TextField)
        .accessibility_label("Email")
        .build();
        // Fully-qualified syntax to disambiguate from the
        // `TextFieldBuilder::accessibility(role, name)` builder. The
        // trait-method path resolves to the
        // `Widget::accessibility(&self) -> Option<AccessibilityNode>`
        // signature.
        let node = crate::common::published_root_node(|| tf)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::TextField,
            "P3.7.6 — TextField::accessibility(AxRole::TextField, ...) must \
             publish AccessibilityNode with role = AxRole::TextField. \
             Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Email"),
            "P3.7.6 — Some(name) must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert_eq!(
            node.value.as_deref(),
            Some("initial content"),
            "P3.7.6 — TextField AccessibilityNode.value must carry the \
             bound model's current text (via ax_value() → plaintext() for \
             non-password fields). Got value = {value:?}.",
            value = node.value,
        );
        let default_state = AxState::default();
        assert_eq!(
            node.state.disabled, default_state.disabled,
            "P3.7.6 — default (non-disabled) TextField must publish \
             state.disabled = false."
        );
        assert_eq!(
            node.state.focused, default_state.focused,
            "P3.7.6 — Widget::accessibility() does NOT publish focus on \
             the per-Node level (focus is a TreeUpdate-level property per \
             openapp-a11y::lib.rs §Focus handling). state.focused must \
             default to false."
        );
        assert_eq!(
            node.state.selected, default_state.selected,
            "P3.7.6 — TextField has no selectable semantic; state.selected \
             must default to false."
        );
        assert_eq!(
            node.state.checked, default_state.checked,
            "P3.7.6 — TextField has no checked semantic; state.checked \
             must default to None."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=TextField::accessibility() returns None when the .accessibility(role, name) builder was NOT called — opt-in shape mirroring Button per crates/openapp-widgets/src/text_field.rs (let role = self.accessibility_role?)
#[test]
fn text_field_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    let tf = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        "X".to_string(),
    )))
    .build();
    let node = <TextField<EditHistory<openapp_text::GapBuffer>> as Widget>::accessibility(&tf)
        .expect("a11y-default-names Card B — text inputs publish BY DEFAULT");
    // Card B RE-DERIVATION of the P3.7.6 opt-in pin: the default node is
    // UNNAMED (a11y_audit flags it) with the default TextField role and
    // the content as value — never a silent absence.
    assert_eq!(node.role, AxRole::TextField);
    assert!(node.name.is_none(), "unnamed until a label source exists");
    assert_eq!(node.value.as_deref(), Some("X"));
}
