//! Current-base AX/key gaps, exercised through the published per-window route.
use openapp_geo::Size;
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_widget::{Accessible, Sizable, WidgetApp};
use openapp_widgets::{breadcrumb, column, time_picker, Time};
use openapp_widgets_testkit::on_main;
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
}
#[test]
fn a_published_breadcrumb_press_fires_the_segment_event() {
    on_main(|| {
        setup();
        let seen = Signal::new(None::<usize>);
        let event = seen.clone();
        let app = WidgetApp::new_once(move || {
            let path = breadcrumb(
                Signal::new(vec!["first".to_string(), "last".to_string()]),
                String::clone,
            )
            .accessibility_label("Path");
            let event = event.clone();
            path.clicked()
                .listen(move |value: &(usize, String)| event.set(Some(value.0)));
            WidgetApp::root(column().child(path))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 360.0,
                height: 180.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let tree = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let node = tree
            .nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| n.label() == Some("first"))
            .expect("published segment");
        assert!(
            node.supports_action(accesskit::Action::Click),
            "the published segment really offers press"
        );
        assert_eq!(
            h.ax_press("first"),
            Ok(()),
            "the per-window route accepts the declared action"
        );
        assert_eq!(
            seen.peek(),
            Some(0),
            "w6-09: published Breadcrumb Click has no live segment handler"
        );
    });
}
struct NoopAdapter;
impl openapp_widget::AdapterBackendSeal for NoopAdapter {}
impl openapp_widget::adapter_handle::AdapterBackend for NoopAdapter {
    fn update_if_active(&self, _: openapp_widget::AxTreeUpdate) {}
}
#[test]
fn the_list_reveal_handler_is_also_declared_on_its_published_item() {
    on_main(|| {
        setup();
        let list = openapp_widgets::list_view(
            openapp_model::VecModel::from((0..20).map(|i| format!("row {i}")).collect::<Vec<_>>()),
            |v: &String, _| openapp_widgets::text(v.clone()),
        )
        .height(80.0);
        let scroll = list.controller().clone();
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(list)));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 360.0,
                height: 180.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let window = h.window_id();
        let tree = h
            .app()
            .runtime(window)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        // The last overscan row is published but lies below the viewport;
        // revealing it must move the actual scroll controller.
        let (id, node) = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.position_in_set().is_some())
            .max_by_key(|(_, n)| n.position_in_set())
            .expect("published overscan item");
        assert!(
            node.bounds().unwrap().y1 > 80.0,
            "fixture: reveal requires actual scrolling"
        );
        let declared = node.supports_action(accesskit::Action::ScrollIntoView);
        assert_eq!(scroll.offset_signal().peek().y, 0.0);
        let router = std::sync::Arc::new(openapp_widget::register_action_handler(|_| {}));
        h.app_mut().runtime_mut(window).unwrap().set_adapter_handle(
            openapp_widget::adapter_handle::AdapterHandle::new(
                Box::new(NoopAdapter),
                router.clone(),
            ),
        );
        router.at_thread_send(accesskit::ActionRequest {
            action: accesskit::Action::ScrollIntoView,
            target_tree: accesskit::TreeId::ROOT,
            target_node: *id,
            data: None,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            scroll.offset_signal().peek().y > 0.0,
            "control: the existing production item handler actually reveals the offscreen row"
        );
        assert!(
            declared,
            "w6-09: the production list reveal handler is absent from its published action set"
        );
    });
}
fn clock_key(key: Key, endpoint: bool) {
    on_main(move || {
        setup();
        let value = Signal::new(Time::from_hms(5, 12, 0));
        let bound = value.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(column().child(time_picker(bound.clone()).accessibility_label("Clock")))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 360.0,
                height: 180.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(h.ax_focus("Clock"));
        let node = || {
            h.app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit()
                .nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some("Clock"))
                .unwrap()
                .1
        };
        let before = node();
        let initial = before.numeric_value().unwrap();
        let want = match key {
            Key::Home => before.min_numeric_value().unwrap(),
            Key::End => before.max_numeric_value().unwrap(),
            Key::PageUp => (initial + 10.0).min(before.max_numeric_value().unwrap()),
            Key::PageDown => (initial - 10.0).max(before.min_numeric_value().unwrap()),
            _ => unreachable!(),
        };
        assert_ne!(initial, want, "fixture must require an actual value change");
        let old = value.peek();
        h.press_key(key.clone());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit()
            .nodes
            .into_iter()
            .find(|(_, n)| n.label() == Some("Clock"))
            .unwrap()
            .1;
        if endpoint {
            assert_eq!(
                after.numeric_value(),
                Some(want),
                "w6-09: SpinButton {key:?} must reach its published endpoint"
            );
        } else {
            assert_ne!(value.peek(), old);
            assert_eq!(after.numeric_value(), Some(want), "w6-09: SpinButton {key:?} must step the active field by ten, clamped to its published range");
        }
    });
}
#[test]
fn time_picker_home_reaches_the_active_field_minimum() {
    clock_key(Key::Home, true);
}
#[test]
fn time_picker_end_reaches_the_active_field_maximum() {
    clock_key(Key::End, true);
}
#[test]
fn time_picker_page_up_changes_the_active_field() {
    clock_key(Key::PageUp, false);
}
#[test]
fn time_picker_page_down_changes_the_active_field() {
    clock_key(Key::PageDown, false);
}
