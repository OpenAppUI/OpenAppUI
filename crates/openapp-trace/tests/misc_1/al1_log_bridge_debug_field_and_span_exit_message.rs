//! **trace-airtight AL1 — `LogBridgeSubscriber` MESSAGE-render completeness:
//! the `FieldValue::Debug` field arm + the `SpanExit` message format.**
//!
//! ## What this pins
//!
//! Two `LogBridgeSubscriber` render arms that the existing bridge suite drives
//! the LEVEL/TARGET of but never reads the MESSAGE content of, end to end
//! through the installed bridge:
//!
//!   1. **`FieldValue::Debug` field render** (`log_bridge.rs:95-97` — the
//!      `key={v:?}` arm). Every prior bridge witness
//!      (`t8_log_bridge_level_mapping`, `p4_7_12_log_bridge_real_producer`,
//!      `p4_7_12_log_bridge_no_subscriber_budget`) drives only `Str`/`U64`
//!      fields, so the `Debug` arm of `render_fields` was UNWITNESSED
//!      end-to-end. This emits a real `&dyn fmt::Debug` field through the
//!      installed bridge and asserts the captured `log::Record` message carries
//!      the `{:?}` (Debug) rendering of the payload — NOT a Display/Str form.
//!      A refactor that routed the Debug arm through `Display`, dropped it, or
//!      panicked would RED here (the whole prior suite passes such a refactor).
//!
//!   2. **`SpanExit` message format** (`log_bridge.rs:113-118` — the fixed
//!      `target: "span::exit"`, message `id={id:?} duration_ns={duration_ns}`).
//!      `t8_log_bridge_level_mapping` pins the SpanExit record's TARGET
//!      (`span::exit`) + LEVEL (`Trace`), but NO test asserts the exit record's
//!      MESSAGE carries the id and duration. A regression that emitted an
//!      empty/garbled exit message (losing id or duration on the `log` facade)
//!      passes the whole suite today. This asserts the captured `span::exit`
//!      record's message contains both `id=` and `duration_ns=`, and the actual
//!      span id round-tripped from the matching `span_enter!`.
//!
//!   3. **SpanExit name/fields-discard asymmetry** (`log_bridge.rs:113-118` vs
//!      `109-112`/`120-122`). The `SpanEnter`/`Event` arms render `fields`; the
//!      `SpanExit` arm carries NO `name`/`fields` (the `Trace::SpanExit` variant
//!      has none — `trace.rs:34-40`) and renders ONLY `id`/`duration_ns`. This
//!      pins that genuine asymmetry by value: the exit message contains the id +
//!      duration keys and does NOT smuggle in any `key=value` user-field pair
//!      from the span's enter-side fields.
//!
//! ## is_red + why
//!
//! is_red = **false** (characterization). The bridge already renders both arms
//! this way at HEAD; this turns two documented-but-message-unwitnessed render
//! contracts into band-aid-immune witnesses. None of these assertions can pass
//! while the corresponding render arm is broken.
//!
//! AP#18 revert-replay (each arm bites a real regression):
//!   - route the `FieldValue::Debug` arm through `Display`/`{v}` (or drop it) →
//!     the Debug-render `contains("Al1DebugPayload")` / structured-field
//!     assertion REDs (a Display impl that printed something else would not
//!     carry the derived-Debug shape);
//!   - emit an empty or id-less/duration-less `SpanExit` message → the
//!     `contains("id=")` / `contains("duration_ns=")` / round-tripped-id
//!     assertion REDs;
//!   - smuggle the enter-side `name`/fields into the exit message → the
//!     "exit message carries no enter-side user field" assertion REDs.
//!
//! ## Observable (band-aid-immune)
//!
//! A REAL process-global `log::Log` sink captures every `log::Record` the bridge
//! emits; the assertions read `format!("{}", record.args())` — the EXACT message
//! string a user's logger renders. Not a return code, not the `Trace` enum, not
//! the bridge's internal `String`. The emits are driven through the production
//! emit macros (`event!`, `span_enter!`, `span_exit!`), NOT hand-built `Trace`
//! values.
//!
//! ## Anchors
//!
//! - `FieldValue::Debug` render arm: `crates/openapp-trace/src/log_bridge.rs:95-97`.
//! - `SpanExit` message format: `crates/openapp-trace/src/log_bridge.rs:113-118`.
//! - `FieldValue::Debug` producer path: `crates/openapp-trace/src/field.rs:113-117`.
//! - `Trace::SpanExit` (no name/fields): `crates/openapp-trace/src/trace.rs:34-40`.
//! - Sibling (level/target, NOT message content):
//!   `crates/openapp-trace/tests/t8_log_bridge_level_mapping.rs`.
//! - Sibling (Str/U64 message round-trip, NOT Debug/SpanExit):
//!   `crates/openapp-trace/tests/p4_7_12_log_bridge_real_producer.rs`.
//!
//! ## Thread-pin note (THREAD-PIN HAZARD)
//!
//! `subscriber.rs::assert_main_thread()` pins the FIRST thread to touch the
//! global subscriber slot in a process-global `OnceLock<ThreadId>` and
//! `assert_eq!`s (unconditional — debug AND release) that every later
//! `set_subscriber`/`dispatch` runs on that SAME thread. cargo's libtest runs
//! each `#[test]` fn on its OWN spawned thread, so this binary's TWO
//! slot-touching `#[test]` fns route ALL slot access (install + emit) through
//! one persistent worker via `on_main(..)`, copying the sanctioned pattern from
//! `tests/p4_7_12_log_bridge_real_producer.rs`. (`nextest` masks this with
//! process-per-test isolation; the standard is GREEN under BOTH.) This binary
//! owns its OWN process-global `log` sink (a FRESH binary).
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` these tests. DO NOT weaken the message-content assertions
//! — they pin the genuine documented render forms of the `Debug` field arm and
//! the `SpanExit` message.

// This witness asserts the bridge converts real emits into `log::Record`s whose
// MESSAGE content carries the rendered fields (delivery), so it requires the
// emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::fmt;
use std::sync::Mutex;
use std::sync::OnceLock;

use log::{Level, LevelFilter, Log, Metadata, Record};

use openapp_trace::{event, set_subscriber, span_enter, span_exit, LogBridgeSubscriber};

// ─── Singleton-worker harness (THREAD-PIN HAZARD) ───────────────────────────

use openapp_test_worker::on_main;

// ─── Process-global capturing log sink (this binary owns its own) ───────────

/// One captured `log::Record`, flattened to owned data so the witness can
/// assert on its MESSAGE after the borrow ends.
#[derive(Clone, Debug)]
struct CapturedRecord {
    #[allow(dead_code)] // captured for the Debug repr / future arms
    level: Level,
    target: String,
    message: String,
}

struct CapturingLog;

static CAPTURED: OnceLock<Mutex<Vec<CapturedRecord>>> = OnceLock::new();

fn captured() -> &'static Mutex<Vec<CapturedRecord>> {
    CAPTURED.get_or_init(|| Mutex::new(Vec::new()))
}

impl Log for CapturingLog {
    fn enabled(&self, _metadata: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        captured()
            .lock()
            .expect("capture lock")
            .push(CapturedRecord {
                level: record.level(),
                target: record.target().to_string(),
                // Render the `fmt::Arguments` message exactly as a user's logger
                // would — this is the "rendered fact".
                message: format!("{}", record.args()),
            });
    }

    fn flush(&self) {}
}

fn install_capture_sink_once() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let _ = log::set_boxed_logger(Box::new(CapturingLog));
        log::set_max_level(LevelFilter::Trace);
    });
}

fn snapshot() -> Vec<CapturedRecord> {
    captured().lock().expect("capture lock").clone()
}

/// A structured, NON-string payload routed through the `&dyn fmt::Debug`
/// producer path into `FieldValue::Debug`. Its derived `Debug` render is the
/// observable that the bridge's `key={v:?}` arm must reproduce — a Display /
/// Str rendering would NOT carry this struct-name + field shape.
#[derive(Debug)]
#[allow(dead_code)] // fields read only via the derived Debug render asserted below
struct Al1DebugPayload {
    code: u32,
    label: &'static str,
}

// ─── Tests ──────────────────────────────────────────────────────────────────

/// Gap 2: a `FieldValue::Debug` field, emitted through the installed bridge,
/// renders into the `log::Record` message via the `{:?}` (Debug) form.
#[test]
fn debug_field_renders_through_bridge_as_debug_form() {
    on_main(|| {
        install_capture_sink_once();
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));

        let payload = Al1DebugPayload {
            code: 7,
            label: "boom",
        };
        // REAL producer emit, with the field explicitly coerced to the
        // `&dyn fmt::Debug` producer path (the ONLY path into
        // `FieldValue::Debug`). A concrete `&str` would route to `Str`, so the
        // explicit coercion is what reaches the bridge's Debug render arm. The
        // `&dyn fmt::Debug` typed binding makes the coercion explicit without
        // a parenthesized cast (clippy: no redundant parens in the macro arg).
        let dbg_field: &dyn fmt::Debug = &payload;
        event!("al1::debug_field", "payload" => dbg_field);
    });

    let recs = snapshot();
    let rec = recs
        .iter()
        .find(|r| r.target == "al1::debug_field")
        .unwrap_or_else(|| {
            panic!(
                "LogBridgeSubscriber must convert the real event! emit (with a Debug field) into a \
                 log::Record targeted at the event name. Captured: {recs:?}"
            )
        });

    // The Debug payload renders via the `{:?}` arm (log_bridge.rs:95-97). The
    // derived `Debug` of `Al1DebugPayload` is `Al1DebugPayload { code: 7, label:
    // "boom" }` — assert the struct name AND a field appear, which a Display /
    // Str render of the same value could NOT produce.
    assert!(
        rec.message.contains("payload=Al1DebugPayload"),
        "the Debug field (payload => &dyn fmt::Debug) must render through the bridge as `key={{:?}}` \
         (log_bridge.rs:95-97) — the message must carry `payload=Al1DebugPayload`; got message {:?}",
        rec.message
    );
    assert!(
        rec.message.contains("code: 7") && rec.message.contains("label: \"boom\""),
        "the Debug render must reproduce the payload's `{{:?}}` form (the derived struct fields), \
         not a Display/Str proxy; got message {:?}",
        rec.message
    );
}

