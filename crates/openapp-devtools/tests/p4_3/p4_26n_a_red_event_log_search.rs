#![cfg(feature = "widget-body")]
use crate::common::{event_log_probe::Probe, on_main};

#[test]
fn event_log_search_bar_exists_in_pane_chrome() {
    on_main(|| {
        let probe = Probe::new();
        let tree = probe
            .0
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert!(tree
            .nodes
            .iter()
            .any(|(_, n)| n.role() == accesskit::Role::TextInput));
    });
}
#[test]
fn event_log_search_filters_visible_rows() {
    on_main(|| {
        let mut probe = Probe::new();
        assert_eq!(probe.rows().len(), 5);
        probe.set_query("SIGNAL::SET");
        assert_eq!(probe.rows(), ["third signal::set β", "first signal::set α"]);
        probe.set_query("no match");
        assert!(probe.rows().is_empty());
    });
}
#[test]
fn event_log_search_clear_restores_full_list() {
    on_main(|| {
        let mut probe = Probe::new();
        let original = probe.rows();
        probe.set_query("signal::set");
        assert_eq!(probe.rows().len(), 2);
        probe.0.click_label("Reset filter");
        {
            let __w606_frame_h = &mut (probe.0);
            let __w606_frame_count: u64 = 3;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        assert_eq!(probe.query().peek(), "");
        assert_eq!(probe.rows(), original, "clear restores newest-first order");
    });
}

#[test]
fn filtered_live_arrivals_preserve_scrolled_anchor_and_backlog_reaches_idle() {
    on_main(|| {
        use openapp_devtools::{current_subscriber_handle, install_devtools_with, DevToolsConfig};
        use openapp_platform::App as _;
        use openapp_trace::{Subscriber, Trace};
        install_devtools_with(DevToolsConfig::default().with_capacity(256));
        let _observer = openapp_trace::DevToolsScopeGuard::new();
        let controller = openapp_widgets::ScrollController::new();
        let mut probe = Probe::with_scroll(Vec::new(), controller.clone());
        let emit = |name: &'static str, count: u64| {
            let _origin =
                openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(1));
            let mut sub = current_subscriber_handle().unwrap().lock().unwrap();
            for time in 0..count {
                sub.on_trace(Trace::Event {
                    name,
                    parent: None,
                    fields: &[],
                    wall_time_ns: time,
                });
            }
        };
        probe.set_query("matching");
        emit("app::matching", 100);
        // This standalone pane uses MAIN, not the production secondary window.
        // Deliver its one initial ring wake; subsequent backlog paints must be
        // requested by the pane itself, without repeated forced invalidation.
        probe
            .0
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        {
            let __w606_frame_h = &mut (probe.0);
            let __w606_frame_count: u64 = 12;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        assert_eq!(
            probe.rows().len(),
            100,
            "stopped producer backlog must fully drain"
        );
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 180.0));
        {
            let __w606_frame_h = &mut (probe.0);
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        let before = controller.offset_signal().peek().y;
        emit("app::unrelated", 1);
        probe
            .0
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        {
            let __w606_frame_h = &mut (probe.0);
            let __w606_frame_count: u64 = 3;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        assert_eq!(probe.rows().len(), 100);
        assert_eq!(
            controller.offset_signal().peek().y,
            before,
            "an invisible arrival cannot move the visible anchor"
        );
        emit("app::matching", 1);
        probe
            .0
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        {
            let __w606_frame_h = &mut (probe.0);
            let __w606_frame_count: u64 = 3;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        assert_eq!(controller.offset_signal().peek().y, before + 18.0);
        assert_eq!(probe.rows().len(), 101);
        // Exercise real deadline service: the ScrollArea mount flash has an
        // eventual hide timer, so a tight loop with frozen wall time is invalid.
        let mut idle = false;
        for _ in 0..20 {
            let wake = probe.0.tick();
            if wake.is_idle() {
                idle = true;
                break;
            }
            if let Some(deadline) = wake.deadline() {
                probe.0.app_mut().advance_intervals(deadline);
            }
        }
        assert!(
            idle,
            "no permanent repaint after the bounded backlog drains"
        );
    });
}
