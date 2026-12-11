//! **trace-airtight AL1 — `LogBridgeSubscriber::default()` behavioral parity
//! with `new()` (+ its derives), and the `FieldValue` `Debug`-impl wrapper-render
//! arms.**
//!
//! ## What this pins
//!
//! Two low-but-real coverage stragglers the audit named:
//!
//!   1. **`LogBridgeSubscriber::default()` == `new()`** (gap 5;
//!      `log_bridge.rs:51` `#[derive(Debug, Default, Clone, Copy)]`). `new()`
//!      is exercised everywhere; `default()`, the `Debug` render, and
//!      `Clone`/`Copy` of the bridge had no assertion. This pins them by GENUINE
//!      behavior — mirroring the `t9` `default_constructed_*` guard witness:
//!      a `LogBridgeSubscriber::default()` installed as THE subscriber bridges a
//!      real `event!` onto the `log` facade IDENTICALLY to a `new()`-built one
//!      (a `Default` that returned some inert/no-bridge value would deliver
//!      nothing). The `Debug` render and a `Clone`/`Copy` round-trip are pinned
//!      structurally (the type is a zero-field unit struct, so the strongest
//!      available pins are: `default()` functions as a bridge, `{:?}` renders the
//!      type name, and a `Copy` of the value is independently installable).
//!
//!   2. **`FieldValue`'s own `fmt::Debug` wrapper-render arms** (gap 6;
//!      `field.rs:33-44`). The `I64`/`U64`/`F64`/`Bool`/`Str`/`Debug` arms of
//!      `impl fmt::Debug for FieldValue` render `Variant(inner)` (e.g.
//!      `I64(7)`, `Str("hi")`, `Debug(<inner-debug>)`). These are used only in
//!      panic/assert messages elsewhere, so they were unasserted. This pins each
//!      wrapper-render arm directly: `format!("{:?}", fv)` carries the variant
//!      name AND the inner value's rendering — a refactor that dropped a variant
//!      name, mis-routed an arm, or printed the bare inner value would RED.
//!
//! ## is_red + why
//!
//! is_red = **false** (characterization). Both contracts hold at HEAD; this
//! turns un-asserted derives + an un-asserted `Debug` impl into band-aid-immune
//! witnesses.
//!
//! AP#18 revert-replay:
//!   - make `LogBridgeSubscriber`'s `Default` a hand-written no-op that does NOT
//!     route through the real bridge path → impossible while it is a derive over
//!     a unit struct, but a future hand-rolled `impl Default` that returned a
//!     differently-behaving value would RED the delivery arm;
//!   - change a `FieldValue` `Debug` arm to drop its variant name (e.g.
//!     `write!(f, "{v}")` for `I64`) → the `contains("I64(")` assertion REDs;
//!     mis-route `Str` through `{v}` (no quotes) → the `Str("hi")` assertion REDs.
//!
//! ## Observable (band-aid-immune)
//!
//!   - parity: the REAL `log::Record` a `default()`-installed bridge emits onto
//!     a process-global `log::Log` sink — the exact downstream fact a user sees,
//!     not a return code;
//!   - FieldValue Debug: the REAL `format!("{:?}", fv)` output of the enum's own
//!     `Debug` impl — the genuine rendered string, asserted to carry the variant
//!     name + inner value.
//!
//! ## Anchors
//!
//! - `LogBridgeSubscriber` derives: `crates/openapp-trace/src/log_bridge.rs:51`.
//! - `LogBridgeSubscriber::new`: `crates/openapp-trace/src/log_bridge.rs:59-65`.
//! - `FieldValue` `Debug` impl: `crates/openapp-trace/src/field.rs:33-44`.
//! - Sibling (guard `Default` parity-by-behavior):
//!   `crates/openapp-trace/tests/t9_guard_panic_safety_and_is_active_thread_freedom.rs`
//!   (`default_constructed_guard_suppresses_one_level_like_new`).
//!
//! ## Thread-pin note (THREAD-PIN HAZARD)
//!
//! The ONE slot-touching `#[test]` (`default_bridge_delivers_like_new`) routes
//! its install+emit through the singleton worker via `on_main(..)` (the
//! sanctioned pattern from `tests/p4_7_12_log_bridge_real_producer.rs`). The
//! `FieldValue` `Debug` tests touch no slot and need no harness. This binary
//! owns its OWN process-global `log` sink.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` these tests. DO NOT weaken the delivery / variant-name
//! assertions.

#![deny(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use log::{Level, LevelFilter, Log, Metadata, Record};

use openapp_trace::{event, set_subscriber, FieldValue, LogBridgeSubscriber};

// ─── Singleton-worker harness (THREAD-PIN HAZARD) ───────────────────────────

use openapp_test_worker::on_main;

// ─── Process-global capturing log sink ──────────────────────────────────────

