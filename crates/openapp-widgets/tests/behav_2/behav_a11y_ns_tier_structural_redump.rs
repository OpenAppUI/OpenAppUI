#![forbid(unsafe_code)]
//! **a11y-airtight NS-tier — the live-VoiceOver structural RE-DUMP acceptance.**
//!
//! The first live VoiceOver session (the tier below every headless oracle: the
//! NSAccessibility role/property last-mile) exposed a cluster of published-tree
//! abnormalities. Each was fixed and pinned by a focused band-aid-immune witness
//! (`radio_group_behavior`, `behav_a11y_b1_inputs_publish_by_default`,
//! `ax_name_value_none_omission_witnesses`, `seam_p3_7_c4_*`,
//! `behav_a11y_dialog_modality_divergence`,
//! `behav_a11y_overlay_lifecycle_consumer`). This file is the SINGLE combined
//! re-dump those piecemeal witnesses do not provide: it reconstructs — through
//! the REAL publish path (`Widget::accessibility()` / `accessibility_items()`,
//! the `openapp_a11y::ax_node_to_accesskit` translator + a live
//! `accesskit_consumer` tree, and the overlay `install`→drain seam the runtime
//! uses) — the exact shapes the live tree carried, so a regression in ANY one of
//! the four leaves this acceptance RED. It mirrors the real VoiceOver tree, not
//! an approximation.
//!
//! The four re-dumped shapes:
//!   1. **radio_group** — the CONTAINER is a structural `AxRole::RadioGroup`
//!      (→ `NSAccessibilityRadioGroupRole`), NEVER a `RadioButton`; it carries
//!      no `state.selected` and (absent an explicit label) no name — the
//!      selection lives solely in the per-option item nodes, which stay intact.
//!      Those option nodes are also **FRAMED**: the same live session found the
//!      accessibility cursor's arrows skipping straight past the radio options
//!      in Accessibility Inspector, because every synthetic item published
//!      `bounds = None` and `accesskit_macos` reports `NSRect::ZERO` for a
//!      boundless node. The re-dump therefore resolves each option's frame
//!      through the LIVE consumer and pins it inside the group's own box, in
//!      painted order (the per-widget geometry witness is
//!      `behav_a11y_optioned_item_bounds_match_paint`).
//!   2. **placeholder-only text_field** — the accessible NAME is `None`
//!      (the placeholder is NOT the label); the placeholder rides the dedicated
//!      accesskit Placeholder channel (`ax_node_to_accesskit` → `set_placeholder`).
//!   3. **open modal_dialog** — translates to `accesskit::Role::Dialog` with
//!      `is_modal == true` at the accesskit tier (the NS mapping gate in the
//!      vendored adapter covers the `Dialog → AXGroup` last-mile leg separately).
//!   4. **toast overlay container** — the singular overlay container carries its
//!      localized layer name ("Notifications") through the live consumer, so a
//!      VoiceOver crossing announces the layer by identity, not a bare "group".
//!
//! AP#18 band-aid immunity is carried by the per-leg witnesses cited above
//! (reverting any fix re-REDs its owning witness AND this acceptance); this file
//! is the coupled regression net over the whole live-tree shape.

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;
use openapp_signals::{Signal, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::Widget;
use openapp_widget::{build_full_ax_tree_with_lookup_and_text, AxRelations, WindowAxState};
use openapp_widgets::Accessible as _;
use openapp_widgets::{radio_group, spacer, text_field, ModalDialog, RadioGroup, ToastQueue};

use openapp_geo::{Size, WidgetId};

#[allow(unused_imports)]
use crate::common;
use crate::toast_fixture::{AxDriver, ToastFixture};
use common::consumer_apply::ConsumerHarness;
use common::{on_main, paint_into_mock};

/// The box the re-dumped radio group is painted into. A NON-ZERO origin, so a
/// publisher that fed a screen-space option rect where a widget-local one
/// belongs would push the options clean out of their container's box.
const RADIO_BOX: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(30.0, 45.0),
        size: Size {
            width: 240.0,
            height: 160.0,
        },
    };
