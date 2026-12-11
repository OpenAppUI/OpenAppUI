//! **P3.7.8 — FormDialog × A11y Matrix-1 closure (T2).**
//!
//! Pins the AccessKit `Dialog` role + `is_modal: true` flag + opt-in
//! shape for the FormDialog widget. Matrix 1 row `FormDialog × A11y`
//! was `✗` pre-Phase-3.7.8; this card lifts it to `✓` via this
//! witness.
//!
//! Per Pitfall 8 from the P3.7.8 card spec: FormDialog publishes the
//! wrapper-level `AxRole::Dialog` only — per-field input roles (e.g.,
//! TextField) are owned by the form-field children.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! Option A landing per the spec §3.2: the AccessKit publishing
//! surface (`FormDialog::accessibility(role, name)` builder +
//! `Widget::accessibility()` opt-in impl) is **added in the same
//! commit** as this witness. Pre-P3.7.8, FormDialog had no AT
//! publication at all.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `form_dialog.rs::Widget::accessibility()` (the new
//!   `let role = self.accessibility_role?;` line) to `return None;`
//!   → the positive test panics on `.expect("accessibility builder
//!   was called → Some(node)")`.
//! - Revert the same impl to always return `Some(...)` (unconditional)
//!   → the negative test panics on `assert!(node.is_none(), ...)`.
//! - Revert the `is_modal: true` setter in the impl to default-false
//!   (i.e., drop the `..openapp_widget::AxState::default()` override
//!   for is_modal) → the `assert!(node.state.is_modal, ...)` panics.
//!
//! Each of the 3 production lines is individually load-bearing for
//! the D7×L3 cell per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

/// Minimal `FormFields` impl for the A11y witness. We do not need a
/// runtime/arena/main-thread harness — the AccessibilityNode shape is
/// a property of the FormDialog struct itself; no signal subscription
/// or arena interaction is required for the `Widget::accessibility()`
/// trait method to return its node.
struct TestFields {
    title: Signal<String>,
}

impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Title",
            FormFieldKind::text(self.title.clone()),
            true,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        if self.title.peek().trim().is_empty() {
            return Err(FormError::field(0, "title required"));
        }
        Ok(())
    }
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=FormDialog::accessibility() returns AccessibilityNode { role: AxRole::Dialog, state: AxState { is_modal: true, ... }, ... }
#[test]
fn form_dialog_publishes_accesskit_dialog_role_with_modal_flag() {
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            // Open: a closed modal is an inactive detached subtree (w4-07) and
            // publishes no node; the declared role / name fold is what is pinned.
            let visible = Signal::new(true);
            let title_signal = Signal::new(String::new());
            let fields = TestFields {
                title: title_signal,
            };
            let fd = || {
                FormDialog::new(visible, fields)
                    .accessibility_role(AxRole::Dialog)
                    .accessibility_label("Add Item")
            };
            let node = crate::common::published_root_node(fd)
                .expect("accessibility builder was called → Some(node)");
            assert_eq!(
                node.role,
                AxRole::Dialog,
                "P3.7.8 — FormDialog::accessibility(AxRole::Dialog, ...) must \
                 publish AccessibilityNode with role = AxRole::Dialog (per \
                 Pitfall 8: wrapper-level role only; per-field roles owned by \
                 children). Got role = {role:?}.",
                role = node.role,
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Add Item"),
                "P3.7.8 — Some(name) must propagate verbatim onto \
                 AccessibilityNode.name. Got name = {name:?}.",
                name = node.name,
            );
            assert!(
                node.value.is_none(),
                "P3.7.8 — FormDialog AccessibilityNode.value must be None \
                 (dialog wrapper has no AT value; per-field values are \
                 owned by children). Got value = {value:?}.",
                value = node.value,
            );
            assert!(
                node.state.is_modal,
                "**P3.7.8 FormDialog × A11y modal-flag witness failed.** \
                 FormDialog is a modal-presentation carrier per ARCH §9; \
                 `Widget::accessibility()` MUST set `state.is_modal = true` \
                 so AT clients confine focus traversal to the dialog's \
                 subtree per the AccessKit modal-flag semantic. Got \
                 state.is_modal = {is_modal}.",
                is_modal = node.state.is_modal,
            );
            // Non-modal-flag fields default to neutral.
            assert!(
                !node.state.disabled,
                "FormDialog has no disabled semantic at the wrapper level"
            );
            assert!(
                !node.state.focused,
                "FormDialog focus is a per-child property; wrapper-level \
                 state.focused defaults to false"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=FormDialog::accessibility() returns None only when the .accessibility(role, name) builder was NOT called AND the title is empty — name-from-content shape (G14 sweep) per crates/openapp-widgets/src/form_dialog.rs
//
// G14 re-derivation: the old pin asserted "no builder → None" (the opt-in
// contract). Under name-from-content the contract is "no builder AND no
// title → None; a titled form dialog names itself". Re-derived, not deleted.
#[test]
fn form_dialog_publishes_no_accesskit_node_when_untitled_and_builder_not_called() {
    openapp_text::install_default_text_model_registry_factory();
    let scope = openapp_signals::SignalScope::new();
    scope.run(|| {
        let visible = Signal::new(false);
        let title_signal = Signal::new(String::new());
        let fields = TestFields {
            title: title_signal,
        };
        let fd = openapp_widget::build_arena::detached_build({
            let visible = visible.clone();
            || FormDialog::new(visible, fields)
        });
        let node = <FormDialog<TestFields> as Widget>::accessibility(&fd);
        assert!(
            node.is_none(),
            "G14 — `FormDialog::new(...)` without `.accessibility(...)` \
             and without a title has nothing to name — \
             Widget::accessibility() must return None. Got Some({node:?}).",
        );
        // name-from-content: the same builder-less form dialog WITH a
        // title now names + publishes itself (G14 sweep).
        let titled = openapp_widget::build_arena::detached_build(|| {
            FormDialog::new(
                visible,
                TestFields {
                    title: Signal::new(String::new()),
                },
            )
            .title("New Contact")
        });
        let tnode = <FormDialog<TestFields> as Widget>::accessibility(&titled)
            .expect("G14 — a titled FormDialog names itself with no a11y builder");
        assert_eq!(tnode.name.as_deref(), Some("New Contact"));
        assert_eq!(tnode.role, AxRole::Dialog, "natural default role");
        assert!(tnode.state.is_modal, "modal-flag carry unchanged");
    });
}
