use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{LayoutDirection, Size};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{GeometryBinding, Widget, WidgetApp};
fn press(widget: &dyn Widget, point: Point<Committed>) {
    let scope = openapp_signals::SignalScope::new();
    let mut stack = openapp_widget::InterceptionStack::new();
    let mut effects = openapp_widget::DispatchEffects::default();
    let mut ctx = openapp_widget::EventCtx::new(&scope, &mut stack, &mut effects);
    assert_eq!(
        widget.handle(
            &mut ctx,
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                click_count: 1,
                modifiers: openapp_platform::Modifiers::NONE
            }
            .build()
        ),
        openapp_platform::EventResult::Handled
    );
}
fn native_fixture_point(rect: Rect<Local>) -> Point<Committed> {
    Point::new(
        100.0 + rect.origin.x + rect.size.width * 0.5,
        200.0 + rect.origin.y + rect.size.height * 0.5,
    )
}
#[test]
#[cfg(feature = "__test-support")]
fn current_trace_geometry_drills_and_pins_without_paint_and_epoch_reads_do_bounded_work() {
    crate::common::on_main(|| {
        let _ =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        let label = Signal::new(String::from("producer"));
        let paint_label = label.clone();
        let app = WidgetApp::new_once(move || WidgetApp::root(openapp_widgets::text(paint_label)));
        let mut producer = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 500.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = producer.tick();
        label.set(String::from("producer changed"));
        let _ = producer.tick();
        let (flame, chain) = openapp_widget::build_arena::detached_build(|| {
            (
                openapp_devtools::FrameFlameGraphPane::new(),
                openapp_devtools::RepaintChainPaneWidget::new(),
            )
        });
        flame.set_flame_mode(openapp_devtools::FlameMode::Recent);
        let bounds = Signal::new(Some(Rect::<Committed>::new(100.0, 200.0, 800.0, 400.0)));
        let direction = Signal::new(LayoutDirection::Ltr);
        let _bindings: Vec<_> = [&flame as &dyn Widget, &chain]
            .into_iter()
            .map(|w| {
                w.geometry().unwrap().bind(GeometryBinding::detached(
                    bounds.read_only(),
                    direction.read_only(),
                ))
            })
            .collect();
        let _ = openapp_widget::poll_devtools_ring_wake();
        SignalRuntime::settle_derived();
        assert!(flame.painted_bars_snapshot().is_empty());
        assert!(
            chain.painted_chain_rows().is_empty(),
            "neither pane has painted"
        );
        let bars = flame.current_bars_for_test();
        assert!(!bars.is_empty(), "real inspected producer must supply bars");
        let rows = chain.current_rows_for_test();
        assert!(!rows.is_empty(), "real inspected paint must supply a chain");
        let state = flame.scroll_state_for_test();
        let work = (
            flame.geometry_evaluations_for_test(),
            chain.geometry_evaluations_for_test(),
        );
        for _ in 0..32 {
            assert_eq!(flame.current_bars_for_test(), bars);
            assert_eq!(chain.current_rows_for_test(), rows);
        }
        SignalRuntime::settle_derived();
        assert_eq!(
            (
                flame.geometry_evaluations_for_test(),
                chain.geometry_evaluations_for_test()
            ),
            work
        );
        assert_eq!(flame.scroll_state_for_test(), state);
        let (target, rect) = *bars.last().unwrap();
        press(&flame, native_fixture_point(rect));
        assert_eq!(
            flame.focused_span(),
            Some(target),
            "current bar drills before first paint"
        );
        flame.drill_out();
        // Row 0 begins at PADDING8 + HEADER22 + SUBHEADER20; own offset is explicit.
        press(&chain, Point::new(120.0, 260.0));
        assert_eq!(
            chain.pinned(),
            Some(rows[0]),
            "row identity is current before first paint"
        );
        chain.unpin();
        flame.set_flame_mode(openapp_devtools::FlameMode::Timeline);
        SignalRuntime::settle_derived();
        let bars = flame.current_bars_for_test();
        assert!(!bars.is_empty());
        let (target, rect) = *bars.last().unwrap();
        let expected = openapp_devtools::with_current_subscriber(|sub| {
            let parents: std::collections::HashMap<_, _> = sub
                .records()
                .filter(|r| r.kind == openapp_trace::TraceKind::SpanEnter)
                .filter_map(|r| r.id.map(|id| (id, r.parent)))
                .collect();
            let visible: std::collections::HashSet<_> = bars.iter().map(|b| b.0).collect();
            let mut id = target;
            for _ in 0..128 {
                match parents.get(&id).copied().flatten() {
                    Some(parent) if visible.contains(&parent) => id = parent,
                    _ => return id,
                }
            }
            panic!("malformed producer ancestry")
        })
        .unwrap();
        press(&flame, native_fixture_point(rect));
        assert_eq!(
            flame.selected_frame(),
            Some(expected),
            "frame parent resolution is current without painted readbacks"
        );
        flame.clear_selected_frame();
        SignalRuntime::settle_derived();
        let before = flame.scroll_state_for_test();
        bounds.set(Some(Rect::new(100.0, 200.0, 1000.0, 500.0)));
        SignalRuntime::settle_derived();
        assert_ne!(flame.current_bars_for_test(), bars);
        assert_eq!(
            flame.scroll_state_for_test(),
            before,
            "geometry does not serve controller writes"
        );
        let _ = openapp_widget::poll_devtools_ring_wake();
        SignalRuntime::settle_derived();
        let work = (
            flame.geometry_evaluations_for_test(),
            chain.geometry_evaluations_for_test(),
        );
        label.set(String::from("new inspected activity"));
        let _ = producer.tick();
        let _ = openapp_widget::poll_devtools_ring_wake();
        SignalRuntime::settle_derived();
        assert_eq!(
            (
                flame.geometry_evaluations_for_test(),
                chain.geometry_evaluations_for_test()
            ),
            (work.0 + 1, work.1 + 1),
            "one coalesced epoch change evaluates each result once"
        );
        let work = (
            flame.geometry_evaluations_for_test(),
            chain.geometry_evaluations_for_test(),
        );
        for _ in 0..32 {
            let _ = openapp_widget::poll_devtools_ring_wake();
            SignalRuntime::settle_derived();
        }
        assert_eq!(
            (
                flame.geometry_evaluations_for_test(),
                chain.geometry_evaluations_for_test()
            ),
            work,
            "idle wake callbacks do not evaluate geometry"
        );
    });
}
