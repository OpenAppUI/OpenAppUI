//! **P3.7.30b — ChipGroup × A11y Matrix-1 closure (Widget #83 of Matrix 1).**
//!
//! Pins the AccessKit role + opt-in shape for the [`ChipGroup<T>`]
//! container widget per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.2.
//!
//! Matrix 1 row `ChipGroup × A11y` was `✗ [P3.7-PHASE4-FOLD-GAP-E]`
//! pre-P3.7.30b; this witness flips the cell to `✓ 1 [P3.7.30b-B]`.
//!
//! # AxRole deviation (per P3.7.30 §4 Pitfall #1 + AP#15)
//!
//! The card's "expected AxRole" column cited `AxRole::Group`. The
//! production [`openapp_a11y::AxRole`] enum at
//! `crates/openapp-a11y/src/lib.rs:91-154` does NOT carry a `Group`
//! variant. ChipGroup's production docstring at
//! `crates/openapp-widgets/src/chip/group.rs:78-81` recommends
//! `AxRole::Generic` — "a chip group is a logical container; per-chip
//! role lives on the Chip widget itself". This witness asserts the
//! `AxRole::Generic` shape per the production recommendation; the
//! card's `Group` citation is the closest semantic from non-`openapp`
//! AccessKit vocabulary and resolves to `Generic` in v0.1 (mirrors
//! P3.7.7 Sidebar precedent: spec cited `NavigationRegion`,
//! production landed on `Generic`).
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD: `crates/openapp-widgets/src/chip/group.rs`
//! houses both
//! - the `ChipGroup::accessibility(role, name)` builder (lines 107-115), AND
//! - the `Widget::accessibility()` impl that, since the container-default
//!   flip, publishes `AxRole::Generic` BY DEFAULT (name = the explicit
//!   `.accessibility_label` / `.accessibility` override when set, else None).
//!
//! GREEN-on-landing expected.
//!
//! # AP#18 load-bearing analysis
//!
//! - Restore a `return None;` container gate in `group.rs` → BOTH the
//!   builder-set positive test AND the structural-default test panic at
//!   `.expect(...)` (an unbuilt ChipGroup now publishes its Generic node).
//!
//! Both arms are load-bearing in cell `Matrix-1 × A11y × ChipGroup` per AP#18.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;

use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{chip, ChipGroup};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime.
//
// The signals runtime is main-thread-pinned: its `OnceLock<ThreadId>` affinity
// sentinel (`runtime.rs`) tolerates exactly ONE thread per test binary, but
// `cargo test` spawns a fresh OS thread per `#[test]`. Both tests here mint
// `Signal`s, so whichever ran SECOND tripped the affinity assertion (the
// long-standing intermittent red of this binary under `cargo test`). Route
// every test body through a singleton worker thread — the canonical pattern
// from `openapp-signals/tests/auto_scope.rs`, reproduced via
// `openapp-i18n/tests/spec_p5i18n_locale_service_signal_switch.rs`. This is a
// HARNESS-thread detail only; it changes nothing about what the assertions
// observe.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any
/// panic back to the calling test thread so assert failures surface normally.
use openapp_widgets_testkit::on_main;

// SEAM-WITNESS-DIAGNOSTIC: builder-shape opt-in pin — asserts `ChipGroup::accessibility(role, name)` builder + `Widget::accessibility()` publish path. No env-var revert applies (builder-called vs not-called code paths are constructor-shape, not runtime-gated). Load-bearing per AP#18 — see module rustdoc.
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-ChipGroup; kind=mechanism-witness; mechanism=ChipGroup::accessibility() returns AccessibilityNode { role: AxRole::Generic (production-recommended — spec-cited Group is absent from the AxRole enum), name, value: None } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/chip/group.rs:340-348
#[test]
fn chip_group_publishes_accesskit_generic_role_when_accessibility_builder_called() {
    on_main(chip_group_publishes_accesskit_generic_role_when_accessibility_builder_called_body)
}

fn chip_group_publishes_accesskit_generic_role_when_accessibility_builder_called_body() {
    let items: Signal<Vec<String>> =
        Signal::new(vec!["work".into(), "urgent".into(), "review".into()]);
    let group = ChipGroup::new(items)
        .chip_builder(|t: &String| chip(t.clone()).removable(true))
        .accessibility_role(AxRole::Generic)
        .accessibility_label("filters");
    let node = crate::common::published_root_node(|| group)
        .expect("accessibility builder was called → Some(node)");
    assert_eq!(
        node.role,
        AxRole::Generic,
        "P3.7.30b — ChipGroup::accessibility(AxRole::Generic, ...) must \
         publish AccessibilityNode with role = AxRole::Generic (the \
         production-recommended container role; per-chip roles flow \
         through each Chip's own Widget::accessibility() impl). \
         Got role = {role:?}.",
        role = node.role,
    );
    assert_eq!(
        node.name.as_deref(),
        Some("filters"),
        "P3.7.30b — Some(name) must propagate verbatim onto \
         AccessibilityNode.name. Got name = {name:?}.",
        name = node.name,
    );
    assert!(
        node.value.is_none(),
        "P3.7.30b — ChipGroup AccessibilityNode.value must be None — \
         a container has no AT value. Got value = {value:?}.",
        value = node.value,
    );
}

// SEAM-WITNESS-DIAGNOSTIC: container-default flip — a ChipGroup with no builder STILL publishes its structural Generic grouping node (name None).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-ChipGroup; kind=mechanism-witness; mechanism=ChipGroup::accessibility() publishes AxRole::Generic BY DEFAULT (the container-default flip) — crates/openapp-widgets/src/chip/group.rs
#[test]
fn chip_group_publishes_structural_generic_node_by_default() {
    on_main(chip_group_publishes_structural_generic_node_by_default_body)
}

fn chip_group_publishes_structural_generic_node_by_default_body() {
    let items: Signal<Vec<String>> = Signal::new(vec!["a".into()]);
    let group = ChipGroup::new(items).chip_builder(|t: &String| chip(t.clone()));
    let node = <ChipGroup<String> as Widget>::accessibility(&group)
        .expect("ChipGroup publishes its structural Generic grouping node BY DEFAULT (flip)");
    assert_eq!(
        node.role,
        AxRole::Generic,
        "container-default flip — an unbuilt ChipGroup publishes the Generic \
         container role. Got role = {role:?}.",
        role = node.role,
    );
    assert!(
        node.name.is_none(),
        "no builder → structural node, name None. Got {name:?}.",
        name = node.name,
    );
}
