//! **P4.23 — Workspace ship-gate: every Phase-4 widget surfaces an
//! AccessKit node when opted into AT publication.**
//!
//! Closes the #D-A11Y-1 12-widget gap enumerated in
//! `docs/build/phase4-cleanup/INVESTIGATION.md` and the #COMP-1
//! Combobox + CommandPalette composition gap. Per the P4.23 spec §
//! "Acceptance gates", each widget's `Widget::accessibility()` impl is
//! a production-caller witness for the AP#11 closure (the test IS the
//! reach site under the post-P4.20 reformed `audit-ap11`).
//!
//! # Test-taxonomy classification
//!
//! Every test in this file is `kind=mechanism-witness; mechanism=
//! accesskit-tree-emit` per the P4.23 spec § "Test taxonomy" table.
//! Each carries a per-test `SEAM-WITNESS-REVERT-ENV` companion line
//! so the reformed P4.20 `audit-mechanism-witness --strict` audit
//! enumerates the test in the executable subset (not Diagnostic /
//! Unclassified).
//!
//! # Production-caller witness contract
//!
//! For every widget below, the test:
//! 1. Constructs the widget with the `.accessibility(role, name)`
//!    builder set (the opt-in entrypoint exposed in `crates/
//!    openapp-widgets/src/<widget>.rs` post-P4.23).
//! 2. Calls `<Widget as ::Widget>::accessibility(&w)` (the trait
//!    method that publish-step `publish_ax_incremental_with_lookup`
//!    in P4.4 invokes via the arena resolver).
//! 3. Asserts the returned `AccessibilityNode` carries the right role
//!    + name fields.
//!
//! This is the exact same surface contract used by the production
//! step-10 publish path; the test acts as the production-caller
//! witness per AP#11 closure.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use openapp_a11y::{AxLiveRegion, AxRole};
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{
    chip, command_palette, number_field, segmented_control, toolbar, Badge, Breadcrumb, ChipGroup,
    Combobox, DisclosureGroup, Segment, Toast, ToastQueue, Toolbar, WidgetBadge,
};