/// The physical-px window frame of the painted group — what the runtime's
/// `bounds_of` hands the publish walk (scale 1.0 in this dump).
const RADIO_WINDOW_BOUNDS: accesskit::Rect = accesskit::Rect {
    x0: RADIO_BOX.origin.x as f64,
    y0: RADIO_BOX.origin.y as f64,
    x1: (RADIO_BOX.origin.x + RADIO_BOX.size.width) as f64,
    y1: (RADIO_BOX.origin.y + RADIO_BOX.size.height) as f64,
};

/// Publish the (already-painted) radio group through the REAL full-tree builder
/// — the same `attach_items` → `compose_local_rect` → `set_bounds` leg the live
/// window runs — and return the snapshot plus the option node ids in item order
/// and the container's own node id.
fn radio_publish_snapshot(
    rg: &RadioGroup<Pick>,
) -> (
    accesskit::TreeUpdate,
    Vec<accesskit::NodeId>,
    accesskit::NodeId,
) {
    let group = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    let mut state = WindowAxState::new();
    let (_, __ax_items, _) = state.allocators_for_test();
    let update = build_full_ax_tree_with_lookup_and_text(
        &[group],
        |id: WidgetId| (id == group).then(|| Widget::accessibility(rg)).flatten(),
        |_id: WidgetId| -> Vec<WidgetId> { Vec::new() },
        |id: WidgetId| (id == group).then_some(RADIO_WINDOW_BOUNDS),
        |_id: WidgetId| AxRelations::default(),
        |_id: WidgetId| None,
        None,
        |id: WidgetId| {
            (id == group)
                .then(|| Widget::accessibility_items(rg))
                .flatten()
        },
        Some(__ax_items),
        1.0,
        None,
    )
    .into_accesskit();
    let group_id = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::RadioGroup)
        .map(|(id, _)| *id)
        .expect("the group's own node is in the snapshot");
    // Option ids in ITEM order — recovered from each node's own 0-based AccessKit
    // `position_in_set` stamp, so this never assumes an emission order.
    let mut options: Vec<(usize, accesskit::NodeId)> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::RadioButton)
        .map(|(id, n)| {
            (
                n.position_in_set()
                    .expect("every item node carries position_in_set"),
                *id,
            )
        })
        .collect();
    options.sort_by_key(|(pos, _)| *pos);
    let ids = options.into_iter().map(|(_, id)| id).collect();
    (update, ids, group_id)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Pick {
    A,
    B,
    C,
}

