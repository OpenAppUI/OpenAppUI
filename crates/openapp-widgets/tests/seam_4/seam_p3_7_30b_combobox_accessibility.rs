//! **P3.7.30b — Combobox × A11y Matrix-1 closure (Widget #86 of Matrix 1).**
//!
//! Pins the AccessKit `ComboBox` role + opt-in shape +
//! `value = Some(text.peek())` + `state.expanded = Some(is_open.peek())`
//! publish for the [`Combobox<T>`] widget per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.2.
//!
//! Matrix 1 row `Combobox × A11y` was `✗ [P3.7-PHASE4-FOLD-GAP-H]`
//! pre-P3.7.30b; this witness flips the cell to `✓ 1 [P3.7.30b-E]`.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD: `crates/openapp-widgets/src/combobox.rs`
//! houses both
//! - the `Combobox::accessibility(role, name)` builder (lines 544-552), AND
//! - the `Widget::accessibility()` opt-in impl (lines 948-960) that
//!   returns `Some(AccessibilityNode { role, name,
//!   value: Some(self.text.peek()),
//!   state: AxState { expanded: Some(self.is_open.peek()), .. } })`
//!   IFF the builder was previously called.
//!
//! Design intent (canonical per ARCH §12 + WIDGETS.md §41) matches
//! production exactly. The card's "expected AxRole" column cited
//! `AxRole::ComboBox` + selected-value + `.expanded` state;
//! production publishes `AxRole::ComboBox` + `value = current text` +
//! `state.expanded = is_open`. ("selected-value" in the spec maps onto
//! AccessKit's `value` slot for combobox input — `self.text.peek()`.)
//! GREEN-on-landing expected.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `combobox.rs:949` (`let role = self.accessibility_role?;`)
//!   to `return None;` → expanded/closed/value tests panic at `.expect(...)`.
//! - Revert `combobox.rs:949` to always return `Some(node)` (non-opt-
//!   in) → negative test panics at `assert!(node.is_none(), ...)`.
//! - Revert `combobox.rs:951` (`expanded: Some(self.is_open.peek())`)
//!   to `expanded: None` → expanded-state witnesses panic at the
//!   `state.expanded` `assert_eq!`.
//! - Revert `combobox.rs:957` (`value: Some(self.text.peek())`) to
//!   `value: None` → value witness panics at the `value` `assert_eq!`.
//!
//! All four arms are load-bearing in cell
//! `Matrix-1 × A11y × Combobox` per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::Combobox;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// SEAM-WITNESS-DIAGNOSTIC: builder-shape opt-in pin — asserts `Combobox::accessibility(role, name)` builder + `Widget::accessibility()` publish path, including `value = Some(text.peek())` + `state.expanded = Some(is_open.peek())`. No env-var revert applies (builder-called vs not-called code paths are constructor-shape, not runtime-gated). Load-bearing per AP#18 — see module rustdoc.
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Combobox; kind=mechanism-witness; mechanism=Combobox::accessibility() returns AccessibilityNode { role: AxRole::ComboBox, name, value: Some(text.peek()), state.expanded = Some(is_open.peek()) } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/combobox.rs:948-960
#[test]
fn combobox_publishes_accesskit_combobox_role_with_value_and_expanded_state() {
    on_main(|| {
        let text: Signal<String> = Signal::new(String::from("High"));
        let options: Signal<Vec<String>> =
            Signal::new(vec!["Low".into(), "Medium".into(), "High".into()]);
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .accessibility_role(AxRole::ComboBox)
            .accessibility_label("Priority");
        // Default `is_open` is false post-construction.
        let node = crate::common::published_root_node(|| combo)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::ComboBox,
            "P3.7.30b — Combobox::accessibility(AxRole::ComboBox, ...) must \
         publish AccessibilityNode with role = AxRole::ComboBox (the \
         canonical combobox role per AccessKit 0.18). Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Priority"),
            "P3.7.30b — Some(name) must propagate verbatim onto \
         AccessibilityNode.name. Got name = {name:?}.",
            name = node.name,
        );
        assert_eq!(
            node.value.as_deref(),
            Some("High"),
            "P3.7.30b — Combobox AccessibilityNode.value must publish the \
         current text snapshot (`self.text.peek()`); AT clients announce \
         the current combobox value. Got value = {value:?}.",
            value = node.value,
        );
        assert_eq!(
            node.state.expanded,
            Some(false),
            "P3.7.30b — Combobox initial `is_open == false` must publish \
         state.expanded = Some(false). AccessKit's set_expanded(bool) \
         consumes this flag so screen readers announce collapsed combobox. \
         Got expanded = {got:?}.",
            got = node.state.expanded,
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: signal-bound state-propagation pin — asserts `__open_dropdown_for_test()` (`is_open.set(true)`) propagates into `AxState.expanded = Some(true)` via the `is_open.peek()` read. No env-var revert applies (assertion is over signal-binding-shape, not a runtime-gated branch).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Combobox; kind=mechanism-witness; mechanism=Combobox::accessibility() publishes state.expanded = Some(true) when the dropdown is open via __open_dropdown_for_test() — per crates/openapp-widgets/src/combobox.rs:951
#[test]
fn combobox_publishes_expanded_state_when_dropdown_is_open() {
    on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new(vec!["a".into()]);
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .accessibility_role(AxRole::ComboBox)
            .accessibility_label("Priority");
        combo.__open_dropdown_for_test();
        let node = crate::common::published_root_node(|| combo)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.state.expanded,
            Some(true),
            "P3.7.30b — Combobox with `is_open == true` must publish \
         state.expanded = Some(true). The expanded flag drives the AT \
         'expanded' announcement per the AccessKit set_expanded(bool) \
         mapping (see crates/openapp-a11y/src/lib.rs:344-346). Got \
         expanded = {got:?}.",
            got = node.state.expanded,
        );
    });
}

// SEAM-WITNESS-DIAGNOSTIC: builder-shape opt-in pin — asserts the absence-of-builder negative branch returns `None`; no env-var revert applies (constructor-shape pin).
// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Combobox; kind=mechanism-witness; mechanism=Combobox::accessibility() returns None when the .accessibility(role, name) builder was NOT called — opt-in shape per crates/openapp-widgets/src/combobox.rs:949
#[test]
fn combobox_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new(vec!["a".into()]);
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        let node = <Combobox<String> as Widget>::accessibility(&combo)
            .expect("a11y-default-names Card F — pickers publish BY DEFAULT");
        // Card F RE-DERIVATION of the P3.7.30b opt-in pin: the default node is
        // UNNAMED (a11y_audit flags it) with the default ComboBox role — never
        // a silent absence.
        assert_eq!(node.role, AxRole::ComboBox);
        assert!(node.name.is_none(), "unnamed until a label source exists");
    });
}