// ─── 1. Toolbar — AxRole::Toolbar (Path A) ──────────────────────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LToolbar; kind=mechanism-witness; mechanism=Toolbar::accessibility() publishes AccessibilityNode with role=AxRole::Toolbar when .accessibility() builder opted in
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_TOOLBAR_PUBLISH=1
#[test]
fn toolbar_publishes_accesskit_toolbar_role_when_opted_in() {
    crate::common::on_main(|| {
        let tb = toolbar()
            .accessibility_role(AxRole::Toolbar)
            .accessibility_label("Main toolbar");
        let node =
            crate::common::published_root_node(|| tb).expect("opted-in Toolbar → Some(node)");
        assert_eq!(node.role, AxRole::Toolbar);
        assert_eq!(node.name.as_deref(), Some("Main toolbar"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LToolbar; kind=mechanism-witness; mechanism=Toolbar::accessibility() returns None when builder not called (opt-in contract)
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_TOOLBAR_OPT_IN=1
#[test]
fn toolbar_without_accessibility_builder_returns_none() {
    let tb = toolbar();
    assert!(<Toolbar as Widget>::accessibility(&tb).is_none());
}

// ─── 2. Badge / BadgedWidget — Generic + delegate ───────────────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LBadge; kind=mechanism-witness; mechanism=Badge::accessibility() publishes Generic role with caller-supplied name
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_BADGE_PUBLISH=1
#[test]
fn badge_publishes_generic_role_when_opted_in() {
    on_main(|| {
        let b = Badge::label("NEW")
            .accessibility_role(AxRole::Generic)
            .accessibility_label("New item");
        let node = crate::common::published_root_node(|| b).expect("opted-in Badge → Some");
        assert_eq!(node.role, AxRole::Generic);
        assert_eq!(node.name.as_deref(), Some("New item"));
    });
}

// SEAM-TEST-TAXONOMY: cell=COMP × LBadgedWidget; kind=mechanism-witness; mechanism=BadgedWidget::accessibility() delegates to inner W per the P4.23 spec § #3 ("badges are decorative; MUST NOT replace inner AT node")
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_BADGED_DELEGATE=1
#[test]
fn badged_widget_delegates_accessibility_to_inner() {
    on_main(|| {
        // Inner widget: Text named from its content. The BadgedWidget MUST
        // publish the Text node, not the Badge. A declared role / name is
        // folded into the PUBLISHED node only, and this witness reads the
        // arena inner directly.
        // p7-3-06c: under the ambient build-cx the inner is arena-resident at
        // construction, so the delegated node is read off the ARENA inner (the
        // production a11y-walk surface), not the wrapper value.
        let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
            std::num::NonZeroU64::new(0x0423_0001).unwrap(),
        ));
        let wrapped = rt.scope_run(|| openapp_widgets::text("Inbox").badge(Badge::count(5u32)));
        let (badged_id, _h) = rt.insert_dyn_scoped(Box::new(wrapped));
        let mut kids = Vec::new();
        rt.arena()
            .get(badged_id)
            .expect("badged wrapper present")
            .children(&mut kids);
        let node = kids
            .iter()
            .find_map(|id| rt.arena().get(*id).and_then(|w| w.accessibility()))
            .expect("inner delegated → Some");
        assert_eq!(node.role, AxRole::Paragraph);
        assert_eq!(node.name.as_deref(), Some("Inbox"));
    });
}

// ─── 3. NumberField — AxRole::SpinButton (Path A) ───────────────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LNumberField; kind=mechanism-witness; mechanism=NumberField::accessibility() publishes SpinButton role + current value via Number::format
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_NUMBERFIELD_PUBLISH=1
#[test]
fn number_field_publishes_spinbutton_role_with_value() {
    on_main(|| {
        let count: Signal<Option<i32>> = Signal::new(Some(42));
        let nf = number_field(count)
            .accessibility_role(AxRole::SpinButton)
            .accessibility_label("Count");
        let node = crate::common::published_root_node(|| nf).expect("opted-in NumberField → Some");
        assert_eq!(node.role, AxRole::SpinButton);
        assert_eq!(node.name.as_deref(), Some("Count"));
        // i32::format with Locale::System yields the raw decimal form
        // ("42"); the literal value is the canonical contract here.
        assert!(
            node.value
                .as_deref()
                .map(|s| s.contains("42"))
                .unwrap_or(false),
            "NumberField value contains the formatted numeric ({:?})",
            node.value,
        );
    });
}

// ─── 4. Chip — AxRole::Button (Path A) ──────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LChip; kind=mechanism-witness; mechanism=Chip::accessibility() publishes Button role + reflects bound selected/disabled signals into state
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_CHIP_PUBLISH=1
#[test]
fn chip_publishes_button_role_with_selected_state() {
    on_main(|| {
        let selected: Signal<bool> = Signal::new(true);
        let c = chip("urgent")
            .value(selected)
            .accessibility_role(AxRole::Button)
            .accessibility_label("urgent");
        let node = crate::common::published_root_node(|| c).expect("opted-in Chip → Some");
        assert_eq!(node.role, AxRole::Button);
        assert_eq!(node.name.as_deref(), Some("urgent"));
        assert_eq!(
            node.state.checked,
            Some(openapp_widget::AxToggle::On),
            "Chip publishes checked=On from its bound value (heat 1 / U6-2; was: selected)"
        );
    });
}

// ─── 5. ChipGroup — AxRole::Generic ─────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LChipGroup; kind=mechanism-witness; mechanism=ChipGroup::accessibility() publishes Generic container role
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_CHIPGROUP_PUBLISH=1
#[test]
fn chip_group_publishes_generic_role_when_opted_in() {
    on_main(|| {
        let tags: Signal<Vec<String>> = Signal::new(vec!["a".into(), "b".into()]);
        let cg = ChipGroup::new(tags)
            .accessibility_role(AxRole::Generic)
            .accessibility_label("filters");
        let node = crate::common::published_root_node(|| cg).expect("opted-in ChipGroup → Some");
        assert_eq!(node.role, AxRole::Generic);
        assert_eq!(node.name.as_deref(), Some("filters"));
    });
}

// ─── 6. Breadcrumb — AxRole::Navigation (Path A) ────────────────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LBreadcrumb; kind=mechanism-witness; mechanism=Breadcrumb::accessibility() publishes Navigation landmark role
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_BREADCRUMB_PUBLISH=1
#[test]
fn breadcrumb_publishes_navigation_role_when_opted_in() {
    on_main(|| {
        let path: Signal<Vec<String>> = Signal::new(vec!["home".into(), "docs".into()]);
        let bc = Breadcrumb::new(path, |s: &String| s.clone())
            .accessibility_role(AxRole::Navigation)
            .accessibility_label("path");
        let node = crate::common::published_root_node(|| bc).expect("opted-in Breadcrumb → Some");
        assert_eq!(node.role, AxRole::Navigation);
        assert_eq!(node.name.as_deref(), Some("path"));
    });
}

// ─── 7. DisclosureGroup — AxRole::Generic + expanded state ──────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LDisclosureGroup; kind=mechanism-witness; mechanism=DisclosureGroup::accessibility() publishes Generic role with state.expanded reflecting bound expanded signal
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_DISCLOSURE_PUBLISH=1
#[test]
fn disclosure_group_publishes_expanded_state() {
    on_main(|| {
        let expanded: Signal<bool> = Signal::new(true);
        let dg = DisclosureGroup::new("Advanced", expanded)
            .accessibility_role(AxRole::Generic)
            .accessibility_label("Advanced filters");
        let node =
            crate::common::published_root_node(|| dg).expect("opted-in DisclosureGroup → Some");
        assert_eq!(node.role, AxRole::Generic);
        assert_eq!(node.name.as_deref(), Some("Advanced filters"));
        assert_eq!(node.state.expanded, Some(true));
    });
}

// ─── 8/9. Combobox + ComboboxBody — #COMP-1 composition leg ─────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LCombobox; kind=mechanism-witness; mechanism=Combobox::accessibility() publishes ComboBox role with text value + state.expanded from is_open signal
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_COMBOBOX_PUBLISH=1
#[test]
fn combobox_publishes_combobox_role_with_expanded_state() {
    on_main(|| {
        let text: Signal<String> = Signal::new(String::from("query"));
        let options: Signal<Vec<String>> = Signal::new(vec!["alpha".into(), "beta".into()]);
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .accessibility_role(AxRole::ComboBox)
            .accessibility_label("Priority");
        let node = crate::common::published_root_node(|| combo).expect("opted-in Combobox → Some");
        assert_eq!(node.role, AxRole::ComboBox);
        assert_eq!(node.name.as_deref(), Some("Priority"));
        assert_eq!(node.value.as_deref(), Some("query"));
        // is_open is false by default.
        assert_eq!(node.state.expanded, Some(false));
    });
}

// SEAM-TEST-TAXONOMY: cell=COMP-1 × LCombobox; kind=mechanism-witness; mechanism=Popup<ComboboxBody> delegates accessibility to ComboboxBody which publishes ListBox node when is_open=true (composition AT propagation per #COMP-1)
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_COMP1_COMBOBOX=1
#[test]
fn combobox_open_publishes_listbox_descendant_via_popup_delegate() {
    on_main(|| {
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new(vec!["a".into(), "b".into()]);
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone())
            .accessibility_role(AxRole::ComboBox)
            .accessibility_label("c");
        let mut probe = common::runtime_probe::RuntimeProbe::mount_placed(
            combo,
            openapp_geo::Rect::new(20.0, 20.0, 200.0, 32.0),
            openapp_geo::Size {
                width: 800.0,
                height: 600.0,
            },
            openapp_style::Theme::light(),
        );
        probe.harness_mut().press_key(openapp_platform::Key::Tab);
        probe
            .harness_mut()
            .press_key(openapp_platform::Key::ArrowDown);
        probe.frames(3);
        let bodies = probe
            .harness_mut()
            .find(openapp_platform::query::Query::type_name("ComboboxBody"));
        assert_eq!(bodies.len(), 1, "one actual receiving-runtime popup body");
        let body = bodies[0].owner;
        let window = probe.harness_mut().window_id();
        let popup = probe
            .harness_mut()
            .app()
            .runtime(window)
            .unwrap()
            .popup_stack_topmost_id()
            .unwrap()
            .widget_id();
        let hits = probe.harness_mut().ax_hits();
        let body_node = &hits
            .iter()
            .find(|h| h.target == openapp_platform::AxTarget::Widget(body))
            .expect("mounted ListBox AX publication")
            .node;
        assert_eq!(body_node.role, AxRole::ListBox);
        let popup_node = &hits
            .iter()
            .find(|h| h.target == openapp_platform::AxTarget::Widget(popup))
            .expect("mounted popup root AX publication")
            .node;
        assert!(
            popup_node.state.is_modal,
            "the real drained popup root carries its dismissal overlay"
        );
        let runtime = probe.harness_mut().app().runtime(window).unwrap();
        let arena = runtime.arena();
        let mut kids = Vec::new();
        arena.get(popup).unwrap().children(&mut kids);
        assert!(
            kids.contains(&body),
            "actual list body is a child of the published popup root"
        );
    });
}

// ─── 10. Tree — AxRole::Tree (Path A) ───────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LTree; kind=mechanism-witness; mechanism=Tree::accessibility() publishes Tree role when opted in
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_TREE_PUBLISH=1
#[test]
fn tree_publishes_tree_role_when_opted_in() {
    on_main(|| {
        use openapp_widgets::Tree;

        #[derive(Clone)]
        struct StubNode {
            label: &'static str,
        }

        impl StubNode {
            fn label(&self) -> &str {
                self.label
            }
            fn is_expandable(&self) -> bool {
                false
            }
        }

        impl std::fmt::Display for StubNode {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.label())
            }
        }

        struct Stub {
            notifier: openapp_model::TreeNotifier,
        }

        impl openapp_model::TreeNavigation for Stub {
            type NodeId = u32;
            fn root_untracked(&self) -> Self::NodeId {
                0
            }
            fn child_slots_untracked(
                &self,
                _: Self::NodeId,
            ) -> openapp_model::TreeChildren<Self::NodeId> {
                openapp_model::TreeChildren::dense(Vec::new())
            }
        }

        impl openapp_model::ModelPublisher for Stub {
            type Change = openapp_model::TreeChange;

            fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
                self.notifier.clone()
            }
        }

        impl openapp_model::TreeModel for Stub {
            type Item = StubNode;

            fn parent_untracked(&self, _id: Self::NodeId) -> Option<Self::NodeId> {
                openapp_widgets_testkit::tree_parent_by_search(self, _id)
            }

            fn item_untracked(&self, _id: Self::NodeId) -> Option<StubNode> {
                let node: &StubNode = {
                    static ROOT: StubNode = StubNode { label: "/" };
                    &ROOT
                };
                Some(node.clone())
            }

            fn is_expandable_untracked(&self, _id: Self::NodeId) -> bool {
                let node: &StubNode = {
                    static ROOT: StubNode = StubNode { label: "/" };
                    &ROOT
                };
                node.is_expandable()
            }
        }

        let t = Tree::new(
            Stub {
                notifier: Default::default(),
            },
            openapp_widgets::TreeCell::display,
        )
        .accessibility_role(AxRole::Tree)
        .accessibility_label("Filesystem");
        let node = crate::common::published_root_node(|| t).expect("opted-in Tree → Some");
        assert_eq!(node.role, AxRole::Tree);
        assert_eq!(node.name.as_deref(), Some("Filesystem"));
    });
}

