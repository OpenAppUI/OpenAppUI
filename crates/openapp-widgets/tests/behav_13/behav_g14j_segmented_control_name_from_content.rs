//! **GAPS G14 (batch B4) — SegmentedControl names itself from its selected
//! segment by default (name-from-content).**
//!
//! Extends the G14i name-from-content flip (Button/ToggleButton/Chip/Text,
//! `behav_g14i_name_from_content.rs`) to `SegmentedControl` per
//! `docs/build/G14_NAME_FROM_CONTENT_SWEEP.md` §3 Bucket A + the owner
//! ruling: **default role = `AxRole::TabList`** (matching the landed
//! `segmented_control_publishes_tablist_role_when_opted_in` pin); **name =
//! selected segment label (accessibility_label override first, then visual
//! label), else the explicit container name**; the pre-G14 hard opt-in
//! `let role = self.accessibility_role?;` gate is dropped.
//!
//! # Why each arm is RED pre-flip (AP#15)
//!
//! - `plain_segmented_control_names_itself_from_the_selected_segment`:
//!   pre-flip, `SegmentedControl::accessibility()` opened with
//!   `let role = self.accessibility_role?;` — a control that never called
//!   `.accessibility(role, name)` returned `None`, so the `.expect(..)`
//!   panics at base. RED for exactly the right reason (opt-in-silent).
//! - `segment_accessibility_label_override_wins_with_no_builder_call`:
//!   same `?` gate — RED pre-flip at the `.expect(..)`, and additionally
//!   pins that the per-segment explicit override outranks the visible
//!   label inside the default (builder-less) publish.
//! - `nameless_segmented_control_still_publishes_structural_tablist`
//!   (container-default flip): a control with NO name source now STILL
//!   publishes its structural `TabList` (name `None`) so the segments are
//!   enumerable — it re-REDs if the container gate is reverted to a
//!   `return None;` when no name source exists.
//! - `explicit_role_and_container_name_are_preserved`: the opted-in arms
//!   were GREEN pre-flip (invariant 3 — existing opted-in behavior is
//!   unchanged); the explicit-role arm re-REDs if the flip had hard-coded
//!   `TabList` instead of `unwrap_or(TabList)`.
//!
//! # AP#18 revert-replay
//!
//! Reverting the G14 flip in `segmented_control/mod.rs`
//! (`Widget::accessibility()`):
//! - restore any `return None;` container gate → the default-publish arms
//!   AND the nameless-structural arm re-RED at their `.expect(..)` sites;
//! - replace `self.accessibility_role.unwrap_or(AxRole::TabList)` with a
//!   hard `AxRole::TabList` → the explicit-role arm re-REDs.
//!
//! NEVER `#[ignore]`; NEVER weaken an assertion to green.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{segmented_control, Segment, SegmentedControl};

// ── (a) the flip: a plain control names + publishes itself, zero a11y calls ─
#[test]
fn plain_segmented_control_names_itself_from_the_selected_segment() {
    on_main(|| {
        let selected: Signal<u8> = Signal::new(0u8);
        let sc: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "Day")
            .segment(1u8, "Week");
        let node = <SegmentedControl<u8> as Widget>::accessibility(&sc).expect(
            "G14 — a SegmentedControl with a selected, labeled segment must \
             publish a named node with no a11y call (like a web tablist).",
        );
        assert_eq!(
            node.role,
            AxRole::TabList,
            "the natural default role is TabList (Path A, matching the \
             landed opted-in pin)."
        );
        // Heat 1 / U6-4 (P4.23 overturned): the TabList container never
        // echoes the choice; the selected segment's ITEM carries its label.
        assert_eq!(
            node.name, None,
            "the NS-tier container carries no content name"
        );
        assert_eq!(
            crate::common::selected_item_name(&sc).as_deref(),
            Some("Day"),
            "name-from-content: the selected segment item carries its visual label."
        );
        // The item read is live: re-selecting moves the selection to the new
        // segment's item.
        selected.set(1u8);
        assert_eq!(
            crate::common::selected_item_name(&sc).as_deref(),
            Some("Week"),
            "the selected item tracks the bound `selected` signal."
        );
    });
}

