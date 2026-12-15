//! **trace-airtight T11 — `LogBridgeSubscriber` renders the I64/F64/Bool field
//! variants END-TO-END through the real emit→bridge→`log` chain.**
//!
//! ## What this pins
//!
//! `LogBridgeSubscriber::render_fields` (`src/log_bridge.rs:80-91`) has one arm
//! per `FieldValue` variant. The pre-existing producer witness
//! (`p4_7_12_log_bridge_real_producer.rs`) only ever drives the `U64` and `Str`
//! arms (`new => 7_u64`, `label => "count"`), so the `I64`, `F64`, and `Bool`
//! arms were never exercised through an INSTALLED bridge + a real `log::Record`.
//! A stub that mis-formatted a negative `I64` (e.g. dropped the sign) or
//! truncated an `F64` would pass the whole suite today. This witness closes the
//! round-5 certification deduction by emitting — through the production `event!`
//! / `span_enter!` macros, with a real `LogBridgeSubscriber` installed — a
//! negative `I64`, an `F64` exact in binary floating point, and BOTH `Bool`
//! values, then asserting each rendered `log::Record` message CONTAINS the
//! value's textual form and its field key.
//!
//! ## is_red
//!
//! is_red = false at HEAD: the bridge ships and renders all variants correctly,
//! so this is a coverage-completing GREEN guard for the already-landed
//! `LogBridgeSubscriber` (P4.7.12). It fails only if a future edit breaks the
//! I64/F64/Bool rendering for a real installed bridge — e.g. a sign-loss or
//! float-truncation stub that the U64/Str-only producer witness would miss.
//!
//! ## Observable (band-aid-immune)
//!
//! The OBSERVABLE is the message of the `log::Record` captured by a real
//! `log::Log` sink, produced by routing a REAL `event!` / `span_enter!` emit
//! through an INSTALLED `LogBridgeSubscriber` via the public `set_subscriber`
//! path — exactly the producer→bridge→`log` facade chain a user wires. No
//! hand-built `Trace` is routed; no `render_fields` is called directly. The
//! assertions are CONTAINS-checks on the value's textual form ("-42", "2.5",
//! "true", "false") AND the field key ("temp=", "ratio=", "ready=", "done=").
//!
//! Deliberately NOT pinned: the surrounding format/layout (whitespace, the
//! `key=value` separator policy, field ordering, the file/line synthetic
//! fields). `src/log_bridge.rs` documents that mapping as an UNCONSTRAINED
//! default ("a documented default and is NOT a spec surface other cards depend
//! on"), so an exact-format assertion would over-pin implementation. The
//! contract this witness defends is solely: each value's textual form and its
//! key survive the round-trip into the rendered message — sign included, float
//! value intact, both booleans distinguishable.
//!
//! ## Anchors
//!
//! - Production: `crates/openapp-trace/src/log_bridge.rs` — `render_fields`
//!   I64/F64/Bool arms (L80-91) + the `SpanEnter` / `Event` render paths.
//! - Sibling witness: `tests/p4_7_12_log_bridge_real_producer.rs` (U64/Str/Debug
//!   coverage; the `install_capture_sink_once` + singleton-worker patterns are
//!   copied from there).
//! - Spec: `docs/ARCHITECTURE.md` §15.4 (LogBridgeSubscriber: Trace→log::Record).
//!
//! ## Hygiene: DO NOT #[ignore], DO NOT weaken
//!
//! DO NOT `#[ignore]`. DO NOT replace the real `event!`/`span_enter!` emits with
//! a hand-built `Trace` or a direct `render_fields` call, and DO NOT relax the
//! CONTAINS-checks — the end-to-end emit→bridge→`log` round-trip of the value's
//! textual form IS the contract this witness pins.

// T5 (feature-matrix airtightness): this witness asserts the bridge converts a
// real `event!` emit into a `log::Record` (delivery), so it requires the emit
// macros to expand to real work — gated on `instrumentation`. It does NOT need
// the `testing` feature (it observes `log::Record`s, not a `TestSubscriber`).
#![deny(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use log::{Level, LevelFilter, Log, Metadata, Record};

use openapp_trace::{event, set_subscriber, span_enter, span_exit, LogBridgeSubscriber};

// ─── Singleton-worker harness (THREAD-PIN HAZARD) ───────────────────────────
//
// `subscriber.rs::assert_main_thread()` pins the FIRST thread to touch the
// global subscriber slot in a process-global `OnceLock<ThreadId>` and
// `assert_eq!`s (unconditional — debug AND release) that every later
// `set_subscriber`/`dispatch` runs on that SAME thread. cargo's libtest runs
// each `#[test]` fn on its OWN spawned worker thread, so a binary with 2+
// slot-touching tests would trip that assert on the second test's thread under
// plain `cargo test`. This binary has a SINGLE slot-touching test, but it still
// routes all slot work through one persistent worker via `on_main(..)` — copying
// the sanctioned pattern from `tests/p4_26g_set_subscriber_semantics.rs` — so the
// standard stays robust against a future second `#[test]` being added here.
// (`nextest` masks the pin with process-per-test isolation, but the standard is
// GREEN under BOTH.) DO NOT add a slot-touching test outside `on_main`.

use openapp_test_worker::on_main;

/// One captured `log::Record`, flattened to owned data so the witness can
/// assert on it after the borrow ends.
#[derive(Clone, Debug)]
struct CapturedRecord {
    // Captured for completeness + the `Debug` repr; the assertions select by
    // `target` and check `message`, so `level` is not read directly.
    #[allow(dead_code)]
    level: Level,
    target: String,
    message: String,
}

