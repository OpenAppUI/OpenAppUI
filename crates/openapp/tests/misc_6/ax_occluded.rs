//! Accessibility activation is application work even when no pixels can be drawn.
use openapp::{button, Size, Widget, WidgetApp};
use openapp_platform::{query::Query, App, AxGesture, WindowId};
use openapp_test_worker::on_main;
use std::{cell::Cell, rc::Rc};
#[test]
fn accessibility_press_runs_in_an_occluded_window_without_a_paint_frame() {
    on_main(|| {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let app = WidgetApp::new(move || {
            let count = count.clone();
            let control = button("Background action");
            control
                .clicked()
                .listen(move |_| count.set(count.get() + 1));
            WidgetApp::root(control)
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let target = h
            .find(Query::label("Background action"))
            .unique_ax()
            .unwrap()
            .target;
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        assert!(!h.app().window_needs_redraw(WindowId::MAIN));
        assert!(h
            .app_mut()
            .ax_perform(WindowId::MAIN, target, AxGesture::Press));
        assert_eq!(calls.get(), 0);
        h.app_mut().about_to_wait();
        assert_eq!(
            calls.get(),
            1,
            "native accessibility work cannot wait for an impossible paint"
        );
        assert!(!h.app().window_needs_redraw(WindowId::MAIN));
    });
}

#[test]
fn occluded_accessibility_activation_publishes_once_then_returns_to_idle() {
    on_main(|| {
        use openapp_widget::{adapter_handle::AdapterDemand, test_support::MockAccessKitAdapter};
        let app = WidgetApp::new(|| WidgetApp::root(button("Background tree")));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let adapter = MockAccessKitAdapter::new();
        adapter.set_demand(AdapterDemand::FullTree);
        h.app_mut()
            .inner_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_adapter_handle(adapter.clone().into_adapter_handle());
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        h.app_mut().about_to_wait();
        let updates = adapter.recorded_updates();
        assert_eq!(
            updates.len(),
            1,
            "initial AT tree cannot require a visible frame"
        );
        assert!(updates[0].tree.is_some());
        assert!(updates[0]
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Background tree")));
        adapter.set_demand(AdapterDemand::Incremental);
        for _ in 0..3 {
            assert!(matches!(
                h.app_mut().about_to_wait(),
                openapp_platform::NextWake::Idle
            ));
        }
        assert_eq!(
            adapter.recorded_updates().len(),
            1,
            "settled background AT must not spin or rebuild"
        );
        assert!(!h.app().window_needs_redraw(WindowId::MAIN));
        h.app_mut().set_headless_occluded(WindowId::MAIN, false);
        assert!(
            h.app().window_needs_redraw(WindowId::MAIN),
            "unocclusion retains visual paint debt"
        );
        h.tick_until_idle();
    });
}

#[test]
fn occluded_accessibility_action_publishes_its_updated_value_without_painting() {
    on_main(|| {
        use openapp_widget::test_support::MockAccessKitAdapter;
        let count = openapp::Signal::new(0usize);
        let signal = count.clone();
        let app = WidgetApp::new(move || {
            let label = signal.clone();
            let action = signal.clone();
            let b = button(openapp::derived(move || {
                format!("Background count {}", label.get())
            }));
            b.clicked().listen(move |_| action.update(|n| *n += 1));
            WidgetApp::root(b)
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let target = h
            .find(Query::label("Background count 0"))
            .unique_ax()
            .unwrap()
            .target;
        let adapter = MockAccessKitAdapter::new();
        h.app_mut()
            .inner_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_adapter_handle(adapter.clone().into_adapter_handle());
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        adapter.set_demand(openapp_widget::adapter_handle::AdapterDemand::FullTree);
        h.app_mut().about_to_wait();
        adapter.set_demand(openapp_widget::adapter_handle::AdapterDemand::Incremental);
        adapter.clear_recorded_updates();
        assert!(h
            .app_mut()
            .ax_perform(WindowId::MAIN, target, AxGesture::Press));
        h.app_mut().about_to_wait();
        assert_eq!(count.peek(), 1);
        assert!(
            h.find(Query::label("Background count 1"))
                .unique_ax()
                .is_some(),
            "live label metadata did not update"
        );
        let updates = adapter.recorded_updates();
        assert!(
            updates
                .iter()
                .flat_map(|u| &u.nodes)
                .any(|(_, n)| n.label() == Some("Background count 1")),
            "published updates: {updates:?}"
        );
        assert!(!h.app().window_needs_redraw(WindowId::MAIN));
        assert!(matches!(
            h.app_mut().about_to_wait(),
            openapp_platform::NextWake::Idle
        ));
        adapter.clear_recorded_updates();
        count.set(2);
        h.app_mut().about_to_wait();
        assert!(
            adapter
                .recorded_updates()
                .iter()
                .flat_map(|u| &u.nodes)
                .any(|(_, n)| n.label() == Some("Background count 2")),
            "background model writes must reach the active AT client too"
        );
        assert!(matches!(
            h.app_mut().about_to_wait(),
            openapp_platform::NextWake::Idle
        ));
    });
}

#[test]
fn occluded_accessibility_action_opens_and_publishes_a_modal() {
    on_main(|| {
        let visible = openapp::Signal::new(false);
        let state = visible.clone();
        let app = WidgetApp::new(move || {
            let open = state.clone();
            let b = button("Open background dialog");
            b.clicked().listen(move |_| open.set(true));
            WidgetApp::root(
                openapp::column().child(b).child(
                    openapp::modal_dialog(state.clone(), openapp::text("Background dialog body"))
                        .title("Background dialog"),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.0,
            height: 600.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let target = h
            .find(Query::label("Open background dialog"))
            .unique_ax()
            .unwrap()
            .target;
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        assert!(h
            .app_mut()
            .ax_perform(WindowId::MAIN, target, AxGesture::Press));
        h.app_mut().about_to_wait();
        assert!(visible.peek());
        assert!(h
            .find(Query::role(
                openapp::AxRole::Dialog,
                Some("Background dialog")
            ))
            .unique_ax()
            .is_some());
        assert!(!h.app().window_needs_redraw(WindowId::MAIN));
        assert!(
            matches!(
                h.app_mut().about_to_wait(),
                openapp_platform::NextWake::Idle
            ),
            "a hidden modal transition must not spin"
        );
    });
}

#[test]
fn occluded_queued_accessibility_action_rechecks_a_newly_disabled_target() {
    on_main(|| {
        let disabled = openapp::Signal::new(false);
        let state = disabled.clone();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let app = WidgetApp::new(move || {
            let count = count.clone();
            let b = button("Disable before delivery").disabled(state.clone());
            b.clicked().listen(move |_| count.set(count.get() + 1));
            WidgetApp::root(b)
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let target = h
            .find(Query::label("Disable before delivery"))
            .unique_ax()
            .unwrap()
            .target;
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        assert!(h
            .app_mut()
            .ax_perform(WindowId::MAIN, target, AxGesture::Press));
        disabled.set(true);
        h.app_mut().about_to_wait();
        assert_eq!(
            calls.get(),
            0,
            "queued AT requests must respect live eligibility"
        );
    });
}

#[test]
fn occluded_queued_accessibility_action_drops_a_retired_signal_owned_target() {
    on_main(|| {
        let visible = openapp::Signal::new(true);
        let state = visible.clone();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let app = WidgetApp::new(move || {
            let state = state.clone();
            let count = count.clone();
            WidgetApp::root(openapp::show(
                move || state.get(),
                move || {
                    // This label's scope is disposed when the branch leaves. A stale
                    // request must never read its old widget's accessibility metadata.
                    let label = openapp::Signal::new("Retire before delivery".to_string());
                    let count = count.clone();
                    let b = button(label);
                    b.clicked().listen(move |_| count.set(count.get() + 1));
                    b
                },
            ))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let target = h
            .find(Query::label("Retire before delivery"))
            .unique_ax()
            .unwrap()
            .target;
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        assert!(h
            .app_mut()
            .ax_perform(WindowId::MAIN, target, AxGesture::Press));
        visible.set(false);
        h.app_mut().about_to_wait();
        assert_eq!(calls.get(), 0);
        assert!(h
            .find(Query::label("Retire before delivery"))
            .unique_ax()
            .is_none());
    });
}

#[test]
fn occluded_accessibility_mounts_and_retires_a_reactive_modal_host_in_one_update() {
    on_main(|| {
        let visible = openapp::Signal::new(false);
        let state = visible.clone();
        let app = WidgetApp::new(move || {
            let open = state.clone();
            let read = state.clone();
            let render = state.clone();
            let b = button("Open lazy dialog");
            b.clicked().listen(move |_| open.set(true));
            WidgetApp::root(openapp::column().child(b).child(openapp::dynamic(
                read,
                (),
                move |is_open, _| -> Box<dyn openapp::Widget> {
                    if *is_open {
                        let close = render.clone();
                        let done = button("Close lazy dialog");
                        done.clicked().listen(move |_| close.set(false));
                        openapp::modal_dialog(render.clone(), done)
                            .title("Lazy dialog")
                            .into_boxed_widget()
                    } else {
                        openapp::column().into_boxed_widget()
                    }
                },
            )))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 800.0,
            height: 600.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.app_mut().set_headless_occluded(WindowId::MAIN, true);
        for label in [
            "Open lazy dialog",
            "Close lazy dialog",
            "Open lazy dialog",
            "Close lazy dialog",
        ] {
            let target = h.find(Query::label(label)).unique_ax().unwrap().target;
            assert!(h
                .app_mut()
                .ax_perform(WindowId::MAIN, target, AxGesture::Press));
            h.app_mut().about_to_wait();
            assert_eq!(
                h.find(Query::role(openapp::AxRole::Dialog, Some("Lazy dialog")))
                    .unique_ax()
                    .is_some(),
                visible.peek()
            );
            assert!(!h.app().window_needs_redraw(WindowId::MAIN));
        }
        assert!(matches!(
            h.app_mut().about_to_wait(),
            openapp_platform::NextWake::Idle
        ));
        h.app_mut().set_headless_occluded(WindowId::MAIN, false);
        h.tick_until_idle();
    });
}
