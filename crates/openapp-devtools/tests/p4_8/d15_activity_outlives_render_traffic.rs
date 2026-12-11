//! D-15 — the Event Log and the Hit Test pane keep what the user did while
//! the app animates.
//!
//! The owner's live run (widget-showcase): rows "painted then erased" about a
//! second after they appeared, and the Hit Test pane showed whatever the mouse
//! last moved over. The animating showcase pushed ~100,000 trace records a
//! second; the 10,000-record ring held ~0.1 s, and both panes read only the
//! ring (the Event Log even truncates rows whose record left it). Pointer
//! motion also replaced the Hit Test pane's dispatch on every move.
//!
//! OBSERVABLE, on the real inspector over an inspected `Button "Save"`:
//!  (a) a click's Event Log rows — summary and claimer included — survive more
//!      than a ring's worth of render instrumentation;
//!  (b) the Hit Test pane shows the click, not the mouse move after it
//!      (pointer motion is hidden by default, D-11), and keeps showing it
//!      after the same flood.
use openapp_devtools::DevToolsSubscriber;
use openapp_paint::PaintCacheKey;
use openapp_platform::input_recipe::{MouseDown, MouseMove, MouseUp};
use openapp_platform::{App as _, WindowId};
use openapp_trace::{FieldValue, Subscriber, Trace, TraceOrigin, TraceOriginScope};

use crate::common::lifecycle::{Inspector, SIZE};
use crate::common::on_main;

/// The Input workspace (Event Log, Hit Test, Record / Replay).
const INPUT: usize = 2;

/// More render instrumentation than the ring holds, attributed to the
/// inspected window — what an animating app emits every few frames.
fn flood_render_instrumentation() {
    let handle = openapp_devtools::current_subscriber_handle().expect("installed");
    let _origin = TraceOriginScope::enter(TraceOrigin::from_raw(WindowId::MAIN.raw().get()));
    let mut ring = handle.lock().expect("ring");
    let count = DevToolsSubscriber::DEFAULT_CAPACITY + 2_000;
    for i in 0..count {
        ring.on_trace(Trace::Event {
            name: "widget::paint",
            parent: None,
            fields: &[
                ("widget_id", FieldValue::U64(i as u64)),
                ("glyph_count", FieldValue::U64(0)),
            ],
            wall_time_ns: 9_000_000_000 + i as u64,
        });
    }
}

