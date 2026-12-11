//! D-11 — pointer motion stays out of the Event Log by default.
//!
//! Moving the mouse over the inspected app filled the owner's log with
//! `mouse_move` / `mouse_enter` / `mouse_leave` dispatches and the hover
//! repaints they cause. By default the log hides them; a visible
//! "Pointer motion" toggle in the Event Log's header shows them, and the
//! status-bar count follows the same choice (D-05).
use openapp_devtools::{install_devtools_with, DevToolsConfig};
use openapp_trace::{FieldValue, Subscriber, Trace, TraceOrigin, TraceOriginScope};

use crate::common::event_log_probe::Probe;
use crate::common::on_main;

const INSPECTED: u64 = 0x0D11;

fn seed(name: &'static str, fields: &[(&'static str, FieldValue<'_>)], wall: u64) {
    let _origin = TraceOriginScope::enter(TraceOrigin::from_raw(INSPECTED));
    openapp_devtools::current_subscriber_handle()
        .expect("installed")
        .lock()
        .expect("ring")
        .on_trace(Trace::Event {
            name,
            parent: None,
            fields,
            wall_time_ns: wall,
        });
}

fn dispatch(kind: &'static str, wall: u64) {
    seed(
        "runtime::dispatch_event",
        &[
            ("window_id", FieldValue::U64(INSPECTED)),
            ("event_kind", FieldValue::Str(kind)),
        ],
        wall,
    );
}

fn motion_rows(rows: &[String]) -> Vec<String> {
    rows.iter()
        .filter(|r| {
            r.contains("mouse_move")
                || r.contains("mouse_enter")
                || r.contains("mouse_leave")
                || r.contains("repaint")
        })
        .cloned()
        .collect()
}

#[test]
fn pointer_motion_is_hidden_by_default_and_shown_by_the_header_toggle() {
    on_main(|| {
        install_devtools_with(DevToolsConfig::default());
        openapp_devtools::__set_devtools_opened_window_raw_for_test(
            openapp_platform::WindowId::MAIN.raw().get(),
        );
        dispatch("mouse_enter", 1_000_000);
        dispatch("mouse_move", 2_000_000);
        // The hover repaint a pointer entering a button causes.
        seed(
            "runtime::mark_paint_dirty",
            &[("widget", FieldValue::U64(9))],
            2_500_000,
        );
        dispatch("mouse_leave", 3_000_000);
        dispatch("mouse_down", 4_000_000);
        seed("signal::set", &[("signal", FieldValue::U64(5))], 5_000_000);
        // An Event Log seeds its rows from the ring when it is built.
        let mut probe = Probe::with_rows(Vec::new());
        {
            let h = &mut probe.0;
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
        }

        let rows = probe.rows();
        assert_eq!(
            motion_rows(&rows),
            Vec::<String>::new(),
            "pointer motion (moves, enter/leave, hover repaints) is hidden by \
             default — rows:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter().any(|r| r.contains("mouse_down")),
            "a press is not motion and stays in the log:\n{}",
            rows.join("\n")
        );
        assert_eq!(
            openapp_devtools::current_subscriber_inspected_event_count(),
            rows.len(),
            "the status-bar count counts what the log shows (motion hidden)"
        );

        probe.0.click_label("Pointer motion");
        {
            let h = &mut probe.0;
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
        }
        let rows = probe.rows();
        let motion = motion_rows(&rows);
        assert_eq!(
            motion.len(),
            4,
            "the header toggle shows the motion rows (enter, move, hover repaint, \
             leave) — rows:\n{}",
            rows.join("\n")
        );
        assert_eq!(
            openapp_devtools::current_subscriber_inspected_event_count(),
            rows.len(),
            "the status-bar count follows the toggle"
        );
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    });
}