#[derive(Clone, Debug)]
struct CapturedRecord {
    #[allow(dead_code)]
    level: Level,
    target: String,
    #[allow(dead_code)]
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

// ─── Gap 5: LogBridgeSubscriber::default() behavioral parity + derives ───────

/// A `LogBridgeSubscriber::default()` (NOT `new()`) installed as the subscriber
/// must bridge a real `event!` onto the `log` facade — identical behavior to a
/// `new()`-built bridge. Also exercises the `Debug`/`Clone`/`Copy` derives.
#[test]
fn default_bridge_delivers_like_new() {
    // Structural derive pins (no slot): Debug render carries the type name; a
    // Copy of the value is an independent, usable value. These hold for the
    // zero-field unit struct and would break if the derives were dropped.
    let from_default = LogBridgeSubscriber::default();
    let from_new = LogBridgeSubscriber::new();
    let dbg_default = format!("{from_default:?}");
    let dbg_new = format!("{from_new:?}");
    assert!(
        dbg_default.contains("LogBridgeSubscriber"),
        "the derived Debug must render the type name; got {dbg_default:?}"
    );
    assert_eq!(
        dbg_default, dbg_new,
        "Default and new() must render identically under the derived Debug (both are the same \
         zero-field bridge); default={dbg_default:?} new={dbg_new:?}"
    );
    // Copy: the value copies bit-for-bit; the copy is independently usable.
    let copied = from_default;
    let _also = from_default; // still usable after the copy — proves Copy, not move.
    assert_eq!(
        format!("{copied:?}"),
        dbg_default,
        "a Copy of the bridge must render identically (Copy derive)"
    );

    // BEHAVIORAL parity: install the DEFAULT-constructed bridge and assert a real
    // emit lands on the `log` facade. A `Default` that yielded an inert/no-bridge
    // value would deliver NOTHING here.
    on_main(|| {
        install_capture_sink_once();
        let _prior = set_subscriber(Box::new(LogBridgeSubscriber::default()));
        event!("al1::default_bridge", "k" => 99_u64);
    });

    let recs = snapshot();
    let rec = recs
        .iter()
        .find(|r| r.target == "al1::default_bridge")
        .unwrap_or_else(|| {
            panic!(
                "a LogBridgeSubscriber::default()-installed bridge must convert a real event! emit \
                 into a log::Record (Default == new behaviorally). Captured: {recs:?}"
            )
        });
    assert_eq!(
        rec.level,
        Level::Debug,
        "the default-bridge event must map to Level::Debug exactly like the new()-bridge \
         (log_bridge.rs level mapping); got {:?}",
        rec.level
    );
    assert!(
        rec.message.contains("k=99"),
        "the default-bridge must render the field identically to new() (`k=99`); got message {:?}",
        rec.message
    );
}

// ─── Gap 6: FieldValue's own fmt::Debug wrapper-render arms ──────────────────

/// Each `FieldValue` `Debug` arm renders `Variant(inner)` with the variant name
/// AND the inner value (`field.rs:33-44`). These arms surface only in
/// panic/assert messages elsewhere, so they are pinned directly here.
#[test]
fn fieldvalue_debug_wrapper_arms_render_variant_name_and_inner() {
    // I64
    let fv = FieldValue::I64(-7);
    assert_eq!(
        format!("{fv:?}"),
        "I64(-7)",
        "FieldValue::I64 Debug must render `I64(<v>)` (field.rs:36)"
    );
    // U64
    let fv = FieldValue::U64(8);
    assert_eq!(
        format!("{fv:?}"),
        "U64(8)",
        "FieldValue::U64 Debug must render `U64(<v>)` (field.rs:37)"
    );
    // F64
    let fv = FieldValue::F64(1.5);
    assert_eq!(
        format!("{fv:?}"),
        "F64(1.5)",
        "FieldValue::F64 Debug must render `F64(<v>)` (field.rs:38)"
    );
    // Bool
    let fv = FieldValue::Bool(true);
    assert_eq!(
        format!("{fv:?}"),
        "Bool(true)",
        "FieldValue::Bool Debug must render `Bool(<v>)` (field.rs:39)"
    );
    // Str — note the `{v:?}` quoting: `Str("hi")`, NOT `Str(hi)`.
    let fv = FieldValue::Str("hi");
    assert_eq!(
        format!("{fv:?}"),
        "Str(\"hi\")",
        "FieldValue::Str Debug must render the QUOTED inner string `Str(\"hi\")` (field.rs:40, \
         the `{{v:?}}` arm) — a bare `Str(hi)` would mean the inner-Debug quoting was dropped"
    );
}

/// The `Debug` wrapper arm — `FieldValue::Debug(inner)` renders
/// `Debug(<inner-debug>)` (the wrapper, NOT the bare inner). This is the
/// `field.rs:41` arm, distinct from the bridge's `render_fields` Debug arm
/// (which strips the wrapper and renders only the inner via `{v:?}`).
#[test]
fn fieldvalue_debug_variant_wraps_inner_debug() {
    use std::fmt;

    #[derive(Debug)]
    #[allow(dead_code)] // `n` is read only via the derived Debug render asserted below
    struct Inner {
        n: u32,
    }
    let inner = Inner { n: 5 };
    let d: &dyn fmt::Debug = &inner;
    let fv = FieldValue::Debug(d);

    let rendered = format!("{fv:?}");
    assert_eq!(
        rendered, "Debug(Inner { n: 5 })",
        "FieldValue::Debug Debug must WRAP the inner value's render as `Debug(<inner>)` \
         (field.rs:41 — the `Debug({{v:?}})` wrapper); got {rendered:?}"
    );
    assert!(
        rendered.starts_with("Debug(") && rendered.contains("Inner { n: 5 }"),
        "the wrapper render must carry both the `Debug(` variant tag and the inner Debug form; \
         got {rendered:?}"
    );
}
