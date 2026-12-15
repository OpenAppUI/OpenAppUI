//! P4.7.12 — AP#15 RED witness: `LogBridgeSubscriber` (§15.4 built-in subscriber).
//!
//! ## What this card delivers (and what this witness pins)
//!
//! `docs/ARCHITECTURE.md` §15.4 (live L6045) commits **`LogBridgeSubscriber`**
//! as one of the three built-in subscribers that ship in v0.1: "converts each
//! `Trace` to a `log::Record!` so users who already wired the `log` crate get
//! textual structured output for free." `docs/CRATES.md` Crate 0b (L167 / L178)
//! makes the module + re-export the canonical surface, and §15.9 (live L6204)
//! fixes the ~100ns/event cost as a subscriber-installed-only cost.
//!
//! At HEAD this surface is entirely absent: no `src/log_bridge.rs`, no
//! `LogBridgeSubscriber` type, no `pub use log_bridge::LogBridgeSubscriber`
//! re-export (`lib.rs:38-42` only *mentions* the symbol in a "deferred"
//! doc-comment). The three source-presence guards (`C60`,
//! `log_bridge_module_exists_per_crates_layout`,
//! `trace_ships_log_bridge_subscriber_symbol`) are the conformance FLOOR.
//!
//! ## Why this is a PIXEL-WITNESS (not span-fired)
//!
//! P4.7.12 is a Layer-0 producer-side card. `openapp-trace` has **no pane and
//! no painted pixel**, and — being Layer-0 — it cannot depend on
//! `openapp-devtools` where `HeadlessHarness` lives (that dependency edge runs
//! the other way). The user-observable RENDERED FACT for a producer-side
//! subscriber is the `log::Record` it emits onto the `log` facade. So the
//! production-shape drive here is the **real emit macros** (`event!`,
//! `span_enter!`, `span_exit!` — the exact path every upstream crate uses),
//! and the rendered fact asserted is the **content of the resulting
//! `log::Record`** captured by a real `log::Log` sink. This is a behavioral
//! OUTPUT witness, NOT a mechanism ("a span fired" / "the signal flipped")
//! witness — it asserts what the user sees in their `log` output, and it
//! cannot pass while the bridge is broken. No hand-constructed `Trace` value is
//! routed; no `open_secondary_window` is used.
//!
//! ## RED at HEAD for THIS card's spec-gap
//!
//! `openapp_trace::LogBridgeSubscriber` does not resolve at HEAD (the type does
//! not exist) and the `log` dependency is not yet on the `openapp-trace`
//! manifest — both are exactly what P4.7.12 adds. The witness therefore fails
//! to compile against the missing symbol/dep at HEAD, and goes GREEN only when
//! the bridge lands AND round-trips the trace into a real `log::Record`. (A
//! test that can pass while the bridge is broken would be INVALID; this one
//! cannot.)

// T5 (feature-matrix airtightness): this witness asserts the bridge converts a
// real `event!` emit into a `log::Record` (delivery), so it requires the emit
// macros to expand to real work — gated on `instrumentation`.
use std::sync::Mutex;
use std::sync::OnceLock;

use log::{Level, LevelFilter, Log, Metadata, Record};

use openapp_trace::{
    event, set_subscriber, span_enter, span_exit, LogBridgeSubscriber, Subscriber,
};

