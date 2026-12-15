//! **P3.7.7 — SelectableRow × A11y Matrix-1 closure (T9).**
//!
//! Pins the AccessKit `ListItem` role + `selected` state bit + opt-in
//! shape for the SelectableRow widget. Matrix 1 row
//! `SelectableRow × A11y` was `✗` pre-Phase-3.7; the P3.7.7 closure
//! (per `docs/build/phase3.7/p3-7-7-container-sidebar-selectablerow-
//! matrix1-closure.md` §3.2) lifts it to `✓` via this witness.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! P3.7.7 is the Option A landing per the spec §3.2 decision record:
//! the `SelectableRow::accessibility(role, name)` builder + the
//! `Widget::accessibility()` opt-in impl land in the SAME atomic
//! commit as this witness. Per the Wave C GREEN-on-landing precedent
//! (C1 / C2 / C5), the witness asserts the design intent —
//! production + tests land atomically.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `selectable_row.rs::Widget::accessibility()` (the new
//!   `let role = self.accessibility_role?;` line) to `return None;`
//!   → `selectable_row_publishes_accesskit_list_item_role_with_selected_state`
//!   panics on `.expect("accessibility builder was called → Some(node)")`.
//! - Revert the impl to always return `Some(...)` (unconditional)
//!   → `selectable_row_publishes_no_accesskit_node_when_accessibility_builder_not_called`
//!   panics on `assert!(node.is_none(), ...)`.
//! - Revert the `state.selected: self.selected.peek()` line to
//!   `selected: false` → the `state.selected == true` assertion in
//!   the positive test panics when `selected(Signal::new(true))` was
//!   wired.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{selectable_row, SelectableRow};

// ─── EmptyLeaf — child for SelectableRow ──────────────────────────────────

use openapp_geo::Size;
use openapp_widget::{PaintCtx, Renderable};

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=SelectableRow::accessibility() returns AccessibilityNode { role: AxRole::ListItem, state.selected: bool, ... }
#[test]
fn selectable_row_publishes_accesskit_list_item_role_with_selected_state() {
    crate::common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<bool>::new(true);
            let row = || {
                selectable_row(EmptyLeaf)
                    .selected(selected)
                    .accessibility_role(AxRole::ListItem)
                    .accessibility_label("Inbox")
            };

            // Fully-qualified syntax to disambiguate from the
            // `SelectableRow::accessibility(role, name)` builder. The
            // trait-method path resolves to
            // `Widget::accessibility(&self) -> Option<AccessibilityNode>`.
            let node = crate::common::published_root_node(row)
                .expect("accessibility builder was called → Some(node)");
            assert_eq!(
                node.role,
                AxRole::ListItem,
                "P3.7.7 T9 — SelectableRow::accessibility(AxRole::ListItem, ...) \
                 must publish AccessibilityNode with role = AxRole::ListItem. \
                 Got role = {role:?}.",
                role = node.role,
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Inbox"),
                "P3.7.7 T9 — Some(name) must propagate verbatim onto \
                 AccessibilityNode.name. Got name = {name:?}.",
                name = node.name,
            );
            assert!(
                node.value.is_none(),
                "P3.7.7 T9 — SelectableRow AccessibilityNode.value must be \
                 None (a list-item has no AT value; the AT name carries the \
                 label). Got value = {value:?}.",
                value = node.value,
            );
            // The selected state propagates from `self.selected.peek()`
            // per selectable_row.rs Widget::accessibility impl.
            assert!(
                node.state.selected,
                "P3.7.7 T9 — when the bound `selected: Signal<bool>` reads \
                 true, AccessibilityNode.state.selected MUST be true. \
                 Got selected = {sel}. The wire-through is the load-bearing \
                 surface for the audit's footnote [P3.7.7-I] credit.",
                sel = node.state.selected,
            );
            assert!(
                !node.state.disabled,
                "P3.7.7 T9 — default SelectableRow must publish \
                 state.disabled = false"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=SelectableRow::accessibility() AccessibilityNode.state.selected reads the bound selected.peek() — false branch
#[test]
fn selectable_row_publishes_state_selected_false_when_signal_is_false() {
    crate::common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<bool>::new(false);
            let row = || {
                selectable_row(EmptyLeaf)
                    .selected(selected)
                    .accessibility_role(AxRole::ListItem)
                    .accessibility_label("Drafts")
            };
            let node = crate::common::published_root_node(row)
                .expect("opted-in SelectableRow → Some(node)");
            assert!(
                !node.state.selected,
                "P3.7.7 T9 — when the bound `selected` signal reads false, \
                 AccessibilityNode.state.selected MUST be false. Got {sel}. \
                 A regression that hardcodes `selected: true` in the impl \
                 would surface here.",
                sel = node.state.selected,
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=SelectableRow::accessibility() returns None when accessibility builder was NOT called — opt-in shape per spec §3.2 + the canonical Wave C pattern
#[test]
fn selectable_row_publishes_no_accesskit_node_when_accessibility_builder_not_called() {
    let scope = SignalScope::new();
    scope.run(|| {
        // Construct a SelectableRow WITHOUT calling .accessibility(...)
        // — Widget::accessibility() must return None (the framework
        // default; the row is skipped from the AT tree until the user
        // opts in).
        let row: SelectableRow =
            openapp_widget::build_arena::detached_build(|| selectable_row(EmptyLeaf));
        let node = <SelectableRow as Widget>::accessibility(&row)
            .expect("a11y-default-names Card J — rows publish BY DEFAULT");
        // Card J RE-DERIVATION of the P3.7.7 T9 opt-in pin: the default
        // node is an UNNAMED ListItem; the content-derived labelled_by
        // relation (or an explicit label) names it.
        assert_eq!(node.role, AxRole::ListItem);
        assert!(node.name.is_none(), "unnamed until a label source exists");
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=SelectableRow::accessibility(role, None) propagates None onto AccessibilityNode.name verbatim
#[test]
fn selectable_row_propagates_no_name_when_passed_none() {
    crate::common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let row = || selectable_row(EmptyLeaf).accessibility_role(AxRole::ListItem);
            let node = crate::common::published_root_node(row)
                .expect("opted-in SelectableRow → Some(node)");
            assert_eq!(node.role, AxRole::ListItem);
            assert!(
                node.name.is_none(),
                "P3.7.7 T9 — passing `None` for the optional name must \
                 propagate to AccessibilityNode.name = None. Got name = \
                 {name:?}.",
                name = node.name,
            );
        });
    });
}
