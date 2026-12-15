//! **P3.7.5 — ButtonVariant × A11y Matrix-1 closure (T3).**
//!
//! Pins variant-independent AccessKit role publication. Matrix 1 row
//! `ButtonVariant × A11y` was `✗` pre-Phase-3.7; the P3.7.5 closure
//! (per `docs/build/phase3.7/p3-7-5-button-buttonvariant-matrix1-closure.md`
//! §2 + §3.1) lifts it to `✓` via this witness.
//!
//! # What this pins
//!
//! `.variant(...)` is a paint-layer choice per WIDGETS.md §2.
//! The AccessKit role published by `Widget::accessibility()` is
//! `AxRole::Button` for every variant per
//! `crates/openapp-widgets/src/button.rs:885-902` — the impl reads
//! `self.accessibility_role` (set via `.accessibility(role, name)`)
//! INDEPENDENTLY of `self.variant` (which only affects the paint
//! body). This file parametrically pins variant-independent
//! AccessKit role publication across all 4 variants.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Design intent (per ARCH §12 — AccessKit role expresses semantic
//! identity, NOT visual layer): variant choice MUST NOT alter the
//! AccessKit role. Production matches intent on main HEAD; this
//! witness lands GREEN-on-landing per Phase 3.7 D1 BINDING.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `button.rs:886` to branch on variant (e.g.,
//! `if self.variant == ButtonVariant::Toolbar { return None; }`
//! BEFORE the `let role = self.accessibility_role?;` line) → the
//! corresponding per-variant test panics on the `.expect(...)` of the
//! node. All 4 variants are individually load-bearing.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{Button, ButtonVariant};

fn variant_publishes_button_role_helper(variant: ButtonVariant, variant_label: &str) {
    let btn = Button::new("X")
        .variant(variant)
        .accessibility_role(AxRole::Button)
        .accessibility_label("X");
    let node = <Button as Widget>::accessibility(&btn).unwrap_or_else(|| {
        panic!(
            "P3.7.5 — ButtonVariant::{variant_label} with \
             `.accessibility_role(AxRole::Button).accessibility_label(\"X\")` builder must \
             publish Some(AccessibilityNode). Got None — variant choice \
             must not gate AccessKit publication."
        )
    });
    assert_eq!(
        node.role,
        AxRole::Button,
        "P3.7.5 — ButtonVariant::{variant_label} must publish \
         AxRole::Button — variant choice is paint-layer only per \
         WIDGETS.md §2; Widget::accessibility() reads \
         self.accessibility_role independently of self.variant per \
         button.rs:885-902. Got role = {role:?}.",
        role = node.role,
    );
    assert_eq!(
        node.name.as_deref(),
        Some("X"),
        "P3.7.5 — ButtonVariant::{variant_label} accessible name must \
         propagate verbatim regardless of variant. Got name = {name:?}.",
        name = node.name,
    );
    assert!(
        !node.state.disabled,
        "P3.7.5 — ButtonVariant::{variant_label} (constructed without \
         .disabled(true)) must publish state.disabled = false \
         regardless of variant. Got disabled = {disabled}.",
        disabled = node.state.disabled,
    );
}

/// Variant-parity of the disabled mirror's TRUE branch: a
/// `.disabled(true)` button MUST publish `state.disabled == true` for
/// EVERY variant. This is the complementary half of
/// `variant_publishes_button_role_helper` (which pins the FALSE
/// branch). `Widget::accessibility()` reads `self.is_disabled.get()`
/// into `AxState.disabled` at button.rs:993 INDEPENDENTLY of
/// `self.variant`, so dropping the mirror (`disabled: false`) flips
/// every variant RED here.
fn variant_publishes_disabled_state_true_helper(variant: ButtonVariant, variant_label: &str) {
    let btn = Button::new("X")
        .variant(variant)
        .disabled(true)
        .accessibility_role(AxRole::Button)
        .accessibility_label("X");
    let node = <Button as Widget>::accessibility(&btn).unwrap_or_else(|| {
        panic!(
            "P3.7.5 — ButtonVariant::{variant_label} with \
             `.accessibility_role(AxRole::Button).accessibility_label(\"X\")` builder must \
             publish Some(AccessibilityNode)."
        )
    });
    assert!(
        node.state.disabled,
        "P3.7.5 — ButtonVariant::{variant_label} constructed WITH \
         .disabled(true) must publish state.disabled = true — the \
         disabled mirror at button.rs:993 (`disabled: \
         self.is_disabled.get()`) folds is_disabled uniformly across \
         variants; variant choice is paint-layer only per WIDGETS.md \
         §2. Got disabled = {disabled}. If this fires, the mirror was \
         dropped to a constant `disabled: false`.",
        disabled = node.state.disabled,
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Primary publishes AxRole::Button regardless of paint-layer variant choice — Widget::accessibility() reads accessibility_role field independently of variant per crates/openapp-widgets/src/button.rs:885-902
#[test]
fn button_variant_primary_publishes_ax_role_button() {
    variant_publishes_button_role_helper(ButtonVariant::Primary, "Primary");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Secondary publishes AxRole::Button — variant-independent A11y role per crates/openapp-widgets/src/button.rs:885-902
#[test]
fn button_variant_secondary_publishes_ax_role_button() {
    variant_publishes_button_role_helper(ButtonVariant::Secondary, "Secondary");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Destructive publishes AxRole::Button — variant-independent A11y role per crates/openapp-widgets/src/button.rs:885-902
#[test]
fn button_variant_destructive_publishes_ax_role_button() {
    variant_publishes_button_role_helper(ButtonVariant::Destructive, "Destructive");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Toolbar publishes AxRole::Button — variant-independent A11y role per crates/openapp-widgets/src/button.rs:885-902
#[test]
fn button_variant_toolbar_publishes_ax_role_button() {
    variant_publishes_button_role_helper(ButtonVariant::Toolbar, "Toolbar");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Primary .disabled(true) publishes AxState.disabled==true — disabled-mirror TRUE branch is variant-independent per crates/openapp-widgets/src/button.rs:993
#[test]
fn button_variant_primary_disabled_publishes_state_disabled_true() {
    variant_publishes_disabled_state_true_helper(ButtonVariant::Primary, "Primary");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Secondary .disabled(true) publishes AxState.disabled==true — disabled-mirror TRUE branch is variant-independent per crates/openapp-widgets/src/button.rs:993
#[test]
fn button_variant_secondary_disabled_publishes_state_disabled_true() {
    variant_publishes_disabled_state_true_helper(ButtonVariant::Secondary, "Secondary");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Destructive .disabled(true) publishes AxState.disabled==true — disabled-mirror TRUE branch is variant-independent per crates/openapp-widgets/src/button.rs:993
#[test]
fn button_variant_destructive_disabled_publishes_state_disabled_true() {
    variant_publishes_disabled_state_true_helper(ButtonVariant::Destructive, "Destructive");
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ButtonVariant::Toolbar .disabled(true) publishes AxState.disabled==true — disabled-mirror TRUE branch is variant-independent per crates/openapp-widgets/src/button.rs:993
#[test]
fn button_variant_toolbar_disabled_publishes_state_disabled_true() {
    variant_publishes_disabled_state_true_helper(ButtonVariant::Toolbar, "Toolbar");
}