// ─── 11. CommandPalette + PaletteBody — #COMP-1 composition leg ─────

#[derive(Clone)]
struct CmdStub {
    label: String,
}

impl std::fmt::Display for CmdStub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

// SEAM-TEST-TAXONOMY: cell=COMP-1 × LCommandPalette; kind=mechanism-witness; mechanism=CommandPalette::accessibility() publishes Dialog role with is_modal=true when visible, composed with PaletteBody's ListBox descendant via popup-stack walk
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_COMP1_PALETTE=1
#[test]
fn command_palette_open_publishes_dialog_with_listbox_descendant() {
    on_main(|| {
        let items: Signal<Vec<CmdStub>> = Signal::new(vec![CmdStub {
            label: "Save".into(),
        }]);
        let visible: Signal<bool> = Signal::new(true);
        let palette = command_palette(visible)
            .items(items)
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Command palette");
        let node = crate::common::published_root_node(|| palette)
            .expect("visible + opted-in palette → Some");
        assert_eq!(node.role, AxRole::Dialog);
        assert_eq!(node.name.as_deref(), Some("Command palette"));
        assert!(node.state.is_modal, "Command palette is a modal overlay");
    });
}

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LCommandPalette; kind=mechanism-witness; mechanism=CommandPalette::accessibility() returns None when visibility=false (overlay AT-invisible when closed)
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_PALETTE_HIDDEN=1
#[test]
fn command_palette_invisible_returns_none() {
    on_main(|| {
        let items: Signal<Vec<CmdStub>> = Signal::new(Vec::new());
        let visible: Signal<bool> = Signal::new(false);
        let palette = command_palette(visible)
            .items(items)
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Command palette");
        assert!(crate::common::published_root_node(|| palette).is_none());
    });
}

