//! **P3.7.7 — Sidebar × A11y Matrix-1 closure (T3).**
//!
//! Pins the AccessKit role + opt-in shape for the Sidebar widget.
//! Matrix 1 row `Sidebar × A11y` was `✗` pre-Phase-3.7; the P3.7.7
//! closure (per `docs/build/phase3.7/p3-7-7-container-sidebar-
//! selectablerow-matrix1-closure.md` §3.2) lifts it to `✓` via this
//! witness.
//!
//! # Maker-honesty disclosure — role choice
//!
//! The spec §1 + §3 referenced `AxRole::NavigationGroup` as the
//! "intended canonical role for app sidebars." Inspection of
//! `crates/openapp-a11y/src/lib.rs:86-118` confirms the v0.1
//! `AxRole` enum is closed and does NOT ship a `NavigationGroup` /
//! `NavigationRegion` / `Navigation` variant — only `Generic`
//! covers structural / layout-only containers that lack a more-
//! specific landmark role. Per the maker-honesty pre-discovered
//! known-good call in the task brief, T3 uses [`AxRole::Generic`]
//! (which maps to `accesskit::Role::GenericContainer` per
//! `ax_role_to_accesskit` in `openapp-a11y/src/lib.rs:163-180`).
//! v0.2 enriches the enum with the navigation-landmark variants.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! P3.7.7 is the Option A landing per the spec §3.2 decision record:
//! the `Sidebar::accessibility(role, name)` builder + the
//! `Widget::accessibility()` opt-in impl land in the SAME atomic
//! commit as this witness. Per the Wave C GREEN-on-landing precedent
//! established by C1 (Button), C5 (Divider), C2 (TextField+TextArea),
//! the witness asserts the design intent — production + tests land
//! atomically.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `sidebar.rs::Widget::accessibility()` (the new
//!   `let role = self.accessibility_role?;` line) to `return None;`
//!   → `sidebar_publishes_accesskit_generic_role_when_opted_in`
//!   panics on `.expect("accessibility builder was called → Some(node)")`.
//! - Revert the impl to always return `Some(...)` (unconditional)
//!   → `sidebar_publishes_no_accesskit_node_when_accessibility_builder_not_called`
//!   panics on `assert!(node.is_none(), ...)`.
//!
//! Each production line is individually load-bearing for the D7×L3
//! cell per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{sidebar, Sidebar};

// ─── Minimal inline content for sidebar — text leaf ─────────────────────
//
// `Sidebar<W>` requires a content widget; the simplest stand-in is the
// crate's `text(...)` leaf, which has no signal subscriptions of its
// own and is cheap to construct.

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Sidebar::accessibility() returns AccessibilityNode { role: AxRole::Generic, name, value: None, state: default } when accessibility(role, name) builder was called — opt-in shape mirroring Button per crates/openapp-widgets/src/sidebar.rs Widget::accessibility impl
#[test]
fn sidebar_publishes_accesskit_generic_role_when_opted_in() {
    crate::common::on_main(|| {
        let sb = || {
            sidebar(openapp_widgets::text("content"))
                .accessibility_role(AxRole::Generic)
                .accessibility_label("Main Sidebar")
        };
        // The node AS PUBLISHED (w5-160: the declared role / name are folded in
        // by the runtime).
        let node = crate::common::published_root_node(sb)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Generic,
            "P3.7.7 T3 — Sidebar::accessibility(AxRole::Generic, ...) must \
             publish AccessibilityNode with role = AxRole::Generic. Got \
             role = {role:?}. (Maker-honesty disclosure: AxRole::NavigationGroup \
             does NOT exist in the v0.1 closed AxRole enum per \
             openapp-a11y/src/lib.rs:86-118; Generic is the v0.1 canonical \
             choice.)",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Main Sidebar"),
            "P3.7.7 T3 — Some(name) must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            node.value.is_none(),
            "P3.7.7 T3 — Sidebar AccessibilityNode.value must be None (a \
             navigation container has no AT value). Got value = {value:?}.",
            value = node.value,
        );
        assert!(
            !node.state.disabled,
            "P3.7.7 T3 — default Sidebar must publish state.disabled = false",
        );
        assert!(
            !node.state.selected,
            "P3.7.7 T3 — Sidebar has no selected semantic at the widget \
             level (its children carry selected); state.selected must \
             default to false",
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Sidebar::accessibility(role, None) propagates None onto AccessibilityNode.name verbatim
#[test]
fn sidebar_propagates_no_name_when_passed_none() {
    crate::common::on_main(|| {
        let sb = || sidebar(openapp_widgets::text("content")).accessibility_role(AxRole::Generic);
        let node = crate::common::published_root_node(sb).expect("opted-in Sidebar → Some(node)");
        assert_eq!(node.role, AxRole::Generic);
        assert!(
            node.name.is_none(),
            "P3.7.7 T3 — passing `None` for the optional name must \
             propagate to AccessibilityNode.name = None. Got name = \
             {name:?}.",
            name = node.name,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Sidebar::accessibility() returns None when accessibility builder was NOT called — opt-in shape per spec §3.2 + the canonical Wave C pattern
#[test]
fn sidebar_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    // Construct a Sidebar WITHOUT calling .accessibility(...) —
    // Widget::accessibility() must return None (the framework default;
    // Sidebar is skipped from the AT tree until the user opts in).
    let sb =
        openapp_widget::build_arena::detached_build(|| sidebar(openapp_widgets::text("content")));
    type Leaf = openapp_widgets::Text;
    let node = <Sidebar<Leaf> as Widget>::accessibility(&sb);
    assert!(
        node.is_none(),
        "P3.7.7 T3 — `sidebar(content)` without `.accessibility(...)` \
         must return None from Widget::accessibility() (opt-in shape \
         mirroring Button + Divider). Got Some({node:?}).",
    );
}
