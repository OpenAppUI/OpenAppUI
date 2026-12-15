//! **P3.7.8 — ModalDialog × A11y Matrix-1 closure (T3).**
//!
//! Pins the AccessKit modal-flag for ModalDialog. Matrix 1 row
//! `ModalDialog × A11y` was `✗` pre-Phase-3.7.8; this card lifts it
//! to `✓` via this witness.
//!
//! ModalDialog is structurally the modal-presentation carrier (scrim
//! + focus-trap + dismiss policies per WIDGETS.md §22); per ARCH §9
//!   it's the canonical modal-flag publisher in the framework.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! Option A landing per the spec §3.2: the AccessKit publishing
//! surface (`ModalDialog::accessibility(role, name)` builder +
//! `Widget::accessibility()` opt-in impl) is **added in the same
//! commit** as this witness.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `dialog.rs::ModalDialog::Widget::accessibility()` (the
//!   new `let role = self.accessibility_role?;` line) to `return
//!   None;` → the positive test panics on `.expect(...)`.
//! - Revert to unconditional `Some(...)` → negative test panics on
//!   `assert!(node.is_none(), ...)`.
//! - Revert the `is_modal: true` setter → the `assert!(node.state.is_modal)`
//!   panics.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{spacer, ModalDialog};

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ModalDialog::accessibility() returns AccessibilityNode { role: AxRole::Dialog, state: AxState { is_modal: true, ... }, ... } — scrim is the modal-layer carrier
#[test]
fn modal_dialog_publishes_accesskit_dialog_role_with_modal_flag() {
    crate::common::on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            // The placeholder content (Spacer) is sufficient: the dialog's
            // node does not read its content or actions. Read AS PUBLISHED
            // (w5-160: the declared role / name are folded in by the runtime).
            let node = crate::common::published_root_node(move || {
                ModalDialog::new(visible, spacer())
                    .accessibility_role(AxRole::Dialog)
                    .accessibility_label("Confirm")
            })
            .expect("accessibility builder was called → Some(node)");
            assert_eq!(
                node.role,
                AxRole::Dialog,
                "P3.7.8 — ModalDialog::accessibility(AxRole::Dialog, ...) \
                 must publish AccessibilityNode with role = AxRole::Dialog. \
                 Got role = {role:?}.",
                role = node.role,
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Confirm"),
                "P3.7.8 — Some(name) must propagate verbatim onto \
                 AccessibilityNode.name. Got name = {name:?}.",
                name = node.name,
            );
            assert!(
                node.state.is_modal,
                "**P3.7.8 ModalDialog × A11y modal-flag witness failed.** \
                 ModalDialog is the canonical modal-presentation carrier \
                 per ARCH §9 + WIDGETS.md §22 (scrim + focus-trap + \
                 dismiss policies); `Widget::accessibility()` MUST set \
                 `state.is_modal = true`. Got state.is_modal = {is_modal}.",
                is_modal = node.state.is_modal,
            );
            assert!(
                node.value.is_none(),
                "ModalDialog AccessibilityNode.value must be None"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ModalDialog::accessibility() returns None only when the .accessibility(role, name) builder was NOT called AND the title is empty — name-from-content shape (G14 sweep) per crates/openapp-widgets/src/dialog.rs
//
// G14 re-derivation: the old pin asserted "no builder → None" (the opt-in
// contract). Under name-from-content the contract is "no builder AND no
// title → None; a titled modal names itself". Re-derived, not deleted.
#[test]
fn modal_dialog_publishes_no_accesskit_node_when_untitled_and_builder_not_called() {
    let scope = openapp_signals::SignalScope::new();
    scope.run(|| {
        let visible = Signal::new(false);
        let md: ModalDialog = openapp_widget::build_arena::detached_build({
            let visible = visible.clone();
            || ModalDialog::new(visible, spacer())
        });
        let node = <ModalDialog as Widget>::accessibility(&md);
        assert!(
            node.is_none(),
            "G14 — `ModalDialog::new(...)` without `.accessibility(...)` \
             and without a title has nothing to name — \
             Widget::accessibility() must return None. Got Some({node:?}).",
        );
        // name-from-content: the same builder-less modal WITH a title now
        // names + publishes itself (G14 sweep).
        let titled: ModalDialog = openapp_widget::build_arena::detached_build(|| {
            ModalDialog::new(visible, spacer()).title("Confirm")
        });
        let tnode = <ModalDialog as Widget>::accessibility(&titled)
            .expect("G14 — a titled ModalDialog names itself with no a11y builder");
        assert_eq!(tnode.name.as_deref(), Some("Confirm"));
        assert_eq!(tnode.role, AxRole::Dialog, "natural default role");
        assert!(tnode.state.is_modal, "modal-flag carry unchanged");
    });
}