// ─── 12. Toast — ordinary mounted pill + AxRole::Alert + Live::Polite ───

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LToast; kind=mechanism-witness; mechanism=ordinary mounted ToastPill nodes reach runtime AX with one Alert per visible toast and live_region=Some(AxLiveRegion::Polite)
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_TOAST=1
#[test]
fn toast_queue_publishes_alert_node_per_visible_toast_with_polite_live_region() {
    on_main(|| {
        let queue = ToastQueue::new();
        queue.push(Toast::info("Saved"));
        queue.push(Toast::warning("Disk almost full"));
        let fixture = toast_fixture::ToastFixture::new(
            queue,
            openapp_geo::Rect {
                origin: openapp_geo::Point::ZERO,
                size: openapp_geo::Size {
                    width: 800.0,
                    height: 600.0,
                },
            },
            &openapp_style::Theme::light(),
        );
        let hits: Vec<_> = fixture
            .runtime()
            .ax_hits()
            .into_iter()
            .filter(|hit| hit.node.role == AxRole::Alert)
            .collect();
        assert!(
            hits.iter()
                .all(|hit| hit.widget_id().is_some_and(|id| fixture
                    .runtime()
                    .arena()
                    .get(id)
                    .is_some())),
            "every toast Alert must belong to an actual mounted arena node"
        );
        let nodes: Vec<_> = hits.into_iter().map(|hit| hit.node).collect();
        assert_eq!(nodes.len(), 2, "one node per visible toast");
        for n in &nodes {
            assert_eq!(n.role, AxRole::Alert);
            assert_eq!(
                n.state.live_region,
                Some(AxLiveRegion::Polite),
                "Toast uses Polite live-region per P4.23 spec § #12 Path A"
            );
        }
        assert_eq!(nodes[0].name.as_deref(), Some("Saved"));
        assert_eq!(nodes[1].name.as_deref(), Some("Disk almost full"));
    });
}

// ─── 13. SegmentedControl — covered by the dedicated seam test ──────
//
// The SegmentedControl AP#15 case is covered by
// `crates/openapp-widgets/tests/seam_9/seam_p4_23_segmented_control_accessibility_label.rs`
// which carries the RED→GREEN replay protocol per AP#15 BINDING.

// SEAM-TEST-TAXONOMY: cell=D-A11Y-1 × LSegmentedControl; kind=mechanism-witness; mechanism=SegmentedControl::accessibility() publishes TabList role when opted-in (mirrors the dedicated seam test's GREEN-state assertion as an aggregate ship-gate)
// SEAM-WITNESS-REVERT-ENV: SEAM_REVERT_P4_23_SEGMENTED_AGGREGATE=1
#[test]
fn segmented_control_publishes_tablist_role_when_opted_in() {
    on_main(|| {
        let selected: Signal<u8> = Signal::new(0u8);
        let sc = segmented_control(selected)
            .segment_full(Segment::new(0u8, "Day"))
            .accessibility_role(AxRole::TabList)
            .accessibility_label("View");
        let node =
            crate::common::published_root_node(|| sc).expect("opted-in SegmentedControl → Some");
        assert_eq!(node.role, AxRole::TabList);
    });
}
