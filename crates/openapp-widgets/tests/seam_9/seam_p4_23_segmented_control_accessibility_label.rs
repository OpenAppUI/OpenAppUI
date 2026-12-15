//! **P4.23 — AP#15 BINDING (RED-first): `SegmentedControl` reads the
//! per-segment `accessibility_label` override.**
//!
//! # The bug-in-existing-wiring
//!
//! `crates/openapp-widgets/src/segmented_control/mod.rs:67` ships a
//! `pub accessibility_label: Option<String>` field on `Segment<T>`. Lines
//! 81-84 ship the [`Segment::accessibility_label`] builder. Both have
//! existed on shipped main since P4.14. **Zero call sites read the
//! field** — `rg "accessibility_label" crates/openapp-widgets/src/
//! segmented_control/mod.rs` returns 3 hits (field def, builder, doc-
//! comment); no read inside any `Widget::accessibility()` impl. The
//! widget HAD no `Widget::accessibility()` impl at all on `c800a25`.
//!
//! Per P4.20-INDEX §2 row 2 ("Wiring exists but is dropped — field
//! populated but never read"), this is an **AP#15 BINDING** defect.
//! Discipline requires the RED diagnostic on disk BEFORE the production
//! fix: this test asserts the override flows to the published node's
//! `name`. On `c800a25` (no `accessibility()` impl) the assertion fails
//! because `Widget::accessibility()` returns `None`; after the fix
//! (the impl reads `Segment::accessibility_label`), the assertion
//! passes.
//!
//! # Replay-resilience contract (AP#22)
//!
//! Reverting the `Widget::accessibility()` impl back to "no impl"
//! (inheriting the `widget.rs:115` default `None` return) regresses
//! this test. The `SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_SEGMENTED=1`
//! annotation routes the test through the reformed
//! `audit-mechanism-witness --strict` post-P4.20 audit, so the revert
//! protocol is automated.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{Segment, SegmentedControl};

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LSegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() reads the currently-selected Segment's `accessibility_label` field (the field-and-builder-present but read-site-missing AP#15 defect on c800a25), publishing it as AccessibilityNode.name verbatim
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_SEGMENTED=1
#[test]
fn segment_accessibility_label_flows_to_published_accesskit_node_name() {
    on_main(|| {
        // 1. Construct a SegmentedControl with two segments. The
        //    selected segment carries an explicit accessibility_label
        //    override ("custom-label") that differs from the visual
        //    label ("raw-label"). Per the AP#15 RED-on-c800a25
        //    contract, the widget MUST publish "custom-label" (the
        //    override) rather than falling back to the visual label.
        let selected: Signal<u8> = Signal::new(0u8);
        let sc = SegmentedControl::new(selected)
            .segment_full(Segment::new(0u8, "raw-label").accessibility_label("custom-label"))
            .segment_full(Segment::new(1u8, "other-raw").accessibility_label("other-custom"))
            .accessibility_role(AxRole::TabList);

        // 2. Drive Widget::accessibility() directly — the production
        //    publish path (`publish_ax_incremental_with_lookup` per
        //    P4.4) invokes this same method through the arena
        //    resolver. The test asserts the surface contract, not the
        //    publish-step plumbing.
        let node = <SegmentedControl<u8> as Widget>::accessibility(&sc).expect(
            "P4.23 AP#15 — SegmentedControl with accessibility-labeled segments must publish a \
             non-None AccessibilityNode.",
        );

        // 3. Role: TabList per Path A.
        assert_eq!(
            node.role,
            AxRole::TabList,
            "P4.23 — SegmentedControl publishes role = TabList (Path A — \
             segmented pickers are HIG-canonical tablist shapes per AccessKit 0.18). \
             Got role = {got:?}.",
            got = node.role,
        );

        // 4. **Load-bearing AP#15 assertion:** name flows from the
        //    selected segment's accessibility_label override, not the
        //    visual label.
        assert_eq!(node.name, None, "heat 1 / U6-4: the TabList container never echoes the selected segment (P4.23 overturned)");
        assert_eq!(
            crate::common::selected_item_name(&sc).as_deref(),
            Some("custom-label"),
            "P4.23 AP#15 — SegmentedControl with selected segment \
             `Segment::new(_, \"raw-label\").accessibility_label(\"custom-label\")` must publish \
             AccessibilityNode.name = Some(\"custom-label\"). The field exists at \
             segmented_control/mod.rs:67 and the builder at lines 81-84 on c800a25; the \
             AP#15 defect (field populated but never read) is exactly that no \
             `accessibility()` impl reads the field. Got name = {got:?}.",
            got = crate::common::selected_item_name(&sc),
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LSegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() falls back to the selected segment's visual label when no accessibility_label override is set
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_SEGMENTED_FALLBACK=1
#[test]
fn segment_without_accessibility_label_falls_back_to_visual_label() {
    on_main(|| {
        // The fallback contract: when `accessibility_label` is `None`,
        // the published node's name uses the visual `label` field.
        // This mirrors the per-widget pattern documented in
        // `crates/openapp-widgets/src/avatar.rs:611` — alt-text / a11y
        // override takes precedence; visual text falls back.
        let selected: Signal<u8> = Signal::new(1u8);
        let sc = SegmentedControl::new(selected)
            .segment_full(Segment::new(0u8, "Day"))
            .segment_full(Segment::new(1u8, "Week"))
            .accessibility_role(AxRole::TabList);

        let node = <SegmentedControl<u8> as Widget>::accessibility(&sc)
            .expect("opt-in via .accessibility() → Some(node)");
        assert_eq!(node.role, AxRole::TabList);
        assert_eq!(node.name, None, "heat 1 / U6-4: the TabList container never echoes the selected segment (P4.23 overturned)");
        assert_eq!(
            crate::common::selected_item_name(&sc).as_deref(),
            Some("Week"),
            "P4.23 fallback — Segment::new(1u8, \"Week\") with no \
             accessibility_label override publishes Some(\"Week\") (visual label). Got {got:?}.",
            got = crate::common::selected_item_name(&sc),
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LSegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() names + publishes itself from the selected segment with no builder call (G14 name-from-content default — mirrors Button / Chip / Text); a truly-contentless control still returns None
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_SEGMENTED_OPT_IN=1
//
// G14 RE-DERIVATION of the retired opt-in pin
// `segmented_control_without_accessibility_builder_returns_none`: the
// name-from-content sweep (docs/build/G14_NAME_FROM_CONTENT_SWEEP.md §3
// Bucket A) deliberately flipped the default from opt-in-silent to
// publish-by-default, so `plain → None` became `plain-with-content →
// names itself` + `contentless → None` (re-derived, not deleted, per §4).
#[test]
fn segmented_control_without_accessibility_builder_names_itself_from_content() {
    on_main(|| {
        // A control with a selected, labeled segment publishes by DEFAULT
        // (zero a11y calls), with the natural TabList role and the selected
        // segment's accessibility_label override as the name.
        let selected: Signal<u8> = Signal::new(0u8);
        let sc = SegmentedControl::new(selected)
            .segment_full(Segment::new(0u8, "raw-label").accessibility_label("custom-label"));
        let node = <SegmentedControl<u8> as Widget>::accessibility(&sc).expect(
            "G14 name-from-content — `SegmentedControl::new(_)` with a selected, \
             labeled segment must publish WITHOUT `.accessibility(role, name)` \
             (like <button>Save</button> on the web).",
        );
        assert_eq!(
            node.role,
            AxRole::TabList,
            "G14 — the default role is TabList (the HIG-canonical Path-A role). \
             Got {got:?}.",
            got = node.role,
        );
        assert_eq!(node.name, None, "heat 1 / U6-4: the TabList container never echoes the selected segment (P4.23 overturned)");
        assert_eq!(
            crate::common::selected_item_name(&sc).as_deref(),
            Some("custom-label"),
            "G14 — the default name flows from the selected segment \
             (accessibility_label override first). Got {got:?}.",
            got = crate::common::selected_item_name(&sc),
        );

        // container-default flip: a truly-contentless control (no segments, no
        // builder) STILL publishes its structural TabList (name None).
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
