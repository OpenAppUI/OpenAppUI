//! Single-line edits must retain truthful geometry without solving every key.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_layout::AlignItems;
use openapp_platform::{headless::HeadlessHarness, query::Query};
use openapp_signals::Signal;
use openapp_widget::{Accessible, Sizable, Styled, WidgetApp};
use openapp_widgets::{button, column, row, text, text_field_bound};
fn solves(h: &HeadlessHarness<WidgetApp>) -> u64 {
    h.app()
        .runtime(h.window_id())
        .unwrap()
        .root_solve_work_for_test()
        .iter()
        .map(|row| row.3)
        .sum()
}
#[test]
fn single_line_text_input_keeps_geometry_without_solving_each_character() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("warm".to_string());
        let input = value.clone();
        let app = WidgetApp::new(move || {
            let field: Box<dyn openapp_widget::Widget> = Box::new(
                text_field_bound(input.clone())
                    .accessibility_label("Input")
                    .build()
                    .fill()
                    .height(30.0),
            );
            WidgetApp::root(
                column().child(
                    row()
                        .gap(12.0)
                        .align(AlignItems::Center)
                        .child(
                            text_field_bound(Signal::new("D1".into()))
                                .build()
                                .hug()
                                .width(116.0)
                                .min_width(0.0)
                                .height(30.0),
                        )
                        .child(text("ƒx"))
                        .child(field)
                        .child(button("Apply")),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 200.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let hit = h
            .find(Query::role(AxRole::TextField, Some("Input")))
            .unique_ax()
            .unwrap();
        let id = hit.widget_id().unwrap();
        h.click_hit(&hit);
        for _ in 0..3 {
            h.tick();
        }
        h.type_str("!");
        for _ in 0..3 {
            h.tick();
        }
        let rect = h.widget_bounds(id).unwrap();
        let before = solves(&h);
        let flushes = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .boundary_flush_count_for_test();
        let memo = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .t1_memo_has_entry_at_committed_width_for_test(id);
        let text = "abcdefghijklmnopqrstuvwxyz0123456789";
        h.type_str(text);
        for _ in 0..3 {
            h.tick();
        }
        let after = solves(&h);
        let after_flushes = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .boundary_flush_count_for_test();
        println!("input root solves={before}->{after}, boundary flushes={flushes}->{after_flushes}, natural memo={memo}, rect={rect:?}");
        assert!(value.peek().ends_with(text));
        assert_eq!(h.widget_bounds(id).unwrap(), rect);
        assert_eq!(
            h.find(Query::role(AxRole::TextField, Some("Input")))
                .unique_ax()
                .unwrap()
                .node
                .value
                .as_deref(),
            Some(value.peek().as_str())
        );
        assert!(
            after_flushes > flushes,
            "real event-boundary reactive work was processed"
        );
        if let Some(out) =
            Some(openapp_env::dump_dir("ledger/editor_input_layout").into_os_string())
        {
            h.snapshot()
                .write_png(&std::path::PathBuf::from(out).join("single_line_after.png"));
        }
        assert!(
            after - before <= 1,
            "unchanged single-line geometry caused {} root solves for {} characters",
            after - before,
            text.len()
        );
    });
}

#[test]
fn equal_measure_after_a_real_solve_defers_refresh_until_resize() {
    on_main(|| {
        fn app(value: Signal<String>, width: f32) -> HeadlessHarness<WidgetApp> {
            let input = value.clone();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width,
                height: 200.0,
            })
            .unpainted()
            .install(WidgetApp::new(move || {
                WidgetApp::root(column().child(text(input.clone()).font_size(14.0)))
            }));
            for _ in 0..3 {
                h.tick();
            }
            h
        }
        fn text_rect(
            h: &HeadlessHarness<WidgetApp>,
        ) -> openapp_geo::space::Rect<openapp_geo::space::Window> {
            let hits = h.find(Query::type_name("Text"));
            assert_eq!(hits.len(), 1);
            h.widget_bounds(hits[0].owner).unwrap()
        }
        let before = "WWWW i WWWW ii";
        let after = "WWWW WWWW i ii";
        let value = Signal::new("short".to_string());
        let mut warm = app(value.clone(), 300.0);
        value.set(before.to_string());
        {
            let window = warm.window_id();
            let runtime = warm.app_mut().runtime_mut(window).unwrap();
            runtime.flush_signals();
            runtime.layout(Size {
                width: 300.0,
                height: 200.0,
            });
        }
        // Deliberately leave the first edit's layout/paint dirt outstanding.
        // The next source has the same wide measure and baseline, but differs
        // after wrapping. It must not force another solve or lose its refresh.
        let before_rect = text_rect(&warm);
        let solved = solves(&warm);
        value.set(after.to_string());
        {
            let window = warm.window_id();
            let runtime = warm.app_mut().runtime_mut(window).unwrap();
            runtime.flush_signals();
            runtime.layout(Size {
                width: 300.0,
                height: 200.0,
            });
        }
        assert_eq!(text_rect(&warm), before_rect);
        assert_eq!(
            solves(&warm),
            solved,
            "same geometry already served by this root"
        );
        for _ in 0..3 {
            warm.tick();
        }
        warm.resize(Size {
            width: 64.0,
            height: 200.0,
        });
        for _ in 0..3 {
            warm.tick();
        }
        let warm_rect = text_rect(&warm);
        drop(warm);
        let cold_after = app(Signal::new(after.to_string()), 64.0);
        let expected = text_rect(&cold_after);
        drop(cold_after);
        let cold_before = app(Signal::new(before.to_string()), 64.0);
        assert_ne!(
            text_rect(&cold_before).size.height,
            expected.size.height,
            "fixture must distinguish the stale source at the new width"
        );
        assert_eq!(warm_rect, expected, "resize must use the refreshed source");
    });
}

