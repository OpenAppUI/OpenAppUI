//! Current-API REDs: real mounted editor AX roots and rootless popup state.
//! Proposed intake: openapp-widgets/tests/conf_3; no new production/__test-support API.
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::{CellAddr, CellContent, SparseGridModel};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{AxTarget, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{pseudo, OverlayOrigin, Popup, PopupAnchor, Runtime};
use openapp_widgets::{button, SheetView};
use openapp_widgets_testkit::on_main;
use std::num::NonZeroU64;
const VIEW: Size = Size {
    width: 500.0,
    height: 300.0,
};
const CELL: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(44.0, 22.0),
    size: Size {
        width: 80.0,
        height: 20.0,
    },
};
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
}
fn frame(runtime: &mut Runtime, events: &[UiEvent]) -> MockPainter {
    let mut painter = MockPainter::new();
    runtime.tick(events, VIEW, &mut painter);
    painter
}
fn receiving_window(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}

/// Mirrors the shipped GR6 SheetView editing fixture: select actual cell (0,0),
/// type through normal dispatch, and let the normal GridEditControl owner mount
/// its real GridCellEditor/TextField subtree. No editor ID or AX node is forged.
fn mounted_editor(raw: u64) -> (Runtime, WidgetId, WidgetId) {
    setup();
    let mut runtime = Runtime::new(receiving_window(raw));
    let sheet = runtime.scope_run(|| SheetView::new(SparseGridModel::<CellContent>::new()));
    let (host, handle) = runtime.insert_dyn_scoped(Box::new(sheet));
    runtime.set_root(host);
    runtime.focus_mut().focus(handle);
    let _ = frame(&mut runtime, &[]);
    let _ = frame(
        &mut runtime,
        &[openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(84.0, 32.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()],
    );
    assert_eq!(
        runtime.grid_editor_mount_count(),
        0,
        "cell selection alone is not an editor"
    );
    let paint = frame(
        &mut runtime,
        &[openapp_platform::input_recipe::TextInput {
            text: "5".to_owned(),
        }
        .build()],
    );
    assert_eq!(runtime.grid_editor_mount_count(), 1);
    let editor = runtime
        .grid_editor_id_for_host(host)
        .expect("ordinary runtime owner mounted an editor");
    let children = {
        let arena = runtime.arena();
        let mut children = Vec::new();
        arena
            .get(editor)
            .expect("mounted editor arena node")
            .children(&mut children);
        children
    };
    assert_eq!(children.len(), 1);
    let field = children[0];
    assert_eq!(
        runtime.arena().get(field).unwrap().type_name(),
        "TextField",
        "the editor is the shipped field, not a synthetic grid AX item"
    );
    assert_eq!(
        runtime.focus().focused().map(|focused| focused.id()),
        Some(field)
    );
    let field_bounds = runtime
        .bounds_for_test_support()
        .get(field)
        .expect("real committed field geometry");
    assert!(field_bounds.size.width > 0.0 && field_bounds.size.height > 0.0);
    let field_decl = runtime
        .arena()
        .get(field)
        .unwrap()
        .accessibility()
        .expect("real field declares AX");
    assert_eq!(field_decl.role, openapp_a11y::AxRole::TextField);
    let sheet = runtime.widget::<SheetView>(host).unwrap();
    assert_eq!(
        sheet.editing_cell_signal().peek(),
        Some(CellAddr::new(0, 0))
    );
    assert_eq!(sheet.edit_buffer_peek_for_test(), "5");
    drop(sheet);
    assert!(
        paint
            .paragraph_calls()
            .any(|(point, size)| CELL.contains(point) && size.width > 0.0),
        "the real field painted its live buffer in the selected cell"
    );
    (runtime, editor, field)
}

#[test]
fn a_real_mounted_grid_editor_is_in_the_full_accessibility_tree() {
    on_main(|| {
        let (runtime, editor, field) = mounted_editor(40301);
        assert_ne!(editor, field);
        let update = runtime.publish_full_ax_tree().into_accesskit();
        assert!(update.nodes.iter().any(|(id, _)| id.0 == field.raw().get()),
            "the actual mounted TextField WidgetId must be in full AX roots; synthetic grid cells do not replace it");
        let node = &update
            .nodes
            .iter()
            .find(|(id, _)| id.0 == field.raw().get())
            .unwrap()
            .1;
        assert_eq!(node.role(), accesskit::Role::TextInput);
        assert_eq!(node.value(), Some("5"));
        assert!(node.bounds().is_some());
    });
}

#[test]
fn a_real_mounted_grid_editor_is_an_accessibility_widget_hit() {
    on_main(|| {
        let (runtime, _, field) = mounted_editor(40302);
        let hits = runtime.ax_hits();
        let hit = hits
            .iter()
            .find(|hit| matches!(hit.target, AxTarget::Widget(id) if id == field));
        assert!(
            hit.is_some(),
            "AX hits must contain the actual mounted editor field, not only synthetic grid items"
        );
        let hit = hit.unwrap();
        assert_eq!(hit.node.role, openapp_a11y::AxRole::TextField);
        // This fixture has no ancestor scroll/transform: compare native AX with
        // committed editor numbers independently, preserving exact Option equality.
        fn components<S>(rect: openapp_geo::space::Rect<S>) -> (f32, f32, f32, f32) {
            (
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            )
        }
        assert_eq!(
            hit.bounds.map(components),
            runtime.bounds_for_test_support().get(field).map(components)
        );
    });
}

#[test]
fn a_live_popup_still_produces_own_disabled_state_after_the_connected_root_is_removed() {
    on_main(|| {
        setup();
        let disabled = Signal::new(false);
        let mut runtime = Runtime::new(receiving_window(40303));
        let connected = runtime.scope_run(|| button("Connected body"));
        let root = runtime.insert_dyn_scoped(Box::new(connected)).0;
        runtime.set_root(root);
        let popup = runtime.scope_run(|| {
            Popup::new(button("Detached control").disabled(disabled.clone()))
                .anchor(PopupAnchor::window_center())
        });
        let popup = runtime.push_popup(popup, OverlayOrigin::Window);
        let _ = frame(&mut runtime, &[]);
        let child = {
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena
                .get(popup.widget_id())
                .unwrap()
                .children(&mut children);
            assert_eq!(children.len(), 1);
            children[0]
        };
        let bits = |runtime: &Runtime| runtime.arena().pseudo_state_bits(child);
        assert_eq!(bits(&runtime) & pseudo::DISABLED, 0);
        disabled.set(true);
        let _ = frame(&mut runtime, &[]);
        assert_ne!(
            bits(&runtime) & pseudo::DISABLED,
            0,
            "positive normal-frame producer before root removal"
        );
        disabled.set(false);
        let _ = frame(&mut runtime, &[]);
        assert_eq!(bits(&runtime) & pseudo::DISABLED, 0);
        runtime.remove_widget(root);
        let _ = frame(&mut runtime, &[]);
        assert!(runtime.root().is_none());
        assert!(runtime.arena().get(root).is_none());
        assert_eq!(
            runtime.popup_stack_topmost_id(),
            Some(popup),
            "window-origin popup remains actually mounted"
        );
        assert!(runtime.arena().get(child).is_some());
        disabled.set(true);
        let _ = frame(&mut runtime, &[]);
        assert_ne!(bits(&runtime) & pseudo::DISABLED, 0,
            "State root enumeration and its normal-frame caller must not require a connected main root");
        assert_eq!(
            bits(&runtime) & pseudo::DISABLED_INHERITED,
            0,
            "an own-disabled popup child does not invent disabled ancestry"
        );
    });
}

use openapp_widget::{adapter_handle::AdapterDemand, test_support::MockAccessKitAdapter};
use openapp_widgets_testkit::consumer_apply::ConsumerHarness;

fn adapter_frame(
    runtime: &mut Runtime,
    adapter: &MockAccessKitAdapter,
    demand: AdapterDemand,
    events: &[UiEvent],
) -> accesskit::TreeUpdate {
    adapter.set_demand(demand);
    adapter.clear_recorded_updates();
    let _ = frame(runtime, events);
    let mut updates = adapter.recorded_updates();
    assert_eq!(
        updates.len(),
        1,
        "one production frame must forward one requested adapter update"
    );
    updates.pop().unwrap()
}
fn assert_accumulated_tree_matches(consumer: &ConsumerHarness, snapshot: accesskit::TreeUpdate) {
    let ids: Vec<_> = snapshot.nodes.iter().map(|(id, _)| *id).collect();
    assert!(!ids.is_empty());
    let reference = ConsumerHarness::seed(snapshot);
    for id in ids {
        assert!(
            consumer.has_node(id),
            "reference node {id:?} must already exist in the accumulated consumer"
        );
        assert_eq!(
            consumer.child_ids_of(id),
            reference.child_ids_of(id),
            "child-list parity for {id:?}"
        );
        assert_eq!(
            consumer.bounding_box_of(id),
            reference.bounding_box_of(id),
            "bounds parity for {id:?}"
        );
        assert_eq!(
            consumer.label_of(id),
            reference.label_of(id),
            "label parity for {id:?}"
        );
    }
}

#[test]
fn mounted_grid_editor_edits_and_removal_reach_an_active_consumer_without_orphans() {
    on_main(|| {
        let (mut runtime, editor, field) = mounted_editor(40304);
        let host = runtime.root().unwrap();
        let adapter = MockAccessKitAdapter::new();
        runtime.set_adapter_handle(adapter.clone().into_adapter_handle());
        let activation = adapter_frame(&mut runtime, &adapter, AdapterDemand::FullTree, &[]);
        let window = activation
            .tree
            .as_ref()
            .expect("activation is a real full tree")
            .root;
        let field_ax = activation
            .nodes
            .iter()
            .find(|(id, _)| id.0 == field.raw().get())
            .map(|(id, node)| {
                assert_eq!(node.role(), accesskit::Role::TextInput);
                assert_eq!(node.value(), Some("5"));
                *id
            })
            .expect("activation must publish the actual mounted editor field");
        let mut consumer = ConsumerHarness::seed(activation);
        assert!(consumer.has_node(field_ax));
        assert!(
            consumer.child_ids_of(window).contains(&field_ax),
            "the transparent editor host floats its actual TextField under the Window"
        );
        assert!(consumer.bounding_box_of(field_ax).is_some());

        let edited = adapter_frame(
            &mut runtime,
            &adapter,
            AdapterDemand::Incremental,
            &[openapp_platform::input_recipe::TextInput {
                text: "7".to_owned(),
            }
            .build()],
        );
        assert_eq!(
            runtime.grid_editor_id_for_host(host),
            Some(editor),
            "editing retains the mounted subtree"
        );
        assert_eq!(
            runtime
                .widget::<SheetView>(host)
                .unwrap()
                .edit_buffer_peek_for_test(),
            "57"
        );
        let field_update = edited
            .nodes
            .iter()
            .find(|(id, _)| *id == field_ax)
            .expect("the actual edit republishes the live field through the adapter");
        assert_eq!(field_update.1.value(), Some("57"));
        // Apply only the production adapter update to the existing consumer.
        // A separately built full reference is never applied to repair it.
        consumer
            .apply(edited)
            .expect("the edited field update must not orphan text or widget nodes");
        assert!(consumer.has_node(field_ax));
        assert_accumulated_tree_matches(&consumer, runtime.publish_full_ax_tree().into_accesskit());
        let mut removed_nodes = vec![field_ax];
        let mut cursor = 0;
        while cursor < removed_nodes.len() {
            let id = removed_nodes[cursor];
            cursor += 1;
            for child in consumer.child_ids_of(id) {
                assert!(
                    !removed_nodes.contains(&child),
                    "real consumer descendants must be acyclic"
                );
                removed_nodes.push(child);
            }
        }
        let removed = adapter_frame(
            &mut runtime,
            &adapter,
            AdapterDemand::Incremental,
            &[openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()],
        );
        assert_eq!(
            runtime.grid_editor_mount_count(),
            0,
            "normal Escape cancels the actual edit"
        );
        assert!(runtime.arena().get(editor).is_none());
        assert!(runtime.arena().get(field).is_none());
        consumer
            .apply(removed)
            .expect("editor teardown must deliver a coherent production update");
        for id in removed_nodes {
            assert!(
                !consumer.has_node(id),
                "removed editor/text descendant {id:?} must leave the live consumer"
            );
        }
        assert!(
            !consumer.child_ids_of(window).contains(&field_ax),
            "Window cannot retain a stale editor child"
        );
        assert_accumulated_tree_matches(&consumer, runtime.publish_full_ax_tree().into_accesskit());
    });
}

fn only_popup_child(runtime: &Runtime, popup: openapp_widget::PopupId) -> WidgetId {
    let arena = runtime.arena();
    let mut children = Vec::new();
    arena
        .get(popup.widget_id())
        .unwrap()
        .children(&mut children);
    assert_eq!(children.len(), 1);
    children[0]
}
#[test]
fn pending_required_anchor_excludes_popup_ax_before_retirement_but_optional_center_survives() {
    on_main(|| {
        setup();
        let mut runtime = Runtime::new(receiving_window(40305));
        let owner = runtime.scope_run(|| button("Live anchor owner"));
        let owner = runtime.insert_dyn_scoped(Box::new(owner)).0;
        runtime.set_root(owner);
        let _ = frame(&mut runtime, &[]);
        let required = runtime.scope_run(|| {
            Popup::new(button("Required anchor popup"))
                .anchor(PopupAnchor::below())
                .anchor_target(owner)
        });
        let required = runtime.push_popup(required, OverlayOrigin::Node(owner));
        let optional = runtime.scope_run(|| {
            Popup::new(button("Optional centered popup")).anchor(PopupAnchor::window_center())
        });
        let optional = runtime.push_popup(optional, OverlayOrigin::Node(owner));
        let _ = frame(&mut runtime, &[]);
        assert_eq!(runtime.popup_stack_depth(), 2);
        let required_child = only_popup_child(&runtime, required);
        let optional_child = only_popup_child(&runtime, optional);
        let visible = |update: &accesskit::TreeUpdate, widget: WidgetId| {
            update
                .nodes
                .iter()
                .any(|(id, _)| id.0 == widget.raw().get())
        };
        let has_hit = |runtime: &Runtime, widget: WidgetId| {
            runtime
                .ax_hits()
                .iter()
                .any(|hit| matches!(hit.target, AxTarget::Widget(id) if id == widget))
        };
        let before = runtime.publish_full_ax_tree().into_accesskit();
        assert!(visible(&before, required_child) && visible(&before, optional_child));
        assert!(has_hit(&runtime, required_child) && has_hit(&runtime, optional_child));
        runtime.remove_widget(owner);
        assert!(
            runtime.arena().get(owner).is_some(),
            "required owner is queued, not physically retired"
        );
        assert!(
            runtime.arena().get(required_child).is_some()
                && runtime.arena().get(optional_child).is_some()
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            2,
            "read-only consumers precede lifecycle retirement"
        );
        let pending = runtime.publish_full_ax_tree().into_accesskit();
        assert!(!visible(&pending, required_child),
            "a queued required anchor makes its separately owned popup ineligible before physical retirement");
        assert!(
            !has_hit(&runtime, required_child),
            "AX hit eligibility agrees with full publish before the next frame"
        );
        assert!(visible(&pending, optional_child) && has_hit(&runtime, optional_child),
            "a centered popup's optional Node cascade hint may disappear without making it a required owner");
        assert_eq!(
            runtime.popup_stack_depth(),
            2,
            "AX reads must not perform owner-table mutation"
        );
        let _ = frame(&mut runtime, &[]);
        assert!(runtime.arena().get(owner).is_none());
        assert!(runtime.arena().get(required.widget_id()).is_none());
        assert_eq!(runtime.popup_stack_topmost_id(), Some(optional));
        assert!(runtime.arena().get(optional_child).is_some());
        let after = runtime.publish_full_ax_tree().into_accesskit();
        assert!(!visible(&after, required_child) && visible(&after, optional_child));
    });
}
