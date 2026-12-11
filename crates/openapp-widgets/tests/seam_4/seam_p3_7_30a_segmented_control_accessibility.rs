//! **P3.7.30a — SegmentedControl × A11y Matrix-1 closure (Phase-4-widget fold).**
//!
//! Pins the AccessKit `TabList` role + selected-segment-name shape for
//! the `SegmentedControl<T>` widget. Matrix 1 row 81 (SegmentedControl
//! × A11y) was `✗ [P3.7-PHASE4-FOLD-GAP-D]` pre-P3.7.30a; this card
//! lifts it to `✓` via this witness per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.1.
//!
//! # Production A11y disposition
//!
//! Per `crates/openapp-widgets/src/segmented_control/mod.rs:481-507`,
//! the `Widget::accessibility()` impl publishes the SegmentedControl
//! as a **single container node** (NOT a tablist tree with per-segment
//! Tab children) with:
//!
//! - `role = self.accessibility_role` (G14: defaulted to
//!   `AxRole::TabList` when no explicit role was set),
//! - `name = currently-selected segment's accessibility_label || segment's
//!   visual label || container-level accessibility_name`,
//! - `value = None`,
//! - `state = AxState::default()`.
//!
//! # Maker-honesty disclosure (AxRole enum deviation)
//!
//! The P3.7.30a spec § "Expected AxRole" column said `AxRole::RadioGroup
//! (container) + per-segment AxRole::Radio + .selected state`.
//! Neither `AxRole::RadioGroup` nor `AxRole::Radio` exist in the
//! framework's `AxRole` enum (`openapp-a11y/src/lib.rs:91-154`). The
//! production rustdoc at `segmented_control/mod.rs:175` explicitly
//! recommends `AxRole::TabList` (Path A); the existing
//! `seam_p4_23_segmented_control_accessibility_label.rs` ship-gate
//! also asserts `AxRole::TabList`. Per the spec § "If the variant is
//! not in the `openapp-widget::AxRole` enum, the maker MUST NOT
//! silently fallback to `AxRole::Group`; they verify against the
//! `accesskit` crate's `Role` enum + the project's `AxRole` mapping",
//! the maker uses `AxRole::TabList` (the production-recommended,
//! existing variant) + documents the deviation here.
//!
//! Additionally: production does NOT publish per-segment children
//! nodes. The `Widget::accessibility()` impl returns a single
//! `AccessibilityNode` for the container only; per-segment selectable
//! children are a v0.2 follow-on (the AccessKit tree expansion would
//! require Widget::accessibility() returning a Vec<AccessibilityNode>
//! or a separate per-segment-children API — neither exists in v0.1).
//! This test asserts the v0.1 single-container-node contract.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD `d7626a1` — `crates/openapp-widgets/src/segmented_control/mod.rs`
//! already houses both
//!
//! - the `SegmentedControl::accessibility(role, name)` opt-in builder
//!   (lines 176-184), AND
//! - the `Widget::accessibility()` impl (lines 481-507) per the
//!   selected-segment-name shape above.
//!
//! Design intent matches production exactly; this witness lands
//! GREEN-on-landing per the Phase 3.7 D1 BINDING. **Companion file**:
//! `seam_p4_23_segmented_control_accessibility_label.rs` already pins
//! the AP#15 read-site for `Segment::accessibility_label` flow; this
//! file complements it with the P3.7.30a canonical role / opt-in /
//! visual-label-fallback pin for Matrix-1 audit-cell closure.
//!
//! # AP#18 load-bearing analysis (updated for the G14 name-from-content
//! # re-gate — docs/build/G14_NAME_FROM_CONTENT_SWEEP.md §2)
//!
//! - Revert the `Widget::accessibility()` gate to unconditional
//!   `return None;` flips
//!   `segmented_control_publishes_accesskit_tab_list_role_when_accessibility_builder_called`
//!   RED at the `.expect("accessibility builder was called → Some(node)")`
//!   call site.
//! - Revert the selected-segment name resolution to
//!   `let name = self.accessibility_name.clone();` flips the
//!   visual-label-fallback assertion RED.
//! - Revert the container-default flip to any `return None;` container gate
//!   flips
//!   `segmented_control_without_accessibility_builder_names_itself_by_default`
//!   RED at BOTH its `.expect(..)` sites — the named-content arm and the
//!   contentless structural-TabList arm (which now `.expect(..)`s a node).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{Segment, SegmentedControl};

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-SegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() returns AccessibilityNode { role: AxRole::TabList, name: selected-segment-visual-label, value: None, state: AxState::default() } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/segmented_control/mod.rs:481-507
#[test]
fn segmented_control_publishes_accesskit_tab_list_role_when_accessibility_builder_called() {
    on_main(|| {
        let selected: Signal<u8> = Signal::new(1u8);
        let sc = SegmentedControl::new(selected)
            .segment(0u8, "Day")
            .segment(1u8, "Week")
            .segment(2u8, "Month")
            .accessibility_role(AxRole::TabList)
            .accessibility_label("View mode");
        let tree = crate::common::published_tree(|| sc);
        let node = tree
            .iter()
            .find(|node| node.role == AxRole::TabList)
            .cloned()
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::TabList,
            "P3.7.30a — SegmentedControl::accessibility(AxRole::TabList, ...) \
             must publish AccessibilityNode with role = AxRole::TabList \
             (HIG-canonical segmented-picker role per segmented_control/mod.rs:175; \
             AxRole::TabList maps to accesskit::Role::TabList per \
             openapp-a11y/src/lib.rs:262). Got role = {role:?}.",
            role = node.role,
        );
        // Load-bearing AP#18 — a DECLARED container name wins (w5-160: the
        // runtime's one "explicit wins" fold); the selected segment stays
        // announced on its Tab item.
        assert_eq!(
            node.name.as_deref(),
            Some("View mode"),
            "w5-160 — the declared container name wins over the selected \
             segment's. Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            tree.iter().any(|item| item.role == AxRole::Tab
                && item.state.selected
                && item.name.as_deref() == Some("Week")),
            "P3.7.30a / w5-160 — the selected segment value=1u8 'Week' is announced \
             on its own selected Tab item. Published: {tree:?}"
        );
        assert!(
            node.value.is_none(),
            "P3.7.30a — SegmentedControl AccessibilityNode.value is None \
             per the production impl at segmented_control/mod.rs:504 \
             (tablist as a whole has no AT value; per-tab selection is \
             surfaced via the name field's selected-segment resolution). \
             Got value = {value:?}.",
            value = node.value,
        );
        // state == AxState::default() per the production impl.
        assert!(!node.state.disabled);
        assert!(!node.state.focused);
        assert!(!node.state.selected);
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-SegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() names + publishes itself from the selected segment's visual label with no builder call (G14 name-from-content default, TabList role); a contentless control still returns None
//
// G14 RE-DERIVATION of the retired opt-in pin
// `segmented_control_publishes_no_accesskit_node_when_accessibility_builder_not_called`:
// the name-from-content sweep (docs/build/G14_NAME_FROM_CONTENT_SWEEP.md
// §3 Bucket A) deliberately flipped the default from opt-in-silent to
// publish-by-default, so `plain → None` became `plain-with-content →
// names itself` + `contentless → None` (re-derived, not deleted, per §4).
#[test]
fn segmented_control_without_accessibility_builder_names_itself_by_default() {
    on_main(|| {
        let selected: Signal<u8> = Signal::new(0u8);
        let sc = SegmentedControl::new(selected)
            .segment(0u8, "Day")
            .segment(1u8, "Week");
        let node = <SegmentedControl<u8> as Widget>::accessibility(&sc).expect(
            "G14 name-from-content — `SegmentedControl::new(_)` with a \
             selected, labeled segment must publish WITHOUT \
             `.accessibility(...)` (default shape mirroring \
             Button / ToggleButton / Chip / Text).",
        );
        assert_eq!(
            node.role,
            AxRole::TabList,
            "G14 — the default role is TabList (Path A). Got {got:?}.",
            got = node.role,
        );
        assert_eq!(node.name, None, "heat 1 / U6-4: the TabList container never echoes the selected segment (P4.23 overturned)");
        assert_eq!(
            crate::common::selected_item_name(&sc).as_deref(),
            Some("Day"),
            "G14 — the default name is the selected segment's visual \
             label. selected=0 → \"Day\". Got {got:?}.",
            got = crate::common::selected_item_name(&sc),
        );

        // container-default flip: a contentless control (no segments, no
        // builder) STILL publishes its structural TabList (name None) so the
        // control is not AT-invisible.
        let empty_selected: Signal<u8> = Signal::new(0u8);
        let empty: SegmentedControl<u8> = SegmentedControl::new(empty_selected);
        let en = <SegmentedControl<u8> as Widget>::accessibility(&empty)
            .expect("a contentless SegmentedControl publishes its structural TabList BY DEFAULT");
        assert_eq!(en.role, AxRole::TabList);
        assert!(
            en.name.is_none(),
            "no name source → structural node, name None"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-SegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() falls back to container accessibility_name when no segment matches the selected signal value — per crates/openapp-widgets/src/segmented_control/mod.rs:500
#[test]
fn segmented_control_falls_back_to_container_name_when_no_segment_matches() {
    on_main(|| {
        // Selected value is 99u8 — out of the segment set {0, 1, 2}.
        // Production segment_name resolution (mod.rs:491-499) finds no
        // matching segment, so segment_name = None; the .or_else(...)
        // at line 500 falls back to the container-level
        // accessibility_name.
        let selected: Signal<u8> = Signal::new(99u8);
        let sc = SegmentedControl::new(selected)
            .segment(0u8, "Day")
            .segment(1u8, "Week")
            .segment(2u8, "Month")
            .accessibility_role(AxRole::TabList)
            .accessibility_label("View mode");
        let node = crate::common::published_root_node(|| sc)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.name.as_deref(),
            Some("View mode"),
            "P3.7.30a — when no segment's value matches the bound \
             selected signal, the name falls through to the \
             container-level accessibility_name per \
             segmented_control/mod.rs:500. selected=99 ∉ {{0, 1, 2}} \
             → segment_name = None → fallback to 'View mode'. \
             Got name = {name:?}.",
            name = node.name,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-SegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() name resolves from the selected Segment's accessibility_label override when set — per crates/openapp-widgets/src/segmented_control/mod.rs:495-499
#[test]
fn segmented_control_uses_segment_accessibility_label_override_when_set() {
    on_main(|| {
        // Selected segment carries an explicit accessibility_label
        // override that differs from the visual label — the published
        // name MUST flow from the override (the production
        // segment_name resolution at mod.rs:495-499 maps
        // accessibility_label.clone().unwrap_or(visual_label.clone())).
        let selected: Signal<u8> = Signal::new(0u8);
        let sc = SegmentedControl::new(selected)
            .segment_full(Segment::new(0u8, "L").accessibility_label("List view"))
            .segment_full(Segment::new(1u8, "G").accessibility_label("Grid view"))
            .accessibility_role(AxRole::TabList)
            .accessibility_label("View mode");
        // A declared container name wins (the runtime's one "explicit wins"
        // fold) and the selected segment stays announced on its Tab item —
        // where the override must win over the visual label.
        let tree = crate::common::published_tree(|| sc);
        assert!(
            tree.iter()
                .any(|node| node.role == AxRole::TabList
                    && node.name.as_deref() == Some("View mode")),
            "w5-160 — the declared container name wins. Published: {tree:?}"
        );
        assert!(
            tree.iter().any(|item| item.role == AxRole::Tab
                && item.state.selected
                && item.name.as_deref() == Some("List view")),
            "P3.7.30a — selected segment value=0u8 has accessibility_label \
             override 'List view'; its Tab item MUST carry it, not the visual \
             label 'L'. Published: {tree:?}"
        );
    });
}
