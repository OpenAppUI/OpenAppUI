//! P4.26k Sub-deliverable B — `FlameBar` Display + JSON export
//! format-stability witnesses.
//!
//! Pins both the textual Display shape AND the hand-rolled JSON
//! export shape (`FlameBar::to_json()`). The JSON is for
//! export-to-external-profiler workflows (e.g. flamegraph.pl input,
//! Speedscope JSON, Chrome trace-viewer). Hand-rolled per card
//! binding contract — no `serde_json` workspace dep.
//!
//! # Pinned v0.1 shapes
//!
//! Display: `[span#<id> <name> @<start_ns>ns dur=<dur|none>ns parent=<pid|none>]`
//!
//! JSON: `{"name":"<name>","id":<id>,"parent":<pid|null>,"duration_ns":<dur|null>,"start_wall_time_ns":<start>}`
//!
//! See `docs/build/impl/p4-26k-format-stability-export.md`.

use openapp_devtools::panes::FlameBar;

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26K_FLAME_BAR_JSON_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=format-stability-witness; mechanism=FlameBar::to_json hand-rolled JSON serializer output matches pinned expected shape — keys in fixed order (name, id, parent, duration_ns, start_wall_time_ns), null literal for absent parent/duration, no surrounding whitespace, no trailing newline
#[test]
fn flame_bar_to_json_matches_pinned_shape() {
    if std::env::var("OPENAPP_P4_26K_FLAME_BAR_JSON_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26K_FLAME_BAR_JSON_REVERT=1 — FlameBar::to_json \
             pinned shape revert active"
        );
    }
    let id = openapp_trace::__alloc_span_id();
    let bar = FlameBar {
        name: "widget::paint".to_string(),
        id,
        parent: None,
        duration_ns: Some(5000),
        start_wall_time_ns: 100,
    };
    let expected = format!(
        r#"{{"name":"widget::paint","id":{},"parent":null,"duration_ns":5000,"start_wall_time_ns":100}}"#,
        id.as_u64()
    );
    assert_eq!(bar.to_json(), expected);
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26K_FLAME_BAR_DISPLAY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=format-stability-witness; mechanism=FlameBar Display impl matches pinned expected output — shape "[span#<id> <name> @<start>ns dur=<dur|none>ns parent=<pid|none>]"; absent duration renders the literal "none" rather than omitting the field
#[test]
fn flame_bar_display_matches_pinned_format_with_in_flight_span() {
    if std::env::var("OPENAPP_P4_26K_FLAME_BAR_DISPLAY_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26K_FLAME_BAR_DISPLAY_REVERT=1 — FlameBar Display \
             pinned shape revert active"
        );
    }
    let id = openapp_trace::__alloc_span_id();
    let parent_id = openapp_trace::__alloc_span_id();
    // In-flight span — duration_ns is None — renders as `dur=nonens`.
    let bar = FlameBar {
        name: "frame".to_string(),
        id,
        parent: Some(parent_id),
        duration_ns: None,
        start_wall_time_ns: 9000,
    };
    let expected = format!(
        "[span#{} frame @9000ns dur=nonens parent={}]",
        id.as_u64(),
        parent_id.as_u64()
    );
    assert_eq!(format!("{bar}"), expected);
}