/// Process-global `log::Log` sink. The `log` crate permits exactly one
/// `set_boxed_logger` call per process; this witness binary installs this ONE
/// sink (LOG-SINK HAZARD: a binary may install one capture sink) and reads
/// everything back through it. Records accumulate across the (few) tests in
/// this binary — assertions select by `target`, so cross-test accumulation is
/// harmless.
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
                // Render the `fmt::Arguments` message exactly as the user would
                // see it in their `log` output — this is the "rendered fact".
                message: format!("{}", record.args()),
            });
    }

    fn flush(&self) {}
}

/// Install the process-global capturing sink once (own sink — LOG-SINK HAZARD).
fn install_capture_sink_once() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        // This binary is isolated, so this is the only installer; tolerate a
        // prior install defensively.
        let _ = log::set_boxed_logger(Box::new(CapturingLog));
        log::set_max_level(LevelFilter::Trace);
    });
}

fn snapshot() -> Vec<CapturedRecord> {
    captured().lock().expect("capture lock").clone()
}

/// Drive REAL producer emits — a negative `I64`, an exact-binary `F64`, and
/// BOTH `Bool` values, plus a `span_enter!` carrying an `I64` — through an
/// INSTALLED `LogBridgeSubscriber`, and assert each captured `log::Record`
/// message CONTAINS the value's textual form AND the field key. Exercises the
/// `render_fields` I64/F64/Bool arms (log_bridge.rs:80-91) end-to-end, which the
/// U64/Str-only producer witness never reaches.
#[test]
fn real_emits_render_i64_f64_bool_through_installed_bridge() {
    // Route all slot-touching work (set_subscriber + emits) through the
    // singleton worker so `assert_main_thread()` sees one `ThreadId`.
    on_main(|| {
        install_capture_sink_once();
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));

        // I64 with a NEGATIVE value — sign loss is the classic stub failure.
        // `From<i64>` routes this to `FieldValue::I64(-42)` → render_fields I64
        // arm.
        event!("t11::i64", "temp" => -42_i64);
        // F64 exact in binary floating point (2.5 = 5/2 has an exact IEEE-754
        // repr, so the rendered text is "2.5" with no rounding ambiguity).
        event!("t11::f64", "ratio" => 2.5_f64);
        // BOTH bool values, so a stub that hardcoded one is caught.
        event!("t11::bool_true", "ready" => true);
        event!("t11::bool_false", "done" => false);

        // Cover the SpanEnter render path with an I64 field too (render_fields is
        // shared, but the `Trace::SpanEnter` arm in `on_trace` is a distinct code
        // path from `Trace::Event`).
        let id = span_enter!("t11::span_i64", "delta" => -7_i64);
        span_exit!(id);
    });

    let recs = snapshot();

    // ── I64 (negative): "temp=-42" must round-trip with the sign intact.
    let i64_rec = recs
        .iter()
        .find(|r| r.target == "t11::i64")
        .unwrap_or_else(|| panic!("no log::Record targeted at \"t11::i64\". Captured: {recs:?}"));
    assert!(
        i64_rec.message.contains("temp=") && i64_rec.message.contains("-42"),
        "the negative I64 field (temp => -42) must round-trip into the log::Record message with its \
         key AND its signed textual form `-42` (render_fields I64 arm, log_bridge.rs:80) — sign \
         loss is the classic stub failure; got message {:?}",
        i64_rec.message
    );

    // ── F64: "ratio=2.5" must round-trip with the float value intact.
    let f64_rec = recs
        .iter()
        .find(|r| r.target == "t11::f64")
        .unwrap_or_else(|| panic!("no log::Record targeted at \"t11::f64\". Captured: {recs:?}"));
    assert!(
        f64_rec.message.contains("ratio=") && f64_rec.message.contains("2.5"),
        "the F64 field (ratio => 2.5) must round-trip into the log::Record message with its key AND \
         its textual value `2.5` (render_fields F64 arm, log_bridge.rs:86) — truncation/rounding is \
         the classic float-stub failure; got message {:?}",
        f64_rec.message
    );

    // ── Bool(true): "ready=true".
    let bool_true_rec = recs
        .iter()
        .find(|r| r.target == "t11::bool_true")
        .unwrap_or_else(|| {
            panic!("no log::Record targeted at \"t11::bool_true\". Captured: {recs:?}")
        });
    assert!(
        bool_true_rec.message.contains("ready=") && bool_true_rec.message.contains("true"),
        "the Bool(true) field (ready => true) must round-trip into the log::Record message with its \
         key AND `true` (render_fields Bool arm, log_bridge.rs:89); got message {:?}",
        bool_true_rec.message
    );

    // ── Bool(false): "done=false" — distinct from the true case, so a stub that
    //    hardcoded one boolean is caught.
    let bool_false_rec = recs
        .iter()
        .find(|r| r.target == "t11::bool_false")
        .unwrap_or_else(|| {
            panic!("no log::Record targeted at \"t11::bool_false\". Captured: {recs:?}")
        });
    assert!(
        bool_false_rec.message.contains("done=") && bool_false_rec.message.contains("false"),
        "the Bool(false) field (done => false) must round-trip into the log::Record message with \
         its key AND `false` (render_fields Bool arm, log_bridge.rs:89); got message {:?}",
        bool_false_rec.message
    );

    // ── SpanEnter render path: the I64 span field round-trips too.
    let span_rec = recs
        .iter()
        .find(|r| r.target == "t11::span_i64")
        .unwrap_or_else(|| {
            panic!("no log::Record targeted at \"t11::span_i64\". Captured: {recs:?}")
        });
    assert!(
        span_rec.message.contains("delta=") && span_rec.message.contains("-7"),
        "the span_enter! I64 field (delta => -7) must round-trip into the log::Record message via \
         the Trace::SpanEnter render path (log_bridge.rs:109-112) with its key AND signed form \
         `-7`; got message {:?}",
        span_rec.message
    );
}