// ─── Singleton-worker harness (THREAD-PIN HAZARD) ───────────────────────────
//
// `subscriber.rs::assert_main_thread()` pins the FIRST thread to touch the
// global subscriber slot in a process-global `OnceLock<ThreadId>` and
// `assert_eq!`s (unconditional — debug AND release) that every later
// `set_subscriber`/`dispatch` runs on that SAME thread. cargo's libtest runs
// each `#[test]` fn on its OWN spawned worker thread — even under
// `--test-threads=1` — so this binary's TWO slot-touching tests
// (`real_emit_through_bridge_produces_log_record_with_target_and_fields` and
// `real_span_enter_exit_through_bridge_produces_log_records`, both of which call
// `set_subscriber`) would trip that assert on the second test's thread under
// plain `cargo test`. We therefore route ALL slot-touching work through one
// persistent worker via `on_main(..)`, copying the sanctioned pattern from
// `tests/p4_26g_set_subscriber_semantics.rs`. (`nextest` masks this with
// process-per-test isolation, but the standard is GREEN under BOTH.) The two
// tests that do NOT touch the slot — `log_dep_confined_to_log_bridge_module`
// (a source grep) and `log_bridge_is_object_safe_and_send` (a type check) —
// stay off the worker; they cannot trip the pin. DO NOT add a third
// slot-touching test outside `on_main`, or the pin re-RED's the binary.

use openapp_test_worker::on_main;

/// One captured `log::Record`, flattened to owned data so the witness can
/// assert on it after the borrow ends.
#[derive(Clone, Debug)]
struct CapturedRecord {
    // Captured from `record.level()` for completeness + the `Debug` repr;
    // the current witnesses assert on `target`/`message` only, so the field
    // is not read directly (rustc dead_code under -D warnings).
    #[allow(dead_code)]
    level: Level,
    target: String,
    message: String,
}

/// Process-global `log::Log` sink. The `log` crate permits exactly one
/// `set_boxed_logger` call per process; this witness binary installs this one
/// sink and reads everything back through it. Records accumulate across the
/// (few) tests in this binary — assertions select by `target`, so cross-test
/// accumulation is harmless.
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

/// Install the process-global capturing sink once. Tolerates a prior install
/// (defensive — no other test in this binary installs a logger).
fn install_capture_sink_once() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        // If some other component already set a logger, that is fine for the
        // purposes of this witness as long as OURS is the one capturing; the
        // binary is isolated, so this is the only installer.
        let _ = log::set_boxed_logger(Box::new(CapturingLog));
        log::set_max_level(LevelFilter::Trace);
    });
}

fn snapshot() -> Vec<CapturedRecord> {
    captured().lock().expect("capture lock").clone()
}

/// AC-2 + AC-3 (the binding witness). Drive a REAL producer emit through the
/// production `event!` macro with a `LogBridgeSubscriber` installed, and assert
/// the rendered `log::Record`: its target is the emitted trace `name`, and its
/// message carries the emitted `Str` field and numeric field as `key=value`.
///
/// This is the producer -> LogBridge -> `log` facade chain, end to end. It is
/// NOT a hand-synthesized `Trace`, and NOT "the symbol exists".
#[test]
fn real_emit_through_bridge_produces_log_record_with_target_and_fields() {
    // Route the slot-touching work (`set_subscriber` + emit) through the
    // singleton worker thread so `assert_main_thread()` sees the same
    // `ThreadId` across all slot access in this binary (see the thread-pin
    // hazard note at the top of this file). `install_capture_sink_once`
    // and the `set_subscriber` + emit below run on that one worker, exactly
    // as a user would install the bridge (ARCH §15.2 single-threaded slot).
    on_main(|| {
        install_capture_sink_once();
        // Install the bridge as THE subscriber via the public install path
        // (`set_subscriber`).
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));

        // REAL producer emit through the production emit macro — the same path
        // upstream crates use. NOT `Trace::Event { .. }` built by hand.
        event!("signal::set", "label" => "count", "new" => 7_u64);
    });

    // `snapshot()` reads the process-global capture sink, so the assertions
    // can run on this test thread after the worker job completes.
    let recs = snapshot();
    let rec = recs
        .iter()
        .find(|r| r.target == "signal::set")
        .unwrap_or_else(|| {
            panic!(
                "LogBridgeSubscriber must convert the real `event!(\"signal::set\", ..)` emit into \
                 a log::Record whose target == the trace name \"signal::set\" (ARCH §15.4 L6045). \
                 Captured records: {recs:?}"
            )
        });

    // The `Str` field round-trips verbatim into the rendered message.
    assert!(
        rec.message.contains("label=count"),
        "the emitted Str field (label => \"count\") must round-trip into the log::Record message \
         as `label=count` (§15.4 structured-output contract); got message {:?}",
        rec.message
    );
    // The numeric (`U64`) field round-trips as its number.
    assert!(
        rec.message.contains("new=7"),
        "the emitted U64 field (new => 7) must round-trip into the log::Record message as `new=7`; \
         got message {:?}",
        rec.message
    );
}