/// The whole live-VoiceOver tree, re-dumped through the real publish path in one
/// place. A regression in ANY of the four NS-tier fixes leaves this RED.
#[test]
fn ns_tier_live_tree_redump_all_four_shapes() {
    on_main(|| {
        // The compiled-in widget i18n catalog so `tr!` yields the real English
        // readout for the overlay layer name (idempotent).
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::caret::install_default_text_model_registry_factory();

        let scope = SignalScope::new();
        scope.run(|| {
            // ── 1. radio_group — structural RadioGroup container, no selected /
            //       no name echo, per-option items intact. ───────────────────
            let selected = Signal::<Pick>::new(Pick::B);
            let mut rg = radio_group(selected)
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie");

            let rg_node = <RadioGroup<Pick> as Widget>::accessibility(&rg)
                .expect("radio_group publishes its structural container node");
            assert_eq!(
                rg_node.role,
                AxRole::RadioGroup,
                "RE-DUMP #1: the radio_group CONTAINER is a structural \
                 AxRole::RadioGroup (→ NSAccessibilityRadioGroupRole), NOT a \
                 RadioButton. Got {:?}.",
                rg_node.role
            );
            assert!(
                !rg_node.state.selected,
                "RE-DUMP #1: the RadioGroup container carries NO state.selected — \
                 a container claiming selected made VoiceOver double-announce."
            );
            assert_eq!(
                rg_node.name, None,
                "RE-DUMP #1: with no explicit label the container is UNNAMED — no \
                 selected-child (Bravo) echo. Got {:?}.",
                rg_node.name
            );
            // The container's accesskit translation is a RadioGroup role with no
            // selected flag — the exact node the adapter maps to AXRadioGroup.
            let rg_ak = ax_node_to_accesskit(&rg_node);
            assert_eq!(
                rg_ak.role(),
                accesskit::Role::RadioGroup,
                "RE-DUMP #1: ax_node_to_accesskit maps the container to \
                 accesskit::Role::RadioGroup (the NS adapter's AXRadioGroup arm)."
            );
            // Options intact: three per-option item nodes, the seeded one selected.
            let items = <RadioGroup<Pick> as Widget>::accessibility_items(&rg)
                .expect("a non-empty radio_group publishes its per-option items");
            assert_eq!(
                items.items.len(),
                3,
                "RE-DUMP #1: all three options survive as per-option item nodes."
            );
            let selected_labels: Vec<_> = items
                .items
                .iter()
                // Heat 1 / U6-2 — the chosen option carries `checked: On`.
                .filter(|it| it.node.state.checked == Some(openapp_widget::AxToggle::On))
                .filter_map(|it| it.node.name.as_deref())
                .collect();
            assert_eq!(
                selected_labels,
                vec!["Bravo"],
                "RE-DUMP #1: the SELECTION lives on exactly the seeded per-option \
                 item node (Bravo), not on the container."
            );

            // RE-DUMP #1b — the options are REACHABLE: paint the group, publish
            // it through the real full-tree builder (the same
            // `attach_items` → `compose_local_rect` → `set_bounds` leg the live
            // window uses), and resolve each option's frame through the LIVE
            // consumer. `bounds = None` here IS the live abnormality: a
            // boundless node is `NSRect::ZERO` on macOS, which the a11y cursor
            // skips, Voice Control cannot click and the magnifier cannot track.
            let _geometry_rg_0 = crate::common::prepare_widget_geometry(&mut rg, RADIO_BOX);
            let _ = paint_into_mock(&rg, RADIO_BOX);
            let (snapshot, option_ids, group_id) = radio_publish_snapshot(&rg);
            let harness = ConsumerHarness::seed(snapshot);
            let group_box = harness
                .bounding_box_of(group_id)
                .expect("RE-DUMP #1b: the RadioGroup container resolves a frame");
            let mut last_top: Option<f64> = None;
            for (i, id) in option_ids.iter().enumerate() {
                let b = harness.bounding_box_of(*id).unwrap_or_else(|| {
                    panic!(
                        "RE-DUMP #1b: radio option {i} resolves NO frame through \
                         the consumer — this is the live-VoiceOver abnormality \
                         (a frameless option is NSRect::ZERO, so the \
                         accessibility cursor's arrows skip it and the user \
                         cannot reach it in Accessibility Inspector)."
                    )
                });
                assert!(
                    b.x1 > b.x0 && b.y1 > b.y0,
                    "RE-DUMP #1b: option {i}'s frame must be a non-empty rect, got {b:?}"
                );
                assert!(
                    b.x0 >= group_box.x0 - 1e-6
                        && b.y0 >= group_box.y0 - 1e-6
                        && b.x1 <= group_box.x1 + 1e-6
                        && b.y1 <= group_box.y1 + 1e-6,
                    "RE-DUMP #1b: option {i}'s frame {b:?} must lie inside the \
                     RadioGroup's own box {group_box:?} (the item rect is \
                     CONTAINER-relative)."
                );
                if let Some(prev) = last_top {
                    assert!(
                        b.y0 > prev,
                        "RE-DUMP #1b: the option frames must read top-to-bottom \
                         like the painted column (option {i} at y0 = {} follows \
                         {prev})",
                        b.y0
                    );
                }
                last_top = Some(b.y0);
            }

            // ── 2. placeholder-only text_field — name None, placeholder channel. ─
            let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .placeholder("you@example.com")
                .build();
            let tf_node = tf
                .accessibility()
                .expect("a text_field publishes a TextField node by default");
            assert_eq!(
                tf_node.role,
                AxRole::TextField,
                "RE-DUMP #2: the placeholder-only field is a TextField."
            );
            assert_eq!(
                tf_node.name, None,
                "RE-DUMP #2: the accessible NAME is None — the placeholder is a \
                 HINT, never the label (the live bug announced it as the label). \
                 Got {:?}.",
                tf_node.name
            );
            assert_eq!(
                tf_node.state.placeholder.as_deref(),
                Some("you@example.com"),
                "RE-DUMP #2: the placeholder rides state.placeholder."
            );
            let tf_ak = ax_node_to_accesskit(&tf_node);
            assert_eq!(
                tf_ak.label(),
                None,
                "RE-DUMP #2: at the accesskit tier the LABEL stays absent — the \
                 placeholder never leaks into the accessible name."
            );
            assert_eq!(
                tf_ak.placeholder(),
                Some("you@example.com"),
                "RE-DUMP #2: the placeholder publishes on the dedicated accesskit \
                 Placeholder channel (set_placeholder)."
            );

            // ── 3. open modal_dialog — Role::Dialog + is_modal at accesskit tier. ─
            let md: ModalDialog = openapp_widget::build_arena::detached_build(|| {
                ModalDialog::new(Signal::new(true), spacer())
                    .accessibility_role(AxRole::Dialog)
                    .accessibility_label("Confirm")
            });
            let md_node = <ModalDialog as Widget>::accessibility(&md)
                .expect("an open modal_dialog publishes its Dialog container node");
            assert_eq!(
                md_node.role,
                AxRole::Dialog,
                "RE-DUMP #3: the modal_dialog container is an AxRole::Dialog."
            );
            let md_ak = ax_node_to_accesskit(&md_node);
            assert_eq!(
                md_ak.role(),
                accesskit::Role::Dialog,
                "RE-DUMP #3: ax_node_to_accesskit maps it to accesskit::Role::Dialog \
                 (the vendored NS adapter maps Dialog → AXGroup for in-window \
                 overlays — covered by the NS-role-mapping gate)."
            );
            assert!(
                md_ak.is_modal(),
                "RE-DUMP #3: an OPEN modal_dialog translates to is_modal == true so \
                 AT clients confine focus traversal to the dialog subtree."
            );

            // ── 4. toast overlay container — localized layer name through the
            //       live consumer (the exact runtime install→drain path). ──────
            let queue = ToastQueue::new();
            let container_label = queue.accessibility().and_then(|node| node.name);
            assert_eq!(
                container_label.as_deref(),
                Some("Notifications"),
                "RE-DUMP #4: the ToastQueue supplies the localized layer name the \
                 runtime reads at install time."
            );

            let size = Size {
                width: 800.0,
                height: 600.0,
            };
            let fixture = ToastFixture::new(
                queue,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size,
                },
                &openapp_style::Theme::light(),
            );
            let mut driver = AxDriver::new(fixture.app, size);
            let snapshot = driver.activate();
            let container_id = snapshot
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == accesskit::Role::Group && n.label() == Some("Notifications")
                })
                .map(|(id, _)| *id)
                .expect("the overlay container node is present in the activation snapshot");
            let harness = ConsumerHarness::seed(snapshot);
            assert_eq!(
                harness.label_of(container_id).as_deref(),
                Some("Notifications"),
                "RE-DUMP #4: the consumer resolves the overlay container's name to \
                 the localized layer identity, so VoiceOver announces \
                 'Notifications', not a bare 'group'."
            );
        });
    });
}
