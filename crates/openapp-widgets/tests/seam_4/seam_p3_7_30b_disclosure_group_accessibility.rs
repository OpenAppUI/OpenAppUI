//! **P3.7.30b — DisclosureGroup × A11y Matrix-1 closure (Widget #85 of Matrix 1).**
//!
//! Pins the AccessKit role + opt-in shape + `state.expanded` publish
//! for the [`DisclosureGroup`] widget per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.2.
//!
//! Matrix 1 row `DisclosureGroup × A11y` was `✗ [P3.7-PHASE4-FOLD-GAP-G]`
//! pre-P3.7.30b; this witness flips the cell to `✓ 1 [P3.7.30b-D]`.
//!
//! # AxRole deviation (per P3.7.30 §4 Pitfall #1 + AP#15)
//!
//! The card's "expected AxRole" column cited
//! `AxRole::DisclosureTriangle` (header) + `.expanded` state. The
//! production [`openapp_a11y::AxRole`] enum at
//! `crates/openapp-a11y/src/lib.rs:91-154` does NOT carry a
//! `DisclosureTriangle` variant. DisclosureGroup's production
//! docstring at `crates/openapp-widgets/src/disclosure_group.rs:145-148`
//! recommends `AxRole::Generic` — "the load-bearing AT signal is the
//! `state.expanded` flag (AccessKit's `set_expanded(bool)` mapping is
//! already wired through `ax_node_to_accesskit`)". This witness asserts
//! the `AxRole::Generic` shape; the `DisclosureTriangle` citation
//! resolves to the closest available variant (`Generic`) + the
//! load-bearing `state.expanded` flag is the real semantic AT
//! consumers read. Per the audit footnote
//! `[P3.7-PHASE4-FOLD-GAP-G]`: "Follow-on candidate:
//! `Widget::accessibility()` returning `Some(AccessibilityNode { role:
//! AxRole::Group, state: AxState { expanded: expanded.peek(), .. } })`
//! — `AxState.expanded` is a binding contract" — production landed
//! `Generic` instead of the absent `Group`, but the binding contract
//! is the `state.expanded` field, which IS published.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD: `crates/openapp-widgets/src/disclosure_group.rs`
//! houses both
//! - the `DisclosureGroup::accessibility(role, name)` builder (lines 177-185), AND
//! - the `Widget::accessibility()` opt-in impl (lines 553-565) that
//!   returns `Some(AccessibilityNode { role, name, value: None,
//!   state: AxState { expanded: Some(self.expanded.peek()), .. } })`
//!   IFF the builder was previously called.
//!
//! GREEN-on-landing expected.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert the `accessibility()` gate to `return None;` →
//!   expanded/collapsed tests panic at `.expect(...)`.
//! - Revert the gate to always return `Some(node)` (publish even for a
//!   truly-empty disclosure) → the negative test's empty-disclosure arm
//!   panics at `assert!(node.is_none(), ...)`.
//! - Revert `expanded: Some(self.expanded.peek())` to `expanded: None` →
//!   both expanded/collapsed witnesses panic at the `state.expanded`
//!   `assert_eq!`.
//!
//! **GAPS G14j re-derivation:** the original third arm pinned the v0.1
//! opt-in shape (`plain → None` even WITH a header label). The G14j
//! name-from-content flip deliberately changed that default — a labeled
//! plain disclosure now names itself from its header `label` (natural role
//! `AxRole::Button`, `state.expanded` unchanged); only a truly-EMPTY
//! disclosure (no builder, no named icon, empty label) publishes `None`.
//! The arm is re-derived (not deleted) below.
//!
//! All three arms are load-bearing in cell
//! `Matrix-1 × A11y × DisclosureGroup` per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::DisclosureGroup;

