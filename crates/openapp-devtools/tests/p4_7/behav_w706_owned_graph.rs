//! Real arena readers, live derived inputs, two windows and actual mounted paint.
use openapp_devtools::SignalGraphPaneWidget;
use openapp_geo::Size;
use openapp_paint::{Color, SkiaPainter, WindowPainterState};
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{Accessible, WidgetApp};
const SIZE: Size = Size {
    width: 900.0,
    height: 650.0,
};
fn paint(app: &mut WidgetApp, window: WindowId) {
    let state = WindowPainterState::for_test_raster((900, 650));
    let mut p =
        SkiaPainter::begin_test_frame_into(state, (900, 650), 1.0, Color::rgb(242, 242, 242));
    app.draw(window, &mut p, SIZE);
    let _state = p.end_test_frame_into();
    let _ = app.about_to_wait();
}
struct ObservedGraph {
    nodes: Vec<openapp_devtools::panes::SignalGraphNode>,
    edges: Vec<openapp_devtools::panes::SignalGraphEdge>,
}
fn painted_labels(app: &mut WidgetApp, window: WindowId) -> Vec<String> {
    app.runtime(window).unwrap().arm_fault_force_full_clear();
    let state = WindowPainterState::for_test_raster((900, 650));
    let text_state = WindowPainterState::for_test_raster((900, 650));
    let mut p =
        SkiaPainter::begin_test_frame_into(state, (900, 650), 1.0, Color::rgb(242, 242, 242));
    let mut text =
        SkiaPainter::begin_test_frame_into(text_state, (900, 650), 1.0, Color::rgb(242, 242, 242));
    let (_, _, scene) = {
        let mut recorder =
            openapp_paint::test_support::scene::SceneRecorder::new(&mut p, &mut text);
        app.draw(window, &mut recorder, SIZE);
        recorder.finish()
    };
    let labels = scene
        .paragraph_inputs()
        .filter_map(|(paragraph, _)| {
            paragraph
                .cache_key()
                .map(|key| key.paragraph_inputs_for_test().0.to_string())
        })
        .collect();
    let _state = p.end_test_frame_into();
    let _text_state = text.end_test_frame_into();
    let _ = app.about_to_wait();
    labels
}

