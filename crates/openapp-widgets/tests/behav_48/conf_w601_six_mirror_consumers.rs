#[path = "../support/direction_policy_calls.rs"]
mod direction_policy_calls;
#[test]
fn six_widgets_have_no_private_mirror_calls_or_stored_tear_thickness() {
    for (name, source) in [
        ("color_picker", include_str!("../../src/color_picker.rs")),
        ("number", include_str!("../../src/number/mod.rs")),
        ("slider", include_str!("../../src/slider.rs")),
        ("range_slider", include_str!("../../src/range_slider.rs")),
        (
            "date_time_picker",
            include_str!("../../src/date_time_picker.rs"),
        ),
        ("tab_panel", include_str!("../../src/tab_panel.rs")),
    ] {
        assert!(
            direction_policy_calls::failures(source).is_empty(),
            "{name} retains geometric reflection outside the typed door"
        );
    }
    let tab = include_str!("../../src/tab_panel.rs");
    assert!(!tab.contains("bar_thickness: Cell<f32>"));
}

#[test]
#[cfg(all(feature = "__test-support", feature = "skia"))]
fn tab_tear_zone_reads_the_same_live_derived_bar_without_preparation() {
    use openapp_geo::space::{Local, Point};
    use openapp_platform::{Modifiers, MouseButton};
    use openapp_signals::{Signal, SignalRuntime};
    use openapp_widget::{Sizable, Widget};
    crate::common::on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let font = Signal::new(14.0f32);
        let tree = runtime.scope_run(|| {
            Box::new(
                openapp_widgets::tab_panel(Signal::new(0usize))
                    .detachable(true)
                    .tab(0, "First", openapp_widgets::container())
                    .tab(1, "Second", openapp_widgets::container())
                    .tab_label_style(openapp_widget::LabelStyle::new().font_size(font.clone()))
                    .width(500.0)
                    .height(500.0),
            ) as Box<dyn Widget>
        });
        let id = runtime.insert_dyn_scoped(tree).0;
        runtime.set_root(id);
        let mut painter = openapp_paint::test_support::MockPainter::new();
        for _ in 0..3 {
            runtime.tick(
                &[],
                openapp_geo::Size {
                    width: 500.0,
                    height: 500.0,
                },
                &mut painter,
            );
        }
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let arena = runtime.arena();
        let tabs = (arena.get(id).unwrap() as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::TabPanel<usize>>()
            .unwrap();
        assert_eq!(
            tabs.armed_tear_value_for_test(),
            Some(0),
            "real item press arms the tear"
        );
        // Keep the runtime's one binding. The real label source changes the
        // same derived geometry without another layout/prepare/paint call.
        let old_height = tabs.header_rects_for_test()[0].size.height;
        let payload = arena
            .drag_snapshot_for_test::<openapp_widgets::TabTearPayload<usize>>(
                id,
                Point::<Local>::ZERO,
            )
            .unwrap();
        font.set(96.0);
        SignalRuntime::settle_derived();
        let new_height = tabs.header_rects_for_test()[0].size.height;
        assert!(
            new_height > old_height + 20.0,
            "fixture must actually grow the drawn bar"
        );
        let point = Point::<Local>::new(10.0, (old_height + new_height) * 0.5);
        assert!(
            !arena.can_accept_drop_target(id, &payload, point),
            "a point inside the new visible bar cannot use the stale smaller tear zone"
        );
        assert!(
            arena.can_accept_drop_target(id, &payload, Point::<Local>::new(10.0, new_height + 5.0)),
            "outside-bar tear remains accepted"
        );
    });
}