/// AC-2 (span variant of the binding witness). A real `span_enter!` /
/// `span_exit!` pair, with the bridge installed, also lands on the `log`
/// facade with the span name as the target — proving the bridge handles the
/// span variants of `Trace`, not just `Event`.
#[test]
fn real_span_enter_exit_through_bridge_produces_log_records() {
    // Slot-touching work runs on the singleton worker thread (see the
    // thread-pin hazard note at the top of this file) so this test's
    // `set_subscriber` runs on the same `ThreadId` as the sibling test's.
    on_main(|| {
        install_capture_sink_once();
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));

        let id = span_enter!("frame::p4712", "frame_no" => 42_u64);
        span_exit!(id);
    });

    let recs = snapshot();
    assert!(
        recs.iter().any(|r| r.target == "frame::p4712"),
        "LogBridgeSubscriber must convert the real `span_enter!(\"frame::p4712\", ..)` emit into a \
         log::Record targeted at the span name (ARCH §15.4). Captured records: {recs:?}"
    );
    // The user field on the span round-trips into the rendered message.
    assert!(
        recs.iter()
            .any(|r| r.target == "frame::p4712" && r.message.contains("frame_no=42")),
        "the span's `frame_no => 42` field must round-trip into the log::Record message as \
         `frame_no=42`. Captured records: {recs:?}"
    );
}

/// AC-5 (cross-crate hygiene, U6). The `log` dependency must live entirely
/// behind the installed-subscriber dispatch: it is referenced ONLY from
/// `src/log_bridge.rs`, never from the hot-path modules
/// (`subscriber.rs` / `macros.rs` / `span.rs` / `clock.rs`). This defends the
/// §15.1 ~3ns no-subscriber emit budget against future drift (the `log` dep
/// must not leak onto the emit path).
#[test]
fn log_dep_confined_to_log_bridge_module() {
    use std::path::Path;

    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for hot in ["subscriber.rs", "macros.rs", "span.rs", "clock.rs"] {
        let text = std::fs::read_to_string(src.join(hot))
            .unwrap_or_else(|e| panic!("reading src/{hot}: {e}"));
        assert!(
            !text.contains("use log") && !text.contains("log::"),
            "the `log` dependency must be confined to src/log_bridge.rs (U6): hot-path module \
             src/{hot} must not reference `log` — found a `use log`/`log::` reference, which would \
             risk pulling `log` onto the ~3ns no-subscriber emit path (§15.1 L5649)"
        );
    }

    // And the bridge module itself MUST exist and reference `log` — proving the
    // dep landed where the card places it (not merely that it is absent
    // everywhere).
    let bridge = std::fs::read_to_string(src.join("log_bridge.rs"))
        .expect("src/log_bridge.rs must exist (CRATES.md L167 module layout)");
    assert!(
        bridge.contains("log::") || bridge.contains("use log"),
        "src/log_bridge.rs must reference the `log` crate (it converts Trace -> log::Record, \
         ARCH §15.4 L6045)"
    );
}

/// Object-safety + `Send` pin for the bridge, mirroring the `subscriber.rs`
/// object-safety doctest. `LogBridgeSubscriber` must be installable via the
/// `Box<dyn Subscriber + Send>` slot (the only install path).
#[test]
fn log_bridge_is_object_safe_and_send() {
    install_capture_sink_once();
    let _b: Box<dyn Subscriber + Send> = Box::new(LogBridgeSubscriber::new());
}
