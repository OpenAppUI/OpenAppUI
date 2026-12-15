//! The hotkey carries its dispatch subject across the deferred frame.
use openapp_platform::{App, Key, Modifiers, WindowId};
use openapp_widget::WidgetApp;
fn id(raw: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(raw).unwrap())
}

#[test]
fn second_window_hotkey_keeps_its_event_subject_when_focus_changes_before_poll() {
    crate::common::on_main(|| {
        let first = id(611);
        let second = id(612);
        let _first = WidgetApp::new_as(first, || WidgetApp::root(openapp_widgets::text("First")));
        let mut app =
            WidgetApp::new_as(second, || WidgetApp::root(openapp_widgets::text("Second")));
        let _dispatcher =
            openapp_platform::window::install_production_dispatcher_for_test_support();
        let _handle =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        openapp_platform::window::set_focused_window_for_test_support(Some(first));
        let event = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("I".into()),
            modifiers: Modifiers::ACCELERATOR | Modifiers::SHIFT,
            repeat: false,
        }
        .build();
        assert_eq!(
            app.on_event(second, &event),
            openapp_platform::EventResult::Handled
        );
        assert!(openapp_platform::poll_devtools_hotkey());
        let queued = openapp_platform::window::drain_deferred_queue_for_test_support();
        assert_eq!(queued.len(), 1, "one keystroke queues one tool");
        assert_eq!(
            queued[0].1.owner,
            Some(second),
            "the tool inspects the event window, not a later focus sample"
        );
        assert_ne!(queued[0].1.owner, Some(first));
    });
}

#[test]
fn monitor_hotkey_captures_focus_when_fired_before_focus_is_lost() {
    crate::common::on_main(|| {
        let owner = id(621);
        let _app = WidgetApp::new_as(owner, || WidgetApp::root(openapp_widgets::text("Owner")));
        let _dispatcher =
            openapp_platform::window::install_production_dispatcher_for_test_support();
        let _handle =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        openapp_platform::window::set_focused_window_for_test_support(Some(owner));
        openapp_devtools::signal_hotkey(openapp_platform::focused_window());
        openapp_platform::window::set_focused_window_for_test_support(None);
        assert!(openapp_platform::poll_devtools_hotkey());
        let queued = openapp_platform::window::drain_deferred_queue_for_test_support();
        assert_eq!(
            queued.len(),
            1,
            "the captured hotkey subject survives until the frame poll"
        );
        assert_eq!(queued[0].1.owner, Some(owner));
    });
}