fn graph(app: &WidgetApp, tool: WindowId) -> ObservedGraph {
    let rt = app.runtime(tool).unwrap();
    let arena = rt.arena();
    let id = rt
        .descendants(rt.root().unwrap())
        .into_iter()
        .find(|id| {
            arena
                .get(*id)
                .is_some_and(|widget| widget.type_name() == "SignalGraphPaneWidget")
        })
        .unwrap();
    let pane = (arena.get(id).unwrap() as &dyn std::any::Any)
        .downcast_ref::<SignalGraphPaneWidget>()
        .unwrap();
    ObservedGraph {
        nodes: pane.nodes(),
        edges: pane.edges(),
    }
}
#[test]
fn actual_readers_exclude_tool_and_foreign_writes_include_shared_transitive_inputs_and_names() {
    crate::common::on_main(|| {
        let _ =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        let inspected = WindowId::from_raw(std::num::NonZeroU64::new(113).unwrap());
        let source = Signal::new(3_u32);
        let shared = Signal::new(7_u32);
        let tool_only = Signal::new(99_u32);
        let foreign_only = Signal::new(55_u32);
        let (s, c) = (source.clone(), shared.clone());
        let mid = openapp_signals::derived(move || s.get() + c.get());
        let middle_id = mid.id();
        let m = mid.clone();
        let output = openapp_signals::derived(move || format!("{}", m.get()));
        let output_id = output.id();
        let mut app = WidgetApp::new_as_once(inspected, move || {
            WidgetApp::root(openapp_widgets::text(output).accessibility_label("Account total"))
        });
        let tool = app.create_window(WindowConfig::default());
        let foreign = app.create_window(WindowConfig::default());
        assert_ne!(tool, inspected);
        assert_ne!(tool, WindowId::MAIN);
        assert_ne!(foreign, WindowId::MAIN);
        let enabled = Signal::new(true);
        let active = enabled.clone();
        let (t, c) = (tool_only.clone(), shared.clone());
        app.set_body(tool, move || {
            let own = openapp_signals::derived(move || format!("{}", t.get()));
            let common = openapp_signals::derived(move || format!("{}", c.get()));
            WidgetApp::root(openapp_devtools::with_instrument_palette(
                openapp_widgets::column()
                    .child(SignalGraphPaneWidget::new(inspected, active))
                    .child(openapp_widgets::text(own).accessibility_label("Tool-only counter"))
                    .child(openapp_widgets::text(common).accessibility_label("Shared tool reader")),
            ))
        });
        let f = foreign_only.clone();
        app.set_body(foreign, move || {
            let output = openapp_signals::derived(move || format!("{}", f.get()));
            WidgetApp::root(openapp_widgets::text(output).accessibility_label("Foreign counter"))
        });
        paint(&mut app, inspected);
        paint(&mut app, foreign);
        paint(&mut app, tool);
        paint(&mut app, inspected);
        paint(&mut app, tool);
        // Live arenas mint process-unique ids, so the two Text roots differ;
        // the owner (window + widget) is still what distinguishes their
        // readers — a raw-widget-id filter is the wrong key.
        assert_ne!(
            app.runtime(inspected).unwrap().root(),
            app.runtime(foreign).unwrap().root(),
            "precondition: live arenas mint process-unique ids, so the two windows' roots differ"
        );
        tool_only.set(100);
        foreign_only.set(56);
        source.set(4);
        shared.set(8);
        SignalRuntime::flush();
        paint(&mut app, inspected);
        paint(&mut app, foreign);
        paint(&mut app, tool);
        let owners = openapp_widget::devtools_bridge::window_signal_owners(inspected);
        let owner = owners
            .iter()
            .find(|owner| owner.name.as_deref() == Some("Account total"))
            .expect("actual declared owner name");
        assert_eq!(owner.widget_type, "Text");
        assert!(owner.signals.contains(&output_id));
        assert!(owner.dependencies.contains(&(source.id(), middle_id)));
        assert!(owner.dependencies.contains(&(shared.id(), middle_id)));
        assert!(owner.dependencies.contains(&(middle_id, output_id)));
        assert_eq!(
            owner.widget,
            app.runtime(inspected).unwrap().root().unwrap()
        );
        let nodes = graph(&app, tool).nodes;
        let ids: std::collections::HashSet<_> = nodes.iter().map(|node| node.signal_id).collect();
        for id in [source.id(), shared.id(), middle_id, output_id] {
            assert!(
                ids.contains(&id.as_u64()),
                "missing actual input/output {id:?}"
            );
        }
        assert!(
            !ids.contains(&tool_only.id().as_u64()),
            "tool-only write escaped the inspected owner"
        );
        assert!(
            !ids.contains(&foreign_only.id().as_u64()),
            "the foreign window's widget escaped its owner window"
        );
        let labels = painted_labels(&mut app, tool);
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Text#") && label.contains("Account total")),
            "the ACTUAL submitted graph label names the owning widget: {labels:?}"
        );
        assert!(
            !labels
                .iter()
                .any(|label| label.contains("Tool-only counter")
                    || label.contains("Foreign counter")),
            "displayed labels leaked a foreign owner: {labels:?}"
        );
        let edges = graph(&app, tool).edges;
        assert!(edges
            .iter()
            .all(|edge| ids.contains(&edge.from_signal_id) && ids.contains(&edge.to_signal_id)));
        let declared: std::collections::BTreeSet<_> = owners
            .iter()
            .flat_map(|owner| owner.dependencies.iter())
            .map(|(input, output)| (input.as_u64(), output.as_u64()))
            .filter(|(input, output)| ids.contains(input) && ids.contains(output))
            .collect();
        assert_eq!(
            edges
                .iter()
                .map(|edge| (edge.from_signal_id, edge.to_signal_id))
                .collect::<std::collections::BTreeSet<_>>(),
            declared,
            "same-event writes cannot invent a subscription dependency"
        );
        assert!(edges
            .iter()
            .any(|edge| edge.from_signal_id == source.id().as_u64()
                && edge.to_signal_id == middle_id.as_u64()));
        enabled.set(false);
        SignalRuntime::flush();
        paint(&mut app, tool);
        paint(&mut app, inspected);
        paint(&mut app, tool);
        assert!(
            openapp_widget::devtools_bridge::window_signal_owners(inspected).is_empty(),
            "hidden graph releases publication"
        );
        enabled.set(true);
        SignalRuntime::flush();
        paint(&mut app, tool);
        paint(&mut app, inspected);
        paint(&mut app, tool);
        assert!(
            !graph(&app, tool).nodes.is_empty(),
            "re-enabled graph republishes actual owners"
        );
        assert!(app.on_window_close(inspected));
        paint(&mut app, tool);
        assert!(
            openapp_widget::devtools_bridge::window_signal_owners(inspected).is_empty(),
            "closed owner cannot leave a stale publication"
        );
        assert!(
            graph(&app, tool).nodes.is_empty(),
            "closed subject cannot fall back to another window"
        );
    });
}

