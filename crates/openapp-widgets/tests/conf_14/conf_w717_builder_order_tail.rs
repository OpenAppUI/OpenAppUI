//! w7-17: two builder-order leads inherited from w5-97, measured downstream.
use openapp_geo::{Point, Size};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{
    dock_area, dock_panel, spacer, splash_screen, DockArea, DockAxis, DockLayout, DockNode,
};
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=centering resolves against the constructor size and enqueues the same final WindowConfig position through the production dispatcher
#[test]
fn splash_size_and_centering_orders_publish_the_same_final_origin() {
    crate::common::on_main(|| {
        use openapp_platform::window::{
            drain_close_queue_for_test_support, drain_deferred_queue_for_test_support,
            install_production_dispatcher_for_test_support,
        };
        {
            let mut registry = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut registry,
                openapp_platform::__test_resets(),
            )
            .expect("register window reset owner");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after dispatcher teardown");
        }
        let _dispatcher = install_production_dispatcher_for_test_support();
        let size = Size {
            width: 640.0,
            height: 480.0,
        };
        let screen = Size {
            width: 1920.0,
            height: 1080.0,
        };
        let mut positions = Vec::new();
        // The size is the constructor's, so centering always resolves against
        // it; repeat the open to pin that the published origin is stable.
        for _ in 0..2 {
            let handle = splash_screen(spacer(), size)
                .centered_in(screen)
                .show()
                .unwrap();
            let pending = drain_deferred_queue_for_test_support();
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].0, handle.id());
            assert_eq!(pending[0].1.size, size);
            positions.push(pending[0].1.position);
            drop(handle);
            drain_close_queue_for_test_support();
        }
        drop(_dispatcher);
        {
            let mut registry = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut registry,
                openapp_platform::__test_resets(),
            )
            .expect("register window reset owner");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after dispatcher teardown");
        }
        assert_eq!(
            positions,
            vec![Some(Point::new(640.0, 300.0)); 2],
            "centering consumes the constructor size"
        );
    });
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=actual mounted DockPanel typed drops edit the caller's bound layout in both builder orders and both live/pending child construction worlds
#[test]
fn dock_panel_and_layout_orders_bind_the_same_actual_drop_mutator() {
    crate::common::on_main(|| {
        let mut outcomes = Vec::new();
        for retained in [false, true] {
            for reverse in [false, true] {
                let tree = DockLayout::Split {
                    axis: DockAxis::Horizontal,
                    children: [
                        openapp_widgets::DockPanelId::named("1"),
                        openapp_widgets::DockPanelId::named("2"),
                    ]
                    .into_iter()
                    .map(|id| DockNode::new(DockLayout::leaf(id), 1.0))
                    .collect(),
                };
                let layout = Signal::new_shared_payload(tree.clone());
                let bound = layout.clone();
                let build = move || {
                    let cx = openapp_widget::build_arena::current_build_arena()
                        .expect("both construction worlds publish a context");
                    assert_eq!(
                        cx.try_borrow_mut().is_ok(),
                        !retained,
                        "live adoption versus the guarded pending construction world"
                    );
                    let dock = dock_area(tree);
                    if reverse {
                        dock.panel(dock_panel(
                            openapp_widgets::DockPanelId::named("1"),
                            spacer(),
                        ))
                        .panel(dock_panel(
                            openapp_widgets::DockPanelId::named("2"),
                            spacer(),
                        ))
                        .layout(bound)
                    } else {
                        dock.layout(bound)
                            .panel(dock_panel(
                                openapp_widgets::DockPanelId::named("1"),
                                spacer(),
                            ))
                            .panel(dock_panel(
                                openapp_widgets::DockPanelId::named("2"),
                                spacer(),
                            ))
                    }
                };
                let app = if retained {
                    let dock = openapp_widget::build_arena::paint_build(build);
                    WidgetApp::new_once(move || WidgetApp::root(dock))
                } else {
                    WidgetApp::new_once(move || WidgetApp::root(build()))
                };
                let runtime = app.runtime(app.primary_window()).unwrap();
                let root = runtime.root().unwrap();
                let id = DockArea::panel_node_id_for_test_support(
                    runtime,
                    root,
                    openapp_widgets::DockPanelId::named("1"),
                )
                .expect("actual mounted panel");
                // Deliver through its mounted declaration.
                assert!(runtime
                    .arena()
                    .invoke_drop_target::<openapp_widgets::DockPanelId>(
                        id,
                        openapp_widgets::DockPanelId::named("1"),
                        openapp_geo::space::Point::new(0.0, 0.0)
                    ));
                outcomes.push((retained, reverse, matches!(layout.peek(), DockLayout::Float { panel, .. } if panel == openapp_widgets::DockPanelId::named("1"))));
            }
        }
        assert_eq!(
            outcomes,
            vec![
                (false, false, true),
                (false, true, true),
                (true, false, true),
                (true, true, true)
            ],
            "every actual drop edits the caller's final bound signal"
        );
    });
}