// SEAM-WITNESS-DIAGNOSTIC: builder-shape opt-in pin — asserts `DisclosureGroup::accessibility(role, name)` builder + `Widget::accessibility()` publish path, including `state.expanded = Some(self.expanded.peek())`. No env-var revert applies (builder-called vs not-called code paths are constructor-shape, not runtime-gated). Load-bearing per AP#18 — see module rustdoc.
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-DisclosureGroup; kind=mechanism-witness; mechanism=DisclosureGroup::accessibility() returns AccessibilityNode { role: AxRole::Generic (production-recommended — spec-cited DisclosureTriangle is absent from the AxRole enum), name, value: None, state.expanded = Some(expanded.peek()) } when accessibility(role, name) builder was called AND expanded == false — per crates/openapp-widgets/src/disclosure_group.rs:553-565
#[test]
fn disclosure_group_publishes_collapsed_state_when_signal_is_false() {
    crate::common::on_main(|| {
        let expanded = Signal::new(false);
        let dg = DisclosureGroup::new("Advanced filters", expanded)
            .accessibility_role(AxRole::Generic)
            .accessibility_label("Advanced filters");
        let node = crate::common::published_root_node(|| dg)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Generic,
            "P3.7.30b — DisclosureGroup::accessibility(AxRole::Generic, \
             ...) must publish AccessibilityNode with role = AxRole::Generic \
             (production-recommended; the load-bearing semantic is \
             state.expanded, not the role variant). Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Advanced filters"),
            "P3.7.30b — Some(name) must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert_eq!(
            node.state.expanded,
            Some(false),
            "P3.7.30b — DisclosureGroup bound to `Signal::new(false)` must \
             publish state.expanded = Some(false). This is the load-bearing \
             AT semantic — AccessKit's set_expanded(bool) consumes this \
             flag so screen readers announce collapsed/expanded. Got \
             expanded = {got:?}.",
            got = node.state.expanded,
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: signal-bound state-propagation pin — asserts bound `Signal::new(true)` propagates into `AxState.expanded = Some(true)` via the `expanded.peek()` read. No env-var revert applies (the assertion is over signal-binding-shape, not a runtime-gated branch).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-DisclosureGroup; kind=mechanism-witness; mechanism=DisclosureGroup::accessibility() publishes state.expanded = Some(true) when bound expanded signal == true — per crates/openapp-widgets/src/disclosure_group.rs:556
#[test]
fn disclosure_group_publishes_expanded_state_when_signal_is_true() {
    crate::common::on_main(|| {
        let expanded = Signal::new(true);
        let dg = DisclosureGroup::new("Advanced filters", expanded)
            .accessibility_role(AxRole::Generic)
            .accessibility_label("Advanced filters");
        let node = crate::common::published_root_node(|| dg)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.state.expanded,
            Some(true),
            "P3.7.30b — DisclosureGroup bound to `Signal::new(true)` must \
             publish state.expanded = Some(true). The expanded flag drives \
             the AT 'expanded' announcement per the AccessKit \
             set_expanded(bool) mapping. Got expanded = {got:?}.",
            got = node.state.expanded,
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: G14j re-derived default-publish pin — a labeled plain disclosure names itself from its header label (name-from-content, mirroring the flipped Chip + Button defaults); a truly-EMPTY disclosure still returns `None`. No env-var revert applies (constructor-shape pin).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-DisclosureGroup; kind=mechanism-witness; mechanism=DisclosureGroup::accessibility() without the .accessibility(role, name) builder publishes Some(node) named from the header label with the natural AxRole::Button + state.expanded, and returns None only when there is no name source at all — G14j name-from-content shape per crates/openapp-widgets/src/disclosure_group.rs `fn accessibility`
#[test]
fn disclosure_group_without_builder_names_itself_from_label_and_empty_stays_none() {
    let expanded = Signal::new(false);
    let dg = DisclosureGroup::new("Advanced filters", expanded);
    let node = <DisclosureGroup as Widget>::accessibility(&dg).expect(
        "G14j — a labeled plain disclosure publishes by default \
         (name-from-content mirroring Chip + Button)",
    );
    assert_eq!(
        node.name.as_deref(),
        Some("Advanced filters"),
        "G14j — the header label is the accessible name when no builder ran. \
         Got name = {name:?}.",
        name = node.name,
    );
    assert_eq!(
        node.role,
        AxRole::Button,
        "G14j — the natural default role for a disclosure is AxRole::Button \
         (an expandable button). Got role = {role:?}.",
        role = node.role,
    );
    assert_eq!(
        node.state.expanded,
        Some(false),
        "G14j — the load-bearing state.expanded flag must survive the \
         default-publish flip. Got expanded = {got:?}.",
        got = node.state.expanded,
    );
    // The None gate did not vanish — it moved to truly-empty: no builder, no
    // named icon, empty header label → nothing to name → None.
    let empty = DisclosureGroup::new("", Signal::new(false));
    let empty_node = <DisclosureGroup as Widget>::accessibility(&empty);
    assert!(
        empty_node.is_none(),
        "G14j — a truly-empty disclosure (no builder, no named icon, empty \
         label) must still return None from Widget::accessibility(). \
         Got Some({empty_node:?}).",
    );
}