fn event_log_rows(inspector: &Inspector) -> Vec<String> {
    let runtime = inspector
        .app
        .runtime(inspector.window)
        .expect("inspector runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("root");
    let pane = runtime
        .descendants(root)
        .into_iter()
        .find_map(|id| {
            (arena.get(id)? as &dyn std::any::Any).downcast_ref::<openapp_devtools::EventLogPane>()
        })
        .expect("the Input workspace holds an Event Log");
    pane.visible_rows()
}

fn key_text(key: PaintCacheKey) -> String {
    let debug = format!("{key:?}");
    let start = debug.find("text: \"").map(|i| i + 7).unwrap_or(0);
    let rest = &debug[start..];
    let end = rest.find("\", font_family").unwrap_or(rest.len());
    rest[..end].to_string()
}

/// Wide enough that the Input workspace's panes paint their texts whole.
const WIDE: openapp_geo::Size = openapp_geo::Size {
    width: 2400.0,
    height: 1400.0,
};

/// The Hit Test pane's header (`HitTest — kind=… @…ns (n hops)`) and the Hit
/// Test Replay pane's rows (`@…ns kind=… @(x, y)`), as painted.
fn hit_test_texts(inspector: &mut Inspector) -> (String, Vec<String>) {
    let runtime = inspector
        .app
        .runtime(inspector.window)
        .expect("inspector runtime");
    let _ = runtime.mark_root_paint_dirty_window_scoped();
    let mut painter = openapp_paint::test_support::MockPainter::new();
    inspector.app.draw(inspector.window, &mut painter, WIDE);
    let texts: Vec<String> = painter
        .paragraph_records()
        .iter()
        .filter_map(|p| p.cache_key.clone())
        .map(key_text)
        .collect();
    let header = texts
        .iter()
        .find(|t| t.starts_with("HitTest —"))
        .cloned()
        .unwrap_or_else(|| {
            panic!("the Input workspace paints the Hit Test header; painted: {texts:?}")
        });
    let replay = texts
        .iter()
        .filter(|t| t.starts_with('@') && t.contains("kind="))
        .cloned()
        .collect();
    (header, replay)
}

fn settle(inspector: &mut Inspector) {
    for _ in 0..4 {
        inspector.paint(SIZE);
    }
}

#[test]
fn a_click_outlives_render_traffic_in_the_event_log_and_the_hit_test_pane() {
    on_main(|| {
        let mut inspector = Inspector::with_inspected(|| Box::new(openapp_widgets::button("Save")));
        let mut painter = openapp_paint::test_support::MockPainter::new();
        inspector.app.draw(WindowId::MAIN, &mut painter, SIZE);
        let at = openapp_geo::Point::new(12.0, 10.0);
        let _ = inspector
            .app
            .on_event(WindowId::MAIN, &MouseDown::new(at).build());
        let _ = inspector
            .app
            .on_event(WindowId::MAIN, &MouseUp::new(at).build());
        inspector.with_root(|root| root.set_active_group(INPUT));
        settle(&mut inspector);

        let claimed = |rows: &[String]| {
            rows.iter()
                .any(|r| r.ends_with("input mouse_up → claimed by Button \"Save\""))
        };
        let rows = event_log_rows(&inspector);
        assert!(
            claimed(&rows),
            "precondition: the click reads in the Event Log:\n{}",
            rows.join("\n")
        );

        // (b) a mouse move after the click does not replace it.
        let _ = inspector.app.on_event(
            WindowId::MAIN,
            &MouseMove::new(openapp_geo::Point::new(14.0, 11.0)).build(),
        );
        settle(&mut inspector);
        let (header, replay) = hit_test_texts(&mut inspector);
        assert!(
            header.contains("kind=mouse_up"),
            "D-15: the Hit Test pane shows the click, not the pointer motion after it \
             (motion is hidden by default, D-11); header: {header:?}"
        );
        assert!(
            !replay.iter().any(|r| r.contains("kind=mouse_move")),
            "D-15: the Hit Test Replay list hides pointer motion by default (D-11); rows: {replay:?}"
        );
        assert!(
            replay.iter().any(|r| r.contains("kind=mouse_down"))
                && replay.iter().any(|r| r.contains("kind=mouse_up")),
            "D-15: the Hit Test Replay list keeps the click's press and release; rows: {replay:?}"
        );

        // (a)+(b) a ring's worth of render instrumentation evicts neither.
        flood_render_instrumentation();
        settle(&mut inspector);
        let rows = event_log_rows(&inspector);
        assert!(
            claimed(&rows),
            "D-15: the click's row stays in the Event Log — summary and claimer — after \
             more render records than the ring holds (it was erased ~0.1 s after it \
             appeared in the animating showcase). Rows:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter()
                .any(|r| r.ends_with("mouse_down on Button \"Save\" → pressed")),
            "D-15: the press row still resolves its target and outcome. Rows:\n{}",
            rows.join("\n")
        );
        assert_eq!(
            openapp_devtools::current_subscriber_inspected_event_count(),
            rows.len(),
            "the status-bar count counts the rows the log keeps (D-05)"
        );
        let (header, replay) = hit_test_texts(&mut inspector);
        assert!(
            header.contains("kind=mouse_up"),
            "D-15: the Hit Test pane keeps the click after the flood; header: {header:?}"
        );
        assert!(
            replay.iter().any(|r| r.contains("kind=mouse_up")),
            "D-15: the Hit Test Replay list keeps the click after the flood; rows: {replay:?}"
        );
        inspector.close();
    });
}
