//! **trace-airtight T8 — contract-completeness pin: `LogBridgeSubscriber`
//! per-variant level mapping.**
//!
//! ## What this pins
//!
//! The documented level mapping (`log_bridge.rs:25-32`, applied at
//! `log_bridge.rs:108-123`): when the built-in `LogBridgeSubscriber` is the
//! installed subscriber, each emitted `Trace` lands on the `log` facade at a
//! deterministic level keyed by variant:
//!
//!   - `Trace::Event`     → `log::Level::Debug`
//!   - `Trace::SpanEnter` → `log::Level::Trace`
//!   - `Trace::SpanExit`  → `log::Level::Trace`
//!
//! Each is pinned PER VARIANT by driving a REAL producer emit (`event!`,
//! `span_enter!`, `span_exit!` — the exact path upstream crates use) through
//! the installed bridge and reading the captured `log::Record`'s `level()`.
//! The existing `p4_7_12_log_bridge_real_producer.rs` pins the
//! TARGET/MESSAGE round-trip but NOT the per-variant level; this completes the
//! mapping contract.
//!
//! ## is_red + why
//!
//! is_red = **false** (characterization). The bridge already maps levels this
//! way at HEAD; this turns the documented (but un-spec-surfaced — see
//! `log_bridge.rs:24-26`) level table into a band-aid-immune witness. A
//! refactor that flipped `Event` to `Trace`, or routed `SpanEnter`/`SpanExit`
//! to `Debug`, would RED here.
//!
//! ## Observable (band-aid-immune)
//!
//! A REAL process-global `log::Log` sink captures every record the bridge
//! emits; the assertions read `record.level()` straight off the captured
//! `log::Record`. That is the genuine `log`-facade fact a user's logger sees —
//! not a return code, not the trace enum, not a formatted-string proxy. The
//! emits are driven through the production emit macros, NOT hand-built `Trace`
//! values.
//!
//! ## Anchors
//!
//! - Level mapping doc: `crates/openapp-trace/src/log_bridge.rs:25-32`.
//! - Level mapping impl: `crates/openapp-trace/src/log_bridge.rs:108-123`
//!   (`SpanEnter`/`SpanExit` → `Level::Trace`; `Event` → `Level::Debug`).
//! - Sibling (target/message round-trip, NOT level):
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
//! one persistent worker via `on_main(..)`, copying the sanctioned pattern
//! from `tests/p4_7_12_log_bridge_real_producer.rs`. (`nextest` masks this
//! with process-per-test isolation; the standard is GREEN under BOTH.) This
//! binary owns its OWN process-global `log` sink (a FRESH binary, per the T8
//! brief's option to not extend the existing real-producer binary).
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` these tests. DO NOT weaken the per-variant
//! `record.level()` assertions — they pin the genuine documented level table.

// This witness asserts the bridge converts real emits into `log::Record`s at
// the documented levels (delivery), so it requires the emit macros to expand
// to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use log::{Level, LevelFilter, Log, Metadata, Record};

use openapp_trace::{event, set_subscriber, span_enter, span_exit, LogBridgeSubscriber};

// ─── Singleton-worker harness (THREAD-PIN HAZARD) ───────────────────────────

use openapp_test_worker::on_main;

// ─── Process-global capturing log sink (this binary owns its own) ───────────

/// One captured `log::Record`, flattened to owned data so the witness can
/// assert on its LEVEL after the borrow ends.
#[derive(Clone, Debug)]
struct CapturedRecord {
    level: Level,
    target: String,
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
            });
    }

    fn flush(&self) {}
}

/// Install the process-global capturing sink once. The `log` crate permits
/// exactly one `set_boxed_logger` per process; this binary is isolated, so
/// this is the only installer.
fn install_capture_sink_once() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let _ = log::set_boxed_logger(Box::new(CapturingLog));
        // Trace-floor so SpanEnter/SpanExit (Level::Trace) are not filtered.
        log::set_max_level(LevelFilter::Trace);
    });
}

fn snapshot() -> Vec<CapturedRecord> {
    captured().lock().expect("capture lock").clone()
}

// ─── Tests ──────────────────────────────────────────────────────────────────

#[test]
fn event_maps_to_log_level_debug() {
    on_main(|| {
        install_capture_sink_once();
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));
        // REAL producer emit through the production macro.
        event!("t8::level::event");
    });

    let recs = snapshot();
    let rec = recs
        .iter()
        .find(|r| r.target == "t8::level::event")
        .unwrap_or_else(|| {
            panic!(
                "LogBridgeSubscriber must convert the real event! emit into a log::Record targeted \
                 at the event name. Captured: {recs:?}"
            )
        });
    assert_eq!(
        rec.level,
        Level::Debug,
        "Trace::Event must map to log::Level::Debug (log_bridge.rs:25-32, 120-122); got {:?}",
        rec.level
    );
}

#[test]
fn span_enter_and_exit_map_to_log_level_trace() {
    on_main(|| {
        install_capture_sink_once();
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));
        // REAL producer span pair through the production macros.
        let id = span_enter!("t8::level::span");
        span_exit!(id);
    });

    let recs = snapshot();

    // SpanEnter → target == span name → Level::Trace.
    let enter = recs
        .iter()
        .find(|r| r.target == "t8::level::span")
        .unwrap_or_else(|| {
            panic!(
                "LogBridgeSubscriber must convert the real span_enter! emit into a log::Record \
                 targeted at the span name. Captured: {recs:?}"
            )
        });
    assert_eq!(
        enter.level,
        Level::Trace,
        "Trace::SpanEnter must map to log::Level::Trace (log_bridge.rs:25-32, 109-112); got {:?}",
        enter.level
    );

    // SpanExit → fixed target "span::exit" → Level::Trace. (SpanExit carries no
    // name, so the bridge targets the fixed "span::exit" — log_bridge.rs:30-31.)
    let exit = recs
        .iter()
        .find(|r| r.target == "span::exit")
        .unwrap_or_else(|| {
            panic!(
                "LogBridgeSubscriber must convert the real span_exit! emit into a log::Record \
                 targeted at the fixed \"span::exit\". Captured: {recs:?}"
            )
        });
    assert_eq!(
        exit.level,
        Level::Trace,
        "Trace::SpanExit must map to log::Level::Trace (log_bridge.rs:25-32, 113-118); got {:?}",
        exit.level
    );
}
