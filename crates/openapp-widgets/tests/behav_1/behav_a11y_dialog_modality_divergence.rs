//! **a11y-airtight (widget-role-state) — Dialog vs ModalDialog modality.**
//!
//! The base `Dialog` is genuinely NON-modal (no scrim, no `FocusScopeId`, the
//! underlying tree stays interactive); `ModalDialog` traps focus. A published
//! `is_modal` tells AT clients whether to confine focus traversal to the dialog
//! subtree — so a non-modal `Dialog` announcing `is_modal: true` (the pre-fix
//! hard-coded constant) misleads the AT into hiding UI the user CAN reach.
//!
//! This witness rounds BOTH producers through the real translator and asserts
//! the modal flag DIVERGES on the resulting `accesskit::Node` — a band-aid that
//! hard-codes `is_modal` to a single constant (either value) fails one arm.
//!
//! AP#18: reverting `Dialog::accessibility`'s `is_modal: false` back to `true`
//! collapses the divergence → the `!dialog.is_modal()` arm re-REDs.

#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{spacer, Dialog, ModalDialog};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn round_trip<W: Widget>(w: &W) -> accesskit::Node {
    ax_node_to_accesskit(
        &w.accessibility()
            .expect("producer must publish a node (builder was called)"),
    )
}

#[test]
fn non_modal_dialog_and_modal_dialog_diverge_on_the_modal_flag() {
    on_main(|| {
        // A named base Dialog — non-modal.
        let d: Dialog = openapp_widget::build_arena::detached_build(|| {
            Dialog::new(spacer())
                .accessibility_role(AxRole::Dialog)
                .accessibility_label("Inspector")
        });
        let dialog_ak = round_trip(&d);

        // A named ModalDialog — modal (traps focus).
        let md: ModalDialog = openapp_widget::build_arena::detached_build(|| {
            ModalDialog::new(Signal::new(true), spacer())
                .accessibility_role(AxRole::Dialog)
                .accessibility_label("Confirm")
        });
        let modal_ak = round_trip(&md);

        assert!(
            !dialog_ak.is_modal(),
            "a base (non-modal) Dialog must translate to is_modal == false — \
             announcing modal would hide the reachable UI (AP#18: reverting the \
             `is_modal: false` setter re-REDs)."
        );
        assert!(
            modal_ak.is_modal(),
            "a ModalDialog must translate to is_modal == true (it traps focus)."
        );
    });
}