#[test]
fn foreign_first_writes_do_not_consume_the_cap_and_shared_readers_keep_both_names() {
    crate::common::on_main(|| {
        let _ =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        let inspected = WindowId::from_raw(std::num::NonZeroU64::new(213).unwrap());
        let shared = Signal::new(2_u32);
        let a = shared.clone();
        let b = shared.clone();
        let mut app = WidgetApp::new_as_once(inspected, move || {
            let first = openapp_signals::derived(move || format!("{}", a.get()));
            let second = openapp_signals::derived(move || format!("{}", b.get()));
            WidgetApp::root(
                openapp_widgets::column()
                    .child(openapp_widgets::text(first).accessibility_label("First reader"))
                    .child(openapp_widgets::text(second).accessibility_label("Second reader")),
            )
        });
        let tool = app.create_window(WindowConfig::default());
        let foreign = app.create_window(WindowConfig::default());
        app.set_body(tool, move || {
            WidgetApp::root(openapp_devtools::with_instrument_palette(
                SignalGraphPaneWidget::new(inspected, true),
            ))
        });
        let noise: Vec<_> = (0..80).map(|_| Signal::new(0_u32)).collect();
        let bindings = noise.clone();
        app.set_body(foreign, move || {
            let mut column = openapp_widgets::column();
            for (i, signal) in bindings.into_iter().enumerate() {
                let value = openapp_signals::derived(move || format!("{}", signal.get()));
                column = column
                    .child(openapp_widgets::text(value).accessibility_label(format!("Noise {i}")));
            }
            WidgetApp::root(column)
        });
        paint(&mut app, inspected);
        paint(&mut app, foreign);
        paint(&mut app, tool);
        paint(&mut app, inspected);
        for signal in &noise {
            signal.set(1);
        }
        shared.set(3);
        SignalRuntime::flush();
        paint(&mut app, foreign);
        paint(&mut app, inspected);
        paint(&mut app, tool);
        let owners = openapp_widget::devtools_bridge::window_signal_owners(inspected);
        let readers: Vec<_> = owners
            .iter()
            .filter(|owner| {
                owner
                    .dependencies
                    .iter()
                    .any(|(input, _)| *input == shared.id())
            })
            .collect();
        assert_eq!(
            readers.len(),
            2,
            "a shared signal truthfully has both actual widget readers"
        );
        assert_eq!(
            readers
                .iter()
                .map(|owner| owner.name.as_deref().unwrap())
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from(["First reader", "Second reader"])
        );
        assert_ne!(readers[0].widget, readers[1].widget);
        let observation = graph(&app, tool);
        assert!(
            observation
                .nodes
                .iter()
                .any(|node| node.signal_id == shared.id().as_u64()),
            "eighty earlier foreign writes must be filtered BEFORE the 64-node limit"
        );
        assert!(observation.nodes.len() <= 64);
        assert!(observation.nodes.iter().all(|node| !noise
            .iter()
            .any(|signal| signal.id().as_u64() == node.signal_id)));
        let ids: std::collections::HashSet<_> = observation
            .nodes
            .iter()
            .map(|node| node.signal_id)
            .collect();
        assert!(observation
            .edges
            .iter()
            .all(|edge| ids.contains(&edge.from_signal_id) && ids.contains(&edge.to_signal_id)));
        let labels = painted_labels(&mut app, tool);
        assert!(
            labels
                .iter()
                .any(|label| label.contains("First reader") && label.contains("Second reader")),
            "shared node's ACTUAL label keeps both reader identities: {labels:?}"
        );
    });
}

#[test]
fn dependency_snapshot_is_transitive_deduplicated_live_and_never_settles_a_dirty_computation() {
    crate::common::on_main(|| {
        let left = Signal::new(1_u32);
        let right = Signal::new(2_u32);
        let choose = Signal::new(true);
        let (a, b, c) = (left.clone(), right.clone(), choose.clone());
        let picked = openapp_signals::derived(move || if c.get() { a.get() } else { b.get() });
        let p = picked.clone();
        let final_value = openapp_signals::derived(move || p.get() + 1);
        let root = final_value.id();
        let initial = SignalRuntime::signal_dependency_edges(&[root, root]);
        assert!(initial.contains(&(left.id(), picked.id())));
        assert!(!initial.iter().any(|(input, _)| *input == right.id()));
        assert!(initial.contains(&(picked.id(), root)));
        let unique: std::collections::HashSet<_> = initial.iter().copied().collect();
        assert_eq!(unique.len(), initial.len());
        choose.set(false);
        let pending = SignalRuntime::has_pending();
        assert!(pending);
        assert_eq!(
            SignalRuntime::signal_dependency_edges(&[root]),
            initial,
            "a diagnostic read cannot settle or change the live input set"
        );
        assert_eq!(SignalRuntime::has_pending(), pending);
        SignalRuntime::settle_derived();
        let changed = SignalRuntime::signal_dependency_edges(&[root]);
        assert!(changed.contains(&(right.id(), picked.id())));
        assert!(!changed.iter().any(|(input, _)| *input == left.id()));
        drop(final_value);
        drop(picked);
        SignalRuntime::flush();
        assert!(
            SignalRuntime::signal_dependency_edges(&[root]).is_empty(),
            "retired output cannot keep phantom graph edges"
        );
    });
}
