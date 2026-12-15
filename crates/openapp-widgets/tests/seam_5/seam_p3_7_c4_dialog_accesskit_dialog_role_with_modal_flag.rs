//! **P3.7.8 — Dialog × A11y Matrix-1 closure (T4).**
//!
//! Pins the AccessKit modal-flag for the Dialog family. Matrix 1 row
//! `Dialog × A11y` was `✗` pre-Phase-3.7.8; this card lifts it to `✓` via
//! this witness.
//!
//! # `is_modal: false` for a base (non-modal) `Dialog`
//!
//! Per the AccessKit modal-flag semantic (`accesskit-0.18/src/lib.rs:1453`),
//! `is_modal` is the boolean AT clients consume to confine focus traversal to
//! the dialog subtree. A base [`Dialog`] is genuinely NON-MODAL — it paints no
//! scrim, pushes no `FocusScopeId`, and leaves the underlying widget tree
//! interactive — so it publishes `is_modal: false`. Announcing `true` would
//! mislead the AT into hiding the rest of the UI the user can in fact still
//! reach (a11y-airtight, widget-role-state family). Only `ModalDialog` /
//! `FormDialog` (which push a focus-trap scope) publish `is_modal: true` — see
//! their own C4 witnesses.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `dialog.rs::Dialog::Widget::accessibility()`'s publish gate to
//!   `return None;` → the positive test panics on `.expect(...)`.
//! - Revert to unconditional `Some(...)` → the negative test panics on
//!   `assert!(node.is_none(), ...)`.
//! - Revert the `is_modal: false` setter back to `is_modal: true` → the
//!   `assert!(!node.state.is_modal)` pins panic.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{spacer, Dialog};

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Dialog::accessibility() returns AccessibilityNode { role: AxRole::Dialog, state: AxState { is_modal: false, ... } } — a base Dialog is non-modal (no scrim, no focus trap)
#[test]
fn dialog_publishes_accesskit_dialog_role_without_modal_flag() {
    crate::common::on_main(|| {
        // Dialog<C: Widget, A: Widget> — fix both type parameters via
        // Spacer (minimal-trait-bound widget). Dialog::new takes only
        // content; the actions Vec defaults to empty.
        let node = crate::common::published_root_node(|| {
            Dialog::new(spacer())
                .accessibility_role(AxRole::Dialog)
                .accessibility_label("About")
        })
        .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Dialog,
            "P3.7.8 — Dialog::accessibility(AxRole::Dialog, ...) must \
             publish AccessibilityNode with role = AxRole::Dialog. \
             Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("About"),
            "P3.7.8 — Some(name) must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            !node.state.is_modal,
            "**Dialog modality witness failed.** A base `Dialog` is non-modal \
             (paints no scrim, pushes no FocusScopeId, leaves the underlying tree \
             interactive), so `Widget::accessibility()` MUST publish \
             `state.is_modal = false` — announcing `true` would mislead the AT into \
             hiding the reachable UI. Got state.is_modal = {is_modal}.",
            is_modal = node.state.is_modal,
        );
        assert!(
            node.value.is_none(),
            "Dialog AccessibilityNode.value must be None"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Dialog::accessibility() returns None only when the .accessibility(role, name) builder was NOT called AND the title is empty — name-from-content shape (G14 sweep) per crates/openapp-widgets/src/dialog.rs
//
// G14 re-derivation: the old pin asserted "no builder → None" (the opt-in
// contract). Under name-from-content the contract is "no builder AND no
// title → None; a titled dialog names itself". Re-derived, not deleted.
#[test]
fn dialog_publishes_no_accesskit_node_when_untitled_and_builder_not_called() {
    let d: Dialog = openapp_widget::build_arena::detached_build(|| Dialog::new(spacer()));
    let node = <Dialog as Widget>::accessibility(&d);
    assert!(
        node.is_none(),
        "G14 — `Dialog::new(...)` without `.accessibility(...)` and \
         without a title has nothing to name — Widget::accessibility() \
         must return None. Got Some({node:?}).",
    );
    // name-from-content: the same builder-less dialog WITH a title now
    // names + publishes itself (G14 sweep).
    let titled: Dialog =
        openapp_widget::build_arena::detached_build(|| Dialog::new(spacer()).title("About"));
    let tnode = <Dialog as Widget>::accessibility(&titled)
        .expect("G14 — a titled Dialog names itself with no a11y builder");
    assert_eq!(tnode.name.as_deref(), Some("About"));
    assert_eq!(tnode.role, AxRole::Dialog, "natural default role");
    assert!(
        !tnode.state.is_modal,
        "a titled base Dialog is still non-modal (is_modal = false)"
    );
}
