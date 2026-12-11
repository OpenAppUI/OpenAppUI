//! **P3.7.30b — Breadcrumb × A11y Matrix-1 closure (Widget #84 of Matrix 1).**
//!
//! Pins the AccessKit `Navigation` role + opt-in shape for the
//! [`Breadcrumb<T>`] widget per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.2.
//!
//! Matrix 1 row `Breadcrumb × A11y` was `✗ [P3.7-PHASE4-FOLD-GAP-F]`
//! pre-P3.7.30b; this witness flips the cell to `✓ 1 [P3.7.30b-C]`.
//!
//! # Per-segment Link/Label publish — v0.1 deviation
//!
//! The card's "expected AxRole" column cited `AxRole::Navigation`
//! (container) + per-segment `AxRole::Link` (or `AxRole::Label` for
//! terminal segment). Production at
//! `crates/openapp-widgets/src/breadcrumb.rs:596-611` publishes ONLY
//! the Navigation container — per-segment children are NOT published
//! in v0.1. The breadcrumb's per-segment chrome is a list of
//! `(rect, label)` tuples inside `chip_bounds`, NOT child Widgets in
//! the arena; per-segment publish is explicitly documented as a
//! "P4.23-fix1 follow-on" at production line 600-601. Additionally,
//! the [`openapp_a11y::AxRole`] enum at
//! `crates/openapp-a11y/src/lib.rs:91-154` does NOT carry `Link` or
//! `Label` variants — per-segment publish would require new variants
//! before the test surface exists.
//!
//! This witness asserts the production shape: Navigation container
//! only. Per-segment publish is a real future ship-gate (filed under
//! the production-documented follow-on; not a P3.7.30b blocker per
//! AP#15 "tests assert design intent").
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD: `crates/openapp-widgets/src/breadcrumb.rs`
//! houses both
//! - the `Breadcrumb::accessibility(role, name)` builder (lines 283-291), AND
//! - the `Widget::accessibility()` opt-in impl (lines 596-611) that
//!   returns `Some(AccessibilityNode { role, name, value: None, state:
//!   AxState::default() })` IFF the builder was previously called.
//!
//! GREEN-on-landing expected.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `breadcrumb.rs:603` (`let role = self.accessibility_role?;`)
//!   to `return None;` → positive test panics at `.expect(...)`.
//! - Revert `breadcrumb.rs:603` to always return `Some(node)` (non-
//!   opt-in) → negative test panics at `assert!(node.is_none(), ...)`.
//!
//! Both arms are load-bearing in cell `Matrix-1 × A11y × Breadcrumb`
//! per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::Breadcrumb;

// SEAM-WITNESS-DIAGNOSTIC: builder-shape opt-in pin — asserts `Breadcrumb::accessibility(role, name)` builder + `Widget::accessibility()` publish path. No env-var revert applies (builder-called vs not-called code paths are constructor-shape, not runtime-gated). Load-bearing per AP#18 — see module rustdoc.
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Breadcrumb; kind=mechanism-witness; mechanism=Breadcrumb::accessibility() returns AccessibilityNode { role: AxRole::Navigation, name, value: None } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/breadcrumb.rs:596-611
#[test]
fn breadcrumb_publishes_accesskit_navigation_role_when_accessibility_builder_called() {
    crate::common::on_main(|| {
        let path: Signal<Vec<String>> =
            Signal::new(vec!["Home".into(), "Documents".into(), "Projects".into()]);
        let bc = Breadcrumb::new(path, |s: &String| s.clone())
            .accessibility_role(AxRole::Navigation)
            .accessibility_label("breadcrumb");
        let node = crate::common::published_root_node(|| bc)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Navigation,
            "P3.7.30b — Breadcrumb::accessibility(AxRole::Navigation, ...) \
             must publish AccessibilityNode with role = AxRole::Navigation \
             (canonical breadcrumb landmark per AccessKit 0.18). \
             Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("breadcrumb"),
            "P3.7.30b — Some(name) must propagate verbatim onto \
             AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            node.value.is_none(),
            "P3.7.30b — Breadcrumb AccessibilityNode.value must be None — \
             a navigation landmark has no AT value (per-segment publish is \
             a P4.23-fix1 follow-on per breadcrumb.rs:600-601). Got value \
             = {value:?}.",
            value = node.value,
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: builder-shape opt-in pin — asserts the absence-of-builder negative branch returns `None`; no env-var revert applies (constructor-shape pin).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Breadcrumb; kind=mechanism-witness; mechanism=Breadcrumb::accessibility() returns None when the .accessibility(role, name) builder was NOT called — opt-in shape per crates/openapp-widgets/src/breadcrumb.rs:603
#[test]
fn breadcrumb_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    let path: Signal<Vec<String>> = Signal::new(vec!["Home".into()]);
    let bc = Breadcrumb::new(path, |s: &String| s.clone());
    let node = <Breadcrumb<String> as Widget>::accessibility(&bc);
    assert!(
        node.is_none(),
        "P3.7.30b — `Breadcrumb::new(...)` without `.accessibility(...)` \
         must return None from Widget::accessibility() (opt-in shape \
         mirroring Chip + Button). Got Some({node:?}).",
    );
}
