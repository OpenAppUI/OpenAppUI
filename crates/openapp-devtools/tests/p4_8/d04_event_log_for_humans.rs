//! D-04 — the Event Log must be useful to a person reading it.
//!
//! The owner's export from a live run on a real app held 241 rows, 232 of
//! them `present` (one per frame), and every row was raw `Debug` text:
//! `signal=12884903493`, `widget=163`, `prev=Some(Instant { tv_sec … })`,
//! absolute nanosecond timestamps. The export was an array of preformatted
//! strings. These witnesses pin the four halves of the fix:
//!
//! (a) per-frame render records — `present` among them — stay out of the log
//!     (and do not re-arm the DevTools wake);
//! (b) rows read as human text: widget type instead of a raw id, a signal's
//!     source sites instead of its slot key, times relative to the session in
//!     milliseconds, no `Some(..)` / `Instant { .. }` noise;
//! (c) a click shows up as an input row naming the widget that claimed it;
//! (d) Export writes structured records, one JSON object per event.
use openapp_devtools::panes::EventLog;
use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsSubscriber};
use openapp_trace::{FieldValue, Subscriber, Trace, TraceOrigin, TraceOriginScope};

use crate::common::event_log_probe::Probe;
use crate::common::on_main;

/// An inspected window: its attributed records are the app's.
const INSPECTED: u64 = 0x0D04;

fn emit(
    sub: &mut DevToolsSubscriber,
    name: &'static str,
    wall: u64,
    fields: &[(&'static str, FieldValue<'_>)],
) {
    let _origin = TraceOriginScope::enter(TraceOrigin::from_raw(INSPECTED));
    sub.on_trace(Trace::Event {
        name,
        parent: None,
        fields,
        wall_time_ns: wall,
    });
}

/// Seed one record into the SHARED ring (the one the panes read) under the
/// inspected origin.
fn seed(trace: Trace<'_>) {
    let _origin = TraceOriginScope::enter(TraceOrigin::from_raw(INSPECTED));
    openapp_devtools::current_subscriber_handle()
        .expect("installed")
        .lock()
        .expect("ring")
        .on_trace(trace);
}

/// Install the shared ring and declare the probe's own window the DevTools
/// window, so the probe's records stay out of the ring exactly as the real
/// DevTools window's do. Seed after this, then build the probe (an Event Log
/// seeds its rows from the ring when it is built).
fn install_ring() {
    install_devtools_with(DevToolsConfig::default());
    openapp_devtools::__set_devtools_opened_window_raw_for_test(
        openapp_platform::WindowId::MAIN.raw().get(),
    );
}

/// The leading `<number> ms` of a row, if it has one.
fn row_ms(row: &str) -> Option<f64> {
    let head = row.trim_start();
    let end = head.find(" ms")?;
    head[..end].trim_start_matches('+').trim().parse().ok()
}

// (a) ────────────────────────────────────────────────────────────────────────

#[test]
fn per_frame_records_including_present_stay_out_of_the_event_log() {
    on_main(|| {
        let mut sub = DevToolsSubscriber::with_capacity(64);
        let epoch = openapp_devtools::current_ring_epoch();
        // `present` is emitted once per drawn frame (openapp-platform app.rs).
        emit(
            &mut sub,
            "present",
            1,
            &[("backend", FieldValue::Str("metal"))],
        );
        assert_eq!(
            openapp_devtools::current_ring_epoch(),
            epoch,
            "a per-frame `present` must not count as inspected-app activity: it \
             re-arms the DevTools wake every frame"
        );
        // The other records the framework emits on every frame (or on every
        // caret blink) while the app does nothing.
        for name in [
            "present::pass",
            "animation::tick",
            "fps_overlay::reading",
            "blink::toggle",
        ] {
            emit(&mut sub, name, 2, &[]);
        }
        emit(
            &mut sub,
            "signal::set",
            3,
            &[("signal", FieldValue::U64(7))],
        );
        let shown: Vec<_> = EventLog
            .entries(&sub, 0)
            .iter()
            .map(|r| r.name.clone())
            .collect();
        assert_eq!(
            shown,
            vec!["signal::set".to_string()],
            "the Event Log shows the app's activity, not per-frame render records \
             (the owner's export: 232 of 241 rows were `present`)"
        );
    });
}

