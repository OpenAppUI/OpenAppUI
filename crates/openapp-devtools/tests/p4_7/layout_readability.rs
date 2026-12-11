//! Runtime regressions for readable, scrollable inspector content.
#![cfg(all(feature = "devtools", feature = "widget-body"))]
use crate::common;

use openapp_devtools::{
    install_devtools_with, DevToolsConfig, EventLogPane, SignalGraphPaneWidget,
};
use openapp_geo::{Point, Size};
use openapp_platform::{headless::HeadlessHarness, ScrollPhase, UiEvent, WindowId};
use openapp_widget::WidgetApp;

#[test]
fn dense_signal_graph_keeps_readable_nodes_and_scrolls_to_last_node() {
    common::on_main(|| {
        install_devtools_with(DevToolsConfig::default());
        let signals: Vec<_> = (0..40).map(openapp_signals::Signal::new).collect();
        for (i, signal) in signals.iter().enumerate() {
            signal.set(i + 1);
        }
        // Mount forty actual readers underneath the graph without adding ink.
        let readers = signals.iter().map(|signal| signal.read_only()).collect();
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(move || {
            WidgetApp::root(
                openapp_widgets::stack()
                    .child(common::SignalReaderFixture(readers))
                    .child(SignalGraphPaneWidget::new(WindowId::MAIN, true)),
            )
        }));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .unpainted()
        .install(app);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let nodes = |h: &HeadlessHarness<WidgetApp>| {
            let r = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = r.arena();
            (arena
                .get(
                    *r.find(openapp_platform::query::Query::type_name(
                        "SignalGraphPaneWidget",
                    ))
                    .first()
                    .unwrap(),
                )
                .unwrap() as &dyn std::any::Any)
                .downcast_ref::<SignalGraphPaneWidget>()
                .unwrap()
                .painted_nodes()
        };
        let before = nodes(&h);
        assert!(before.len() >= 40);
        assert!(before.iter().all(|n| n.rect.size.height >= 18.0));
        let last = before.last().unwrap();
        assert!(
            last.rect.origin.y >= 400.0,
            "dense nodes must overflow, not crush labels"
        );
        let id = last.signal_id;
        h.dispatch_event(&UiEvent::Scroll {
            pos: Point::new(200.0, 200.0),
            delta_x: 0.0,
            delta_y: 10000.0,
            modifiers: Default::default(),
            phase: ScrollPhase::Moved,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = nodes(&h);
        let last = after.iter().find(|n| n.signal_id == id).unwrap();
        assert!(
            last.rect.origin.y > 32.0 && last.rect.origin.y + last.rect.size.height <= 400.0,
            "the final full-height node must be reachable in the viewport: {:?}",
            last.rect
        );
    });
}

#[test]
fn event_log_header_does_not_consume_row_content_extent() {
    common::on_main(|| {
        let controller = openapp_widgets::ScrollController::new();
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| {
            let mut pane = EventLogPane::with_scroll(controller.clone());
            for i in 0..50 {
                pane.push_row(format!("row {i}"));
            }
            WidgetApp::root(pane)
        }));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 600.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            controller.content_size_signal().peek().height,
            50.0 * 18.0,
            "header placement must never subtract from the complete row extent"
        );
        assert!(
            controller.viewport_size_signal().peek().height < 400.0,
            "header belongs outside the scroll viewport"
        );
        controller.scroll_to_bottom();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            (controller.offset_signal().peek().y + controller.viewport_size_signal().peek().height
                - controller.content_size_signal().peek().height)
                .abs()
                < 0.5,
            "bottom scrolling must reach the final row's full height"
        );
    });
}

#[test]
fn backtrace_auto_selection_replaces_equal_length_projection() {
    common::on_main(|| {
        use openapp_devtools::SignalBacktracePane;
        use openapp_trace::{FieldValue, Trace};
        install_devtools_with(DevToolsConfig::default());
        let emit = |id, file| {
            openapp_trace::__dispatch(Trace::Event {
                name: "signal::set",
                parent: None,
                fields: &[
                    ("signal", FieldValue::U64(id)),
                    ("file", FieldValue::Str(file)),
                    ("line", FieldValue::U64(1)),
                ],
                wall_time_ns: id,
            })
        };
        emit(42, "first.rs");
        let observer = openapp_trace::DevToolsScopeGuard::new();
        let mut h = {
            let __w606_mount_app =
                openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| {
                    WidgetApp::root(SignalBacktracePane::new())
                }));
            let __w606_mount_size = Size {
                width: 600.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rows = |h: &HeadlessHarness<WidgetApp>| {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<SignalBacktracePane>()
                .unwrap()
                .painted_entry_rows()
        };
        assert_eq!(rows(&h).len(), 1);
        assert!(rows(&h)[0].1.contains("first.rs"));
        drop(observer);
        emit(43, "second.rs");
        let _observer = openapp_trace::DevToolsScopeGuard::new();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = rows(&h);
        assert_eq!(after.len(), 1, "new signal has the same projection length");
        assert!(
            after[0].1.contains("second.rs"),
            "identity change must replace stale row data"
        );
    });
}