// ── (c) explicit override still wins over the visible content ──────────────
#[test]
fn segment_accessibility_label_override_wins_with_no_builder_call() {
    on_main(|| {
        // The widget's explicit name channel at the segment tier —
        // `Segment::accessibility_label` — outranks the visible label
        // inside the DEFAULT (builder-less) publish, mirroring
        // `.accessibility_label(..)` beating the label on Button/Chip.
        let selected: Signal<u8> = Signal::new(0u8);
        let sc: SegmentedControl<u8> = segmented_control(selected)
            .segment_full(Segment::new(0u8, "Day").accessibility_label("Day view"))
            .segment(1u8, "Week");
        // Heat 1 / U6-4: the override names the selected segment's ITEM; the
        // mounted container stays unnamed.
        let item = crate::common::selected_item_name(&sc);
        let node = crate::common::published_root_node(|| sc)
            .expect("default publish with an override-labeled segment");
        assert_eq!(
            node.name, None,
            "the NS-tier container carries no content name"
        );
        assert_eq!(
            item.as_deref(),
            Some("Day view"),
            "the explicit per-segment accessibility_label override wins \
             over the visual label (\"Day\")."
        );
        assert_eq!(node.role, AxRole::TabList);
    });
}

// ── (b) container-default flip: a name-less control STILL publishes the ─────
//        structural TabList (name None), so the segments are enumerable.
#[test]
fn nameless_segmented_control_still_publishes_structural_tablist() {
    on_main(|| {
        // No segments at all → no content name → STILL a TabList (name None).
        let s1: Signal<u8> = Signal::new(0u8);
        let no_segments: SegmentedControl<u8> = segmented_control(s1);
        let n1 = <SegmentedControl<u8> as Widget>::accessibility(&no_segments)
            .expect("a SegmentedControl publishes its structural TabList BY DEFAULT");
        assert_eq!(n1.role, AxRole::TabList);
        assert!(
            n1.name.is_none(),
            "no name source → structural node, name None"
        );
        // Segments exist but the bound signal selects none → the selected-name
        // source is absent → TabList with name None (still enumerable).
        let s2: Signal<u8> = Signal::new(99u8);
        let out_of_set: SegmentedControl<u8> = segmented_control(s2)
            .segment(0u8, "Day")
            .segment(1u8, "Week");
        let n2 = <SegmentedControl<u8> as Widget>::accessibility(&out_of_set)
            .expect("still publishes a TabList when nothing is selected");
        assert_eq!(n2.role, AxRole::TabList);
        assert!(
            n2.name.is_none(),
            "selected=99 matches no segment → name None"
        );
        // The selected segment's label is empty → no content name → TabList,
        // name None (the `.filter(|n| !n.is_empty())` term still applies).
        let s3: Signal<u8> = Signal::new(0u8);
        let empty_label: SegmentedControl<u8> = segmented_control(s3).segment(0u8, "");
        let n3 = <SegmentedControl<u8> as Widget>::accessibility(&empty_label)
            .expect("still publishes a TabList with an empty selected label");
        assert_eq!(n3.role, AxRole::TabList);
        assert!(
            n3.name.is_none(),
            "empty selected-segment label → name None"
        );
    });
}

// ── (d) explicit role + container name are preserved (invariant 1 + 3) ─────
#[test]
fn explicit_role_and_container_name_are_preserved() {
    on_main(|| {
        // An explicit role from `.accessibility(role, name)` is preserved —
        // the TabList default is `unwrap_or`, not a hard-code.
        let s1: Signal<u8> = Signal::new(0u8);
        let generic_role: SegmentedControl<u8> = segmented_control(s1)
            .segment(0u8, "Day")
            .accessibility_role(AxRole::Generic);
        let node = crate::common::published_root_node(|| generic_role).expect("opted-in → Some");
        assert_eq!(
            node.role,
            AxRole::Generic,
            "an explicit `.accessibility(role, ..)` role always wins over \
             the TabList default."
        );
        // The landed name order is UNCHANGED (owner ruling: selected segment
        // label, ELSE explicit container name): the container name is the
        // structural fallback when no segment matches the bound signal.
        let s2: Signal<u8> = Signal::new(99u8);
        let container_named: SegmentedControl<u8> = segmented_control(s2)
            .segment(0u8, "Day")
            .accessibility_role(AxRole::TabList)
            .accessibility_label("View mode");
        let node = crate::common::published_root_node(|| container_named)
            .expect("container name is a publish source even with no selected segment");
        assert_eq!(
            node.name.as_deref(),
            Some("View mode"),
            "no segment matches selected=99 → the explicit container-level \
             name is published (the landed P4.23 fallback, unchanged)."
        );
        assert_eq!(node.role, AxRole::TabList);
    });
}