#[test]
fn equal_measure_in_a_parked_scroll_root_survives_reveal_and_resize() {
    on_main(|| {
        fn rig(
            value: Signal<String>,
            selected: Signal<i32>,
            width: f32,
        ) -> HeadlessHarness<WidgetApp> {
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width,
                height: 240.0,
            })
            .unpainted()
            .install(WidgetApp::new(move || {
                WidgetApp::root(
                    column().child(
                        openapp_widgets::tab_panel(selected.clone())
                            .tab(0, "A", text("Other tab"))
                            .tab(
                                1,
                                "B",
                                openapp_widgets::scroll_area(
                                    column().child(
                                        text(value.clone())
                                            .font_size(14.0)
                                            .accessibility_label("Wrapped source"),
                                    ),
                                )
                                .height(140.0),
                            )
                            .width(openapp_style::Dimension::Percent(1.0))
                            .min_width(0.0)
                            .height(180.0),
                    ),
                )
            }));
            for _ in 0..4 {
                h.tick();
            }
            h
        }
        fn content(
            h: &HeadlessHarness<WidgetApp>,
        ) -> openapp_geo::space::Rect<openapp_geo::space::Window> {
            let hit = h.find(Query::label("Wrapped source")).unique_ax().unwrap();
            h.widget_bounds(hit.widget_id().unwrap()).unwrap()
        }
        let before = "WWWW i WWWW ii";
        let after = "WWWW WWWW i ii";
        let value = Signal::new(before.to_string());
        let selected = Signal::new(1);
        let mut warm = rig(value.clone(), selected.clone(), 300.0);
        let hit = warm
            .find(Query::label("Wrapped source"))
            .unique_ax()
            .unwrap();
        let id = hit.widget_id().unwrap();
        let original = content(&warm);
        selected.set(0);
        for _ in 0..3 {
            warm.tick();
        }
        value.set(after.to_string());
        assert!(
            openapp_signals::SignalRuntime::peek_pending_widget_dirty()
                .contains(&(id, openapp_signals::FieldTag::LayoutAffecting)),
            "parked source edit must reach its retained layout subscription"
        );
        {
            let window = warm.window_id();
            let runtime = warm.app_mut().runtime_mut(window).unwrap();
            runtime.flush_signals();
            assert!(
                !runtime.arena().dirty_bits_for(id).unwrap().layout_dirty(),
                "parked edit must take the actual equal-measure downgrade"
            );
        }
        // Another owner traverses while this scroll root remains parked.
        for _ in 0..3 {
            warm.tick();
        }
        warm.resize(Size {
            width: 64.0,
            height: 240.0,
        });
        for _ in 0..3 {
            warm.tick();
        }
        selected.set(1);
        for _ in 0..4 {
            warm.tick();
        }
        let actual = content(&warm);
        assert_eq!(actual.size.width, 64.0, "fixture must impose the new width");
        assert!(actual.size.height > original.size.height);
        drop(warm);
        let cold = rig(Signal::new(after.to_string()), Signal::new(1), 64.0);
        let expected = content(&cold);
        drop(cold);
        let stale = rig(Signal::new(before.to_string()), Signal::new(1), 64.0);
        assert_ne!(
            content(&stale).size.height,
            expected.size.height,
            "old source must give observably different geometry"
        );
        assert_eq!(
            actual, expected,
            "parked owner must retain its source refresh"
        );
    });
}