/// Gap 3 + Gap 7: the `SpanExit` record's MESSAGE carries `id=` and
/// `duration_ns=` (and the round-tripped span id), and carries NO enter-side
/// user field (the name/fields-discard asymmetry).
#[test]
fn span_exit_message_carries_id_and_duration_and_no_enter_fields() {
    let exit_id = on_main(|| {
        install_capture_sink_once();
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));

        // The span carries a distinctive enter-side user field. The EXIT record
        // must NOT smuggle it in (SpanExit has no fields — trace.rs:34-40).
        let id = span_enter!("al1::exit_span", "distinctive_enter_field" => 12345_u64);
        span_exit!(id);
        id.as_u64()
    });

    let recs = snapshot();

    // The fixed-target exit record (log_bridge.rs:113-118).
    let exit = recs
        .iter()
        .find(|r| r.target == "span::exit")
        .unwrap_or_else(|| {
            panic!(
                "LogBridgeSubscriber must convert the real span_exit! emit into a log::Record \
                 targeted at the fixed \"span::exit\". Captured: {recs:?}"
            )
        });

    // Gap 3: the message carries BOTH the id and the duration keys.
    assert!(
        exit.message.contains("id="),
        "the SpanExit message must carry `id=` (log_bridge.rs:113-118); got message {:?}",
        exit.message
    );
    assert!(
        exit.message.contains("duration_ns="),
        "the SpanExit message must carry `duration_ns=` (log_bridge.rs:113-118); got message {:?}",
        exit.message
    );
    // The ACTUAL span id round-trips into the exit message. `SpanId`'s `Debug`
    // is rendered via `{id:?}`; the underlying value is `exit_id`, so the
    // decimal must appear in the `id=...` rendering.
    assert!(
        exit.message.contains(&exit_id.to_string()),
        "the SpanExit message must carry the matching span's id ({exit_id}); got message {:?}",
        exit.message
    );

    // Gap 7: the exit message must NOT carry the enter-side user field — the
    // SpanExit variant has no name/fields, so the enter-side
    // `distinctive_enter_field=12345` must NOT appear on the exit record.
    assert!(
        !exit.message.contains("distinctive_enter_field"),
        "the SpanExit message must NOT smuggle in the enter-side user field \
         (SpanExit carries no fields — trace.rs:34-40, log_bridge.rs:113-118); got message {:?}",
        exit.message
    );

    // Cross-check the asymmetry is real, not vacuous: the ENTER record DID carry
    // the user field (so the absence above is a genuine discard, not a missing
    // emit).
    let enter = recs
        .iter()
        .find(|r| r.target == "al1::exit_span")
        .unwrap_or_else(|| {
            panic!(
                "the matching span_enter! must have produced a log::Record targeted at the span \
                 name. Captured: {recs:?}"
            )
        });
    assert!(
        enter.message.contains("distinctive_enter_field=12345"),
        "the SpanEnter record must carry the enter-side field (proving the exit-side discard above \
         is a genuine asymmetry, not a missing emit); got enter message {:?}",
        enter.message
    );
}