// (b) ────────────────────────────────────────────────────────────────────────

#[test]
fn rows_name_widgets_and_signal_sites_with_session_relative_times() {
    on_main(|| {
        install_ring();
        let start = 7_000_000_000_u64;
        // The ring knows widget 163 is a Button from its layout record.
        let span = openapp_trace::__alloc_span_id();
        seed(Trace::SpanEnter {
            id: span,
            parent: None,
            name: "layout::commit",
            fields: &[
                ("widget", FieldValue::U64(163)),
                ("type_name", FieldValue::Str("Button")),
            ],
            wall_time_ns: start,
        });
        seed(Trace::Event {
            name: "runtime::mark_paint_dirty",
            parent: None,
            fields: &[
                (
                    "file",
                    FieldValue::Str("crates/openapp-widget/src/runtime.rs"),
                ),
                ("line", FieldValue::U64(6622)),
                ("widget", FieldValue::U64(163)),
            ],
            wall_time_ns: start + 1_000_000,
        });
        let instant = Some(std::time::Instant::now());
        let none: Option<std::time::Instant> = None;
        seed(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[
                ("file", FieldValue::Str("examples/ledger/src/grid.rs")),
                ("line", FieldValue::U64(42)),
                ("signal", FieldValue::U64(12_884_903_493)),
                ("prev", FieldValue::Debug(&instant)),
                ("new", FieldValue::Debug(&none)),
            ],
            wall_time_ns: start + 251_000_000,
        });
        let probe = Probe::with_rows(Vec::new());
        let rows = probe.rows();
        let joined = rows.join("\n");
        for raw in [
            "kind=Event",
            "widget=163",
            "12884903493",
            "Instant {",
            "tv_sec",
            "Some(",
            "7001000000",
        ] {
            assert!(
                !joined.contains(raw),
                "Event Log rows must read as human text, not raw Debug — found \
                 {raw:?} in:\n{joined}"
            );
        }
        let repaint = rows
            .iter()
            .find(|r| r.contains("Button"))
            .unwrap_or_else(|| {
                panic!("the repaint row names widget 163 by its type (Button):\n{joined}")
            });
        let signal = rows
            .iter()
            .find(|r| r.contains("grid.rs:42"))
            .unwrap_or_else(|| panic!("the signal row names the site that wrote it:\n{joined}"));
        let (t_repaint, t_signal) = (
            row_ms(repaint).unwrap_or_else(|| panic!("row starts with a ms time: {repaint:?}")),
            row_ms(signal).unwrap_or_else(|| panic!("row starts with a ms time: {signal:?}")),
        );
        assert!(
            (t_signal - t_repaint - 250.0).abs() < 0.05,
            "row times are milliseconds on one session clock: the two records \
             are 250 ms apart, the rows read {t_repaint} ms and {t_signal} ms"
        );
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    });
}

// (c) ────────────────────────────────────────────────────────────────────────

