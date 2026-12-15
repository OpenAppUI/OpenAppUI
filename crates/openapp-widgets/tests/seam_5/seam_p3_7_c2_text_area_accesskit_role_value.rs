//! **P3.7.6 — TextArea × A11y Matrix-1 closure (T4).**
//!
//! Pins the AccessKit `TextField` role + value + opt-in shape for the
//! TextArea widget. Matrix 1 row `TextArea × A11y` was `✗` pre-Phase-
//! 3.7; the P3.7.6 closure (per `docs/build/phase3.7/p3-7-6-textfield-
//! textarea-matrix1-closure.md` §2 + §3.1) lifts it to `✓` via this
//! witness.
//!
//! # a11y-airtight — the multiline-role flip
//!
//! `AxRole` now carries a distinct `MultilineTextField` variant (→ accesskit
//! `Role::MultilineTextInput`). The TextArea's DEFAULT role is that variant (a
//! TextArea is a multi-line editor); an explicit
//! `.accessibility(AxRole::TextField, …)` override is still honored verbatim
//! (the first test pins the override; the second pins the default).
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert the default in `text_area.rs::Widget::accessibility()`
//!   (`.unwrap_or(AxRole::MultilineTextField)`) back to
//!   `.unwrap_or(AxRole::TextField)` → the default-role test panics.
//! - Revert `value: Some(self.plaintext_for_findable())` to
//!   `value: None` → the value assertion panics in the override test.

#![forbid(unsafe_code)]

use openapp_a11y::{AxRole, AxState};
use openapp_text::EditHistory;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{text_area, TextArea};

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=TextArea::accessibility() returns AccessibilityNode { role: AxRole::TextField, name, value: Some(plaintext_for_findable()), state.disabled = is_disabled.get() } when the .accessibility(role, name) builder was called — per crates/openapp-widgets/src/text_area.rs Widget::accessibility impl
#[test]
fn text_area_publishes_accesskit_text_field_role_with_multiline_value() {
    crate::common::on_main(|| {
        let ta = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "line1\nline2".to_string(),
        )))
        .accessibility_role(AxRole::TextField)
        .accessibility_label("Description")
        .build();
        let node = crate::common::published_root_node(|| ta)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::TextField,
            "P3.7.6 — TextArea::accessibility(AxRole::TextField, ...) must \
             publish AccessibilityNode with role = AxRole::TextField. \
             Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Description"),
            "P3.7.6 — Some(name) must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert_eq!(
            node.value.as_deref(),
            Some("line1\nline2"),
            "P3.7.6 — TextArea AccessibilityNode.value must carry the \
             bound model's current multi-line text. Got value = {value:?}.",
            value = node.value,
        );
        let default_state = AxState::default();
        assert_eq!(
            node.state.disabled, default_state.disabled,
            "P3.7.6 — default (non-disabled) TextArea must publish \
             state.disabled = false."
        );
        assert_eq!(
            node.state.focused, default_state.focused,
            "P3.7.6 — Widget::accessibility() does NOT publish focus on \
             the per-Node level. state.focused must default to false."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=TextArea::accessibility() defaults the role to AxRole::MultilineTextField when no explicit .accessibility(role, …) override was given — per crates/openapp-widgets/src/text_area.rs (let role = self.accessibility_role.unwrap_or(MultilineTextField))
//
// a11y-airtight: a TextArea is a MULTI-line editor, so its DEFAULT AX role is
// `MultilineTextField` (accesskit `Role::MultilineTextInput`) — NOT the
// single-line `TextField` the P3.7.6 v0.1 collapse used to publish. An explicit
// `.accessibility(AxRole::TextField, …)` override (the test above) still wins.
#[test]
fn text_area_defaults_to_multiline_text_field_role_when_builder_not_called() {
    let ta = text_area(EditHistory::new(openapp_text::GapBuffer::from(
        "X".to_string(),
    )))
    .build();
    let node = <TextArea<EditHistory<openapp_text::GapBuffer>> as Widget>::accessibility(&ta)
        .expect("a11y-default-names Card B — text inputs publish BY DEFAULT");
    assert_eq!(
        node.role,
        AxRole::MultilineTextField,
        "a TextArea defaults to the MULTILINE text-field role"
    );
    assert!(node.name.is_none(), "unnamed until a label source exists");
}
