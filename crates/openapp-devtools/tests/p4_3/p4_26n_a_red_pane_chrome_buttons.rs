#![cfg(feature = "widget-body")]
use crate::common::{event_log_probe::Probe, on_main};
use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsSubscriber};
use openapp_trace::{Subscriber, Trace};

#[test]
fn pane_chrome_has_clear_ring_button() {
    on_main(|| {
        let probe = Probe::new();
        let tree = probe
            .0
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let node = &tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Clear"))
            .unwrap()
            .1;
        assert_eq!(node.role(), accesskit::Role::Button);
        assert!(node.supports_action(accesskit::Action::Click));
    });
}
#[test]
fn clear_ring_button_drops_subscriber_ring_contents() {
    on_main(|| {
        let mut probe = Probe::new();
        install_devtools_with(DevToolsConfig::default());
        openapp_trace::event!("app::clear_marker");
        assert!(openapp_devtools::with_current_subscriber(|s| s
            .records()
            .any(|r| r.name == "app::clear_marker"))
        .unwrap());
        let capacity = openapp_devtools::with_current_subscriber(|s| s.capacity()).unwrap();
        let _observer = openapp_trace::DevToolsScopeGuard::new();
        {
            probe.0.click_label("Clear");
            {
                let __w606_frame_h = &mut (probe.0);
                let __w606_frame_count: u64 = 3;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };
        };
        assert_eq!(openapp_devtools::current_subscriber_len(), 0);
        assert_eq!(
            openapp_devtools::with_current_subscriber(|s| s.capacity()),
            Some(capacity)
        );
        assert!(
            probe.rows().is_empty(),
            "ring clear must clear already rendered rows"
        );
    });
}
#[test]
fn pane_chrome_has_export_to_json_button() {
    on_main(|| {
        use openapp_platform::dialog::{with_scripted_backend, ScriptedDialogResponse};
        let mut probe =
            Probe::with_rows(vec!["hidden".into(), "quote \" slash \\ newline\n".into()]);
        probe.set_query("quote");
        let path =
            std::env::temp_dir().join(format!("devtools-export-{}.json", std::process::id()));
        let captures =
            with_scripted_backend(vec![ScriptedDialogResponse::Path(path.clone())], || {
                {
                    probe.0.click_label("Export JSON");
                    {
                        let __w606_frame_h = &mut (probe.0);
                        let __w606_frame_count: u64 = 3;
                        let _ = __w606_frame_h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = __w606_frame_h.tick();
                        }
                    };
                };
            });
        assert_eq!(
            captures.len(),
            1,
            "real export button invokes the save service"
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            // D-04: one structured record per row; a row with no ring record
            // exports its shown text as its summary.
            "[{\"summary\":\"quote \\\" slash \\\\ newline\\n\"}]\n"
        );
        std::fs::remove_file(path).unwrap();
    });
}
#[test]
fn clearing_subscriber_preserves_capacity_and_can_accept_new_events() {
    let mut sub = DevToolsSubscriber::with_capacity(8);
    sub.on_trace(Trace::Event {
        name: "app::old",
        parent: None,
        fields: &[],
        wall_time_ns: 1,
    });
    sub.clear();
    assert!(sub.is_empty());
    assert_eq!(sub.capacity(), 8);
    sub.on_trace(Trace::Event {
        name: "app::new",
        parent: None,
        fields: &[],
        wall_time_ns: 2,
    });
    assert_eq!(
        sub.records().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["app::new"]
    );
}

#[test]
fn export_cancel_does_not_write_and_failed_destination_is_reported() {
    on_main(|| {
        use openapp_platform::dialog::{with_scripted_backend, ScriptedDialogResponse};
        let mut probe = Probe::new();
        let directory =
            std::env::temp_dir().join(format!("devtools-export-dir-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        // Choosing a directory as a file reliably fails without depending on
        // root privileges or filesystem permission mode interpretation.
        with_scripted_backend(
            vec![ScriptedDialogResponse::Path(directory.clone())],
            || {
                probe.0.click_label("Export JSON");
                {
                    let __w606_frame_h = &mut (probe.0);
                    let __w606_frame_count: u64 = 3;
                    let _ = __w606_frame_h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_frame_h.tick();
                    }
                };
            },
        );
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
            .any(|(_, n)| n.label() == Some("Save failed")));
        assert!(directory.is_dir());
        with_scripted_backend(vec![ScriptedDialogResponse::Cancel], || {
            probe.0.click_label("Save failed");
            {
                let __w606_frame_h = &mut (probe.0);
                let __w606_frame_count: u64 = 3;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };
        });
        assert!(std::fs::read_dir(&directory).unwrap().next().is_none());
        std::fs::remove_dir(directory).unwrap();
    });
}