#[test]
fn a_click_reads_as_an_input_row_naming_the_widget_that_claimed_it() {
    on_main(|| {
        use openapp_platform::input_recipe::{MouseDown, MouseUp};
        use openapp_platform::{App as _, WindowId};
        let mut inspector = crate::common::lifecycle::Inspector::with_inspected(|| {
            Box::new(openapp_widgets::button("Save"))
        });
        let mut painter = openapp_paint::test_support::MockPainter::new();
        inspector
            .app
            .draw(WindowId::MAIN, &mut painter, crate::common::lifecycle::SIZE);
        let at = openapp_geo::Point::new(12.0, 10.0);
        let _ = inspector
            .app
            .on_event(WindowId::MAIN, &MouseDown::new(at).build());
        let _ = inspector
            .app
            .on_event(WindowId::MAIN, &MouseUp::new(at).build());
        inspector.with_root(|root| root.set_active_group(2));
        for _ in 0..4 {
            inspector.paint(crate::common::lifecycle::SIZE);
        }
        let rows = event_log_rows(&inspector);
        let joined = rows.join("\n");
        assert!(
            rows.iter()
                .any(|r| r.contains("mouse_down") && r.contains("Button") && r.contains("Save")),
            "a click on the inspected app's Save button shows as an input row \
             naming the widget that claimed it (Button \"Save\"):\n{joined}"
        );
        // The press is not ignored: the runtime holds a left press on the
        // widget it hit until the release. Its row must say so, never that
        // nothing handled it (verifier V2: `mouse_down on Button "Save" →
        // not handled` beside `mouse_up → claimed by Button "Save"`).
        let down: Vec<&String> = rows
            .iter()
            .filter(|r| r.contains("input mouse_down"))
            .collect();
        assert_eq!(down.len(), 1, "one press row:\n{joined}");
        assert!(
            down[0].ends_with("mouse_down on Button \"Save\" → pressed"),
            "D-04: the press row reads `input mouse_down on Button \"Save\" → pressed`; got {:?}\n{joined}",
            down[0]
        );
        assert!(
            rows.iter()
                .any(|r| r.ends_with("input mouse_up → claimed by Button \"Save\"")),
            "the release row names the claimer:\n{joined}"
        );
    });
}

// (e) ────────────────────────────────────────────────────────────────────────

fn inspected_with_an_app_signal() -> Box<dyn openapp_widget::Widget> {
    use openapp_widgets::{button, column};
    let save = button("Save");
    // The app's own state: minted HERE (an app site), written by the click.
    let saves: openapp_signals::Signal<u32> = openapp_signals::Signal::new(0);
    let writer = saves.clone();
    save.clicked().listen(move |_| writer.update(|n| *n += 1));
    Box::new(column().child(save).child(openapp_widgets::text("Ready")))
}

