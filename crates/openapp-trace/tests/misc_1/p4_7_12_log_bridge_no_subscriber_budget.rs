//! P4.7.12 — AP#15 RED witness, the §15.1 no-subscriber budget arm (AC-4).
//!
//! This file holds exactly ONE test in its own integration binary so the
//! global subscriber slot starts GUARANTEED-null (a fresh process), mirroring
//! `is_active_false_on_fresh_slot.rs`. A sibling install in another binary
//! cannot pollute this slot.
//!
//! The §15.1 contract (live L5649: "the feature is on but no subscriber is
//! installed, each emit-site costs one atomic load + branch (~3ns)") requires
//! that when NO subscriber is installed, the bridge code and the `log` dep are
//! never touched on the emit path. This witness proves it behaviorally: with
//! the `log` sink installed but BEFORE any `set_subscriber`, a real `event!`
//! emit produces ZERO `log::Record`s (the emit short-circuits on
//! `is_active()`). Installing the `LogBridgeSubscriber` then makes records
//! appear — so the bridge cost (and the `log` dep) live entirely behind the
//! installed-subscriber dispatch.
//!
//! RED at HEAD for THIS card's gap: `openapp_trace::LogBridgeSubscriber` does
//! not exist and the `log` dep is not on the manifest — both are what P4.7.12
//! adds. No `open_secondary_window`; no hand-built `Trace`.

// T5 (feature-matrix airtightness): this witness asserts that installing the
// bridge makes log records APPEAR for a real `event!` emit (delivery), so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
use std::sync::{Mutex, OnceLock};

use log::{Log, Metadata, Record};

use openapp_trace::{event, is_active, set_subscriber, LogBridgeSubscriber};

struct CapturingLog;

static CAPTURED: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn captured() -> &'static Mutex<Vec<String>> {
    CAPTURED.get_or_init(|| Mutex::new(Vec::new()))
}

impl Log for CapturingLog {
    fn enabled(&self, _m: &Metadata) -> bool {
        true
    }
    fn log(&self, record: &Record) {
        // Capture only the target that this test emits, so any incidental
        // framework logging cannot contaminate the count.
        if record.target() == "budget::probe" {
            captured()
                .lock()
                .expect("lock")
                .push(record.target().to_string());
        }
    }
    fn flush(&self) {}
}

#[test]
fn no_subscriber_produces_no_log_record_then_install_does() {
    let _ = log::set_boxed_logger(Box::new(CapturingLog));
    log::set_max_level(log::LevelFilter::Trace);

    // --- No-subscriber arm: fresh null slot. ---
    assert!(
        !is_active(),
        "fresh process slot must report is_active()==false before any install (§15.2 polarity); \
         the no-subscriber emit budget arm depends on this"
    );

    // A REAL emit through the production macro. With no subscriber installed it
    // short-circuits on is_active(), so the bridge never runs and `log` is
    // never called — zero records.
    event!("budget::probe", "phase" => "before_install");
    assert_eq!(
        captured().lock().expect("lock").len(),
        0,
        "with NO subscriber installed, a real emit must produce ZERO log::Records — the \
         LogBridgeSubscriber code and the `log` dep must live entirely behind the \
         installed-subscriber dispatch (§15.1 ~3ns budget, L5649)"
    );

    // --- Install arm: the bridge now IS the subscriber; records appear. ---
    let _prior = set_subscriber(Box::new(LogBridgeSubscriber::new()));
    assert!(
        is_active(),
        "installing LogBridgeSubscriber must flip is_active() true (§15.2 polarity)"
    );

    event!("budget::probe", "phase" => "after_install");
    assert!(
        !captured().lock().expect("lock").is_empty(),
        "after installing LogBridgeSubscriber, a real emit MUST reach the `log` facade — proving \
         the bridge converts the live trace stream into log::Records only once installed \
         (ARCH §15.4 L6045)"
    );
}