#[test]
fn selected_ring_identity_survives_prepend_but_not_eviction_or_identical_refill() {
    on_main(|| {
        use openapp_platform::clipboard::{with_mock_backend, Clipboard};
        use openapp_platform::{Key, Modifiers, WindowId};
        with_mock_backend(|| {
            install_devtools_with(DevToolsConfig::default().with_capacity(3));
            let _observer = openapp_trace::DevToolsScopeGuard::new();
            let mut probe = Probe::with_rows(Vec::new());
            let emit = || {
                let _origin =
                    openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(1));
                openapp_devtools::current_subscriber_handle()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .on_trace(Trace::Event {
                        name: "app::identical",
                        parent: None,
                        fields: &[],
                        wall_time_ns: 7,
                    });
            };
            let paint = |probe: &mut Probe| {
                probe
                    .0
                    .app()
                    .runtime(WindowId::MAIN)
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
            };
            let copy = |probe: &mut Probe| {
                let __w606_frame_h = &mut (probe.0);
                let __w606_frame_event = &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("c".into()),
                    modifiers: Modifiers::ACCELERATOR
                        | Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
                    repeat: false,
                }
                .build();
                let _ = __w606_frame_h.dispatch_event(__w606_frame_event);
                __w606_frame_h.tick()
            };
            emit();
            emit();
            paint(&mut probe);
            probe.0.click_at(openapp_geo::Point::new(24.0, 104.0)); // sequence1
            let expected = probe.rows()[0].clone();
            emit();
            paint(&mut probe);
            Clipboard::set_text("sentinel").unwrap();
            copy(&mut probe);
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some(expected.as_str()),
                "prepend preserves selected sequence1"
            );
            emit();
            emit();
            paint(&mut probe); // capacity3 now retains2,3,4
            assert_eq!(probe.rows(), vec![expected.clone(); 3]);
            Clipboard::set_text("eviction sentinel").unwrap();
            copy(&mut probe);
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("eviction sentinel"),
                "identical remaining text must not alias evicted selection"
            );
            probe.0.click_at(openapp_geo::Point::new(24.0, 104.0));
            openapp_devtools::current_subscriber_handle()
                .unwrap()
                .lock()
                .unwrap()
                .clear();
            emit();
            emit();
            emit();
            paint(&mut probe);
            Clipboard::set_text("reset sentinel").unwrap();
            copy(&mut probe);
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("reset sentinel"),
                "same-length identical refill invalidates selection"
            );
        });
    });
}

#[test]
fn selected_coalesced_event_copies_current_contents_before_next_paint() {
    on_main(|| {
        use openapp_platform::clipboard::{with_mock_backend, Clipboard};
        use openapp_platform::{Key, Modifiers, WindowId};
        use openapp_trace::FieldValue;
        with_mock_backend(|| {
            install_devtools_with(DevToolsConfig::default());
            let _observer = openapp_trace::DevToolsScopeGuard::new();
            let mut probe = Probe::with_rows(Vec::new());
            // D-11: pointer motion is hidden by default; this pins the
            // coalesced move row, so show motion first.
            probe.0.click_label("Pointer motion");
            let movement = || {
                let _origin =
                    openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(1));
                openapp_devtools::current_subscriber_handle()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .on_trace(Trace::Event {
                        name: "runtime::dispatch_event",
                        parent: None,
                        fields: &[
                            ("event_kind", FieldValue::Str("mouse_move")),
                            ("window_id", FieldValue::U64(1)),
                        ],
                        wall_time_ns: 7,
                    });
            };
            movement();
            probe
                .0
                .app()
                .runtime(WindowId::MAIN)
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
            probe.0.click_at(openapp_geo::Point::new(24.0, 104.0));
            movement(); // mutate selected tail without another paint first
            {
                let __w606_frame_h = &mut (probe.0);
                let __w606_frame_event = &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("c".into()),
                    modifiers: Modifiers::ACCELERATOR
                        | Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
                    repeat: false,
                }
                .build();
                let _ = __w606_frame_h.dispatch_event(__w606_frame_event);
                __w606_frame_h.tick()
            };
            // D-04: a coalesced move reads "input mouse_move ×2".
            assert!(Clipboard::get_text().unwrap().contains("mouse_move ×2"));
            // Deliver the standalone MAIN fixture's ring wake after proving
            // Copy resolved the current value before that repaint.
            probe
                .0
                .app()
                .runtime(WindowId::MAIN)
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
            assert_eq!(
                probe.rows().len(),
                1,
                "tail refresh cannot duplicate selection identity"
            );
            assert!(probe.rows()[0].contains("mouse_move ×2"));
        });
    });
}