/// Verifier V2: with motion hidden, about 45 of 65 rows were the framework's
/// own signal writes — mount bookkeeping (`mount_bound.rs`,
/// `id_publication.rs`), focus, scroll extents, the DevTools bridge's own AX
/// revision, an `Event`'s backing cell (`ops/function.rs = () (was ())`).
/// A person reads their app: by default the log shows the click and the
/// signals the APP minted or wrote; a "Framework" toggle shows the rest.
#[test]
fn a_mount_and_a_click_show_the_click_and_the_apps_own_signals() {
    on_main(|| {
        use openapp_platform::input_recipe::{MouseDown, MouseUp};
        use openapp_platform::{App as _, WindowId};
        let mut inspector =
            crate::common::lifecycle::Inspector::with_inspected(inspected_with_an_app_signal);
        let mut painter = openapp_paint::test_support::MockPainter::new();
        inspector
            .app
            .draw(WindowId::MAIN, &mut painter, crate::common::lifecycle::SIZE);
        let at = openapp_geo::Point::new(12.0, 10.0);
        let _ = inspector
            .app
            .on_event(WindowId::MAIN, &MouseDown::new(at).build());
        let _ = inspector
            .app
            .on_event(WindowId::MAIN, &MouseUp::new(at).build());
        inspector
            .app
            .draw(WindowId::MAIN, &mut painter, crate::common::lifecycle::SIZE);
        inspector.with_root(|root| root.set_active_group(2));
        for _ in 0..4 {
            inspector.paint(crate::common::lifecycle::SIZE);
        }
        let rows = event_log_rows(&inspector);
        let joined = rows.join("\n");
        let signal_rows: Vec<&String> =
            rows.iter().filter(|r| r.contains(" ms  signal ")).collect();
        assert!(
            signal_rows
                .iter()
                .any(|r| r.contains("d04_event_log_for_humans.rs")),
            "the app's own signal (minted and written in this file) shows:\n{joined}"
        );
        let framework: Vec<&&String> = signal_rows
            .iter()
            .filter(|r| !r.contains("d04_event_log_for_humans.rs"))
            .collect();
        assert!(
            framework.is_empty(),
            "D-04: by default the log shows no framework-internal signal write \
             (mount bookkeeping, focus, scroll extents, the DevTools bridge, an \
             Event's backing cell); these {} rows leaked:\n{}\n\nall rows:\n{joined}",
            framework.len(),
            framework
                .iter()
                .map(|r| r.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert!(
            rows.iter().any(|r| r.contains("input mouse_down")),
            "the press shows:\n{joined}"
        );
        assert!(
            rows.iter().any(|r| r.contains("input mouse_up")),
            "the release shows:\n{joined}"
        );

        // The toggle shows them.
        let toggle = inspector
            .app
            .ax_hits(inspector.window)
            .expect("DevTools AX publication")
            .into_iter()
            .find(|hit| hit.announced_label.as_deref() == Some("Framework"))
            .and_then(|hit| hit.bounds)
            .expect("the Event Log header holds a \"Framework\" toggle");
        let at = openapp_geo::Point::new(
            toggle.origin.x + 8.0,
            toggle.origin.y + toggle.size.height / 2.0,
        );
        let _ = inspector
            .app
            .on_event(inspector.window, &MouseDown::new(at).build());
        let _ = inspector
            .app
            .on_event(inspector.window, &MouseUp::new(at).build());
        for _ in 0..4 {
            inspector.paint(crate::common::lifecycle::SIZE);
        }
        let shown = event_log_rows(&inspector);
        assert!(
            shown
                .iter()
                .any(|r| r.contains(" ms  signal ") && !r.contains("d04_event_log_for_humans.rs")),
            "the \"Framework\" toggle shows the framework's own writes:\n{}",
            shown.join("\n")
        );
    });
}

/// The rows the DevTools window's (wide) Event Log shows.
fn event_log_rows(inspector: &crate::common::lifecycle::Inspector) -> Vec<String> {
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

// (d) ────────────────────────────────────────────────────────────────────────

#[test]
fn export_writes_one_structured_json_record_per_event() {
    on_main(|| {
        use openapp_platform::dialog::{with_scripted_backend, ScriptedDialogResponse};
        if !openapp_async::spawner_installed() {
            openapp_widget::install_async_spawner(openapp_async::tokio_spawner());
        }
        install_ring();
        seed(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[
                ("file", FieldValue::Str("examples/ledger/src/grid.rs")),
                ("line", FieldValue::U64(42)),
                ("signal", FieldValue::U64(12_884_903_493)),
                ("new", FieldValue::Debug(&true)),
            ],
            wall_time_ns: 9_000_000_000,
        });
        let mut probe = Probe::with_rows(Vec::new());
        let path = std::env::temp_dir().join(format!("d04-export-{}.json", std::process::id()));
        let _ = with_scripted_backend(vec![ScriptedDialogResponse::Path(path.clone())], || {
            probe.0.click_label("Export JSON");
            let h = &mut probe.0;
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
        });
        let text = std::fs::read_to_string(&path).expect("export written");
        std::fs::remove_file(&path).ok();
        let doc: serde_json::Value =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("export is JSON ({e}):\n{text}"));
        let records = doc
            .as_array()
            .unwrap_or_else(|| panic!("export is an array:\n{text}"));
        assert!(!records.is_empty(), "the seeded event is exported:\n{text}");
        for record in records {
            assert!(
                record.is_object(),
                "each exported event is a structured record (an object), not a \
                 preformatted string — got {record}"
            );
        }
        let set = records
            .iter()
            .find(|r| r["name"] == "signal::set")
            .unwrap_or_else(|| panic!("the signal::set record carries its name:\n{text}"));
        assert!(
            set["t_ms"].is_number(),
            "a record has a numeric session time: {set}"
        );
        assert_eq!(set["kind"], "Event", "a record names its kind: {set}");
        assert_eq!(
            set["fields"]["signal"].as_u64(),
            Some(12_884_903_493),
            "fields are an object of typed values: {set}"
        );
        assert_eq!(
            set["fields"]["line"].as_u64(),
            Some(42),
            "fields keep their numbers: {set}"
        );
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    });
}
