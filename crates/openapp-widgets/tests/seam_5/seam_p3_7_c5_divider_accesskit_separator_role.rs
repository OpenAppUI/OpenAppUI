//! **P3.7.9 — Divider × A11y Matrix-1 closure (T4).**
//!
//! Pins the AccessKit `Separator` role + opt-in shape for the Divider
//! widget. Matrix 1 row "Divider × A11y" was `—` pre-Phase-3.7; the
//! P3.7.9 closure (per `docs/build/phase3.7/p3-7-9-layout-primitives-
//! matrix1-closure.md` §2 + §3.1) lifts it to `✓` via this witness.
//!
//! # AP#15 disposition
//!
//! GREEN-on-landing per Phase 3.7 D1. The `Divider::accessibility(role,
//! name)` builder + the `Widget::accessibility()` impl land in the same
//! atomic commit (Option A per the card §3.2 recommendation); this test
//! lands GREEN at landing time.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `Divider::accessibility(...)` → `accessibility_role` field
//! → `Widget::accessibility()` body → the first test's
//! `.expect("accessibility builder was called → Some(node)")` panics
//! (the impl returns `None` because the field is `None`); the second
//! test stays GREEN under that revert (it pins the default-`None`
//! invariant). Together they pin BOTH halves of the opt-in shape.
//!
//! # Opt-in vs opt-out
//!
//! Mirrors `Button::accessibility` — opt-in, returning `None` until
//! `.accessibility(role, name)` is called. Card §3.2 recommends opt-in
//! "for consistency with the Wave C pattern (C1, C2, C3, C4 all
//! opt-in)."

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{divider, divider_horizontal, divider_vertical, Divider};

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Divider::accessibility() returns AccessibilityNode { role: AxRole::Separator, ... } when accessibility(role, name) builder was called
#[test]
fn divider_publishes_accesskit_separator_role_when_opted_in() {
    crate::common::on_main(|| {
        let d = divider_horizontal().accessibility_role(AxRole::Separator);
        // Use fully-qualified syntax to disambiguate from
        // `Divider::accessibility(role, name)` builder. The trait-method
        // path `crate::common::published_root_node(|| d)` resolves to the
        // `Widget::accessibility(&self) -> Option<AccessibilityNode>`
        // signature unambiguously.
        let node = crate::common::published_root_node(|| d)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Separator,
            "P3.7.9 — Divider::accessibility(AxRole::Separator, None) must \
             produce an AccessibilityNode with role = AxRole::Separator. \
             Got role = {role:?}.",
            role = node.role,
        );
        assert!(
            node.name.is_none(),
            "P3.7.9 — passing `None` for the optional name must propagate \
             to AccessibilityNode.name = None. Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            node.value.is_none(),
            "P3.7.9 — Divider AccessibilityNode.value must be None (a \
             separator has no AT value). Got value = {value:?}.",
            value = node.value,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Divider::accessibility(role, Some(name)) propagates the accessible name onto AccessibilityNode.name
#[test]
fn divider_propagates_accessible_name_when_provided() {
    crate::common::on_main(|| {
        let d = divider_vertical()
            .accessibility_role(AxRole::Separator)
            .accessibility_label("Sidebar splitter");
        let node = crate::common::published_root_node(|| d).expect("opted-in divider → Some(node)");
        assert_eq!(node.role, AxRole::Separator);
        assert_eq!(
            node.name.as_deref(),
            Some("Sidebar splitter"),
            "P3.7.9 — passing `Some(name)` must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Divider::accessibility() returns None when accessibility builder was NOT called — opt-in shape per card §3.2
#[test]
fn divider_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    // Three Divider construction surfaces — `divider()`,
    // `divider_horizontal()`, `divider_vertical()` — all default to the
    // opt-in-not-yet-called shape (matches `Button::new()` default).
    for (label, d) in [
        ("divider()", divider()),
        ("divider_horizontal()", divider_horizontal()),
        ("divider_vertical()", divider_vertical()),
    ] {
        let node = <Divider as Widget>::accessibility(&d);
        assert!(
            node.is_none(),
            "P3.7.9 — `{label}` without `.accessibility(...)` must \
             return None from Widget::accessibility() (opt-in shape \
             mirroring Button::accessibility). Got Some({node:?}).",
        );
    }
}
