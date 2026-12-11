//! **P3.7.30a — Toolbar × A11y Matrix-1 closure (Phase-4-widget fold).**
//!
//! Pins the AccessKit `Toolbar` role + opt-in shape for the `Toolbar`
//! widget. Matrix 1 row 78 (Toolbar × A11y) was `✗ [P3.7-PHASE4-FOLD-GAP-A]`
//! pre-P3.7.30a; this card lifts it to `✓` via this witness per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.1.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD `d7626a1` — `crates/openapp-widgets/src/toolbar.rs`
//! already houses both
//!
//! - the `Toolbar::accessibility(role, name)` opt-in builder (lines
//!   332-340), AND
//! - the `Widget::accessibility()` impl (lines 1050-1058) that returns
//!   `Some(AccessibilityNode { role, name, value: None, state:
//!   AxState::default() })` IFF the builder was previously called.
//!
//! Design intent (canonical per WIDGETS.md §33 + ARCH §12) matches
//! production exactly; this witness lands GREEN-on-landing per the
//! Phase 3.7 D1 BINDING for Wave C coverage tests. The audit's
//! `P3.7-PHASE4-FOLD-GAP-A` footnote was authored before P4.23 wired
//! the impl — the gap is test-only, not production.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `toolbar.rs:1051` (`let role = self.accessibility_role?;`)
//!   → `return None;` flips
//!   `toolbar_publishes_accesskit_toolbar_role_when_accessibility_builder_called`
//!   RED at the `.expect("accessibility builder was called → Some(node)")`
//!   call site.
//! - Revert `toolbar.rs:1051` to always return
//!   `Some(AccessibilityNode { role: AxRole::Toolbar, .. })` (i.e.,
//!   make the surface non-opt-in) flips
//!   `toolbar_publishes_no_accesskit_node_when_accessibility_builder_not_called`
//!   RED at the `assert!(node.is_none(), ...)` line.
//!
//! Both halves of the opt-in contract are load-bearing in
//! cell `Matrix-1 × A11y-Toolbar` per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::{AxRole, AxState};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::Toolbar;

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Toolbar; kind=mechanism-witness; mechanism=Toolbar::accessibility() returns AccessibilityNode { role: AxRole::Toolbar, name, value: None, state: AxState::default() } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/toolbar.rs:1050-1058
#[test]
fn toolbar_publishes_accesskit_toolbar_role_when_accessibility_builder_called() {
    crate::common::on_main(|| {
        let tb = Toolbar::new()
            .accessibility_role(AxRole::Toolbar)
            .accessibility_label("Main toolbar");
        // Use fully-qualified syntax to disambiguate from
        // `Toolbar::accessibility(role, name)` builder. The trait-method
        // path `crate::common::published_root_node(|| tb)` resolves to the
        // `Widget::accessibility(&self) -> Option<AccessibilityNode>`
        // signature unambiguously (mirrors the P3.7.5-A Button pattern).
        let node = crate::common::published_root_node(|| tb)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Toolbar,
            "P3.7.30a — Toolbar::accessibility(AxRole::Toolbar, ...) must \
             publish AccessibilityNode with role = AxRole::Toolbar (HIG-canonical \
             toolbar landmark role; AxRole::Toolbar maps to accesskit::Role::Toolbar \
             per openapp-a11y/src/lib.rs:264). Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Main toolbar"),
            "P3.7.30a — Some(name) must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            node.value.is_none(),
            "P3.7.30a — Toolbar AccessibilityNode.value must be None (a \
             toolbar has no AT value in v0.1; value is reserved for \
             TextField / NumberField / Slider). Got value = {value:?}.",
            value = node.value,
        );
        let default_state = AxState::default();
        assert_eq!(
            node.state.disabled, default_state.disabled,
            "P3.7.30a — Toolbar publishes state.disabled = false (Toolbar \
             itself is a non-interactive container; disabled state belongs \
             to child buttons per the Toolbar paint body's per-child \
             pseudo-state read at toolbar.rs:843-845)."
        );
        assert_eq!(
            node.state.focused, default_state.focused,
            "P3.7.30a — Widget::accessibility() does NOT publish focus on \
             the per-Node level (focus is a TreeUpdate-level property per \
             openapp-a11y::lib.rs §Focus handling). state.focused must \
             default to false."
        );
        assert_eq!(
            node.state.selected, default_state.selected,
            "P3.7.30a — Toolbar has no selectable semantic; state.selected \
             must default to false."
        );
        assert!(
            node.state.expanded.is_none(),
            "P3.7.30a — Toolbar has no expandable semantic (DisclosureGroup does); \
             state.expanded must default to None."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Toolbar; kind=mechanism-witness; mechanism=Toolbar::accessibility() returns None when the .accessibility(role, name) builder was NOT called — opt-in shape per crates/openapp-widgets/src/toolbar.rs:1051
#[test]
fn toolbar_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    let tb = Toolbar::new();
    let node = <Toolbar as Widget>::accessibility(&tb);
    assert!(
        node.is_none(),
        "P3.7.30a — `Toolbar::new()` without `.accessibility(...)` \
         must return None from Widget::accessibility() (opt-in shape \
         mirroring Button / Divider / Badge from P3.7.5-A / P3.7.9-B). \
         Got Some({node:?}).",
    );
}
