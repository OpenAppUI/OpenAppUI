//! A5-04 (audit 2026-09-02; OWNER RULING 2026-09-05, card Y8) — the RELEASE
//! re-entrant-notification DROP is GONE. The audit found that a listener which
//! re-entered a mutator during a notify pass mutated the model FIRST and
//! notified SECOND, and the inner notify was then DROPPED (release) / panicked
//! (debug) — leaving dependent views (ListView / SortedListModel /
//! CoalescingListModel) holding a STALE snapshot with no diagnostic.
//!
//! The owner ruling adopts the richer remediation: a re-entrant change is now
//! QUEUED and delivered after the current notify pass completes, so the view
//! never desyncs. This witness — the audit's own sibling, formerly pinning the
//! "de-silence the release drop" stop-gap — is re-pinned to the adopted rule:
//! the re-entrant change is DELIVERED (no drop), and precisely because there is
//! no drop there is NO error diagnostic to emit for legitimate, bounded
//! re-entrancy.
//!
//! ## Observable (band-aid-immune)
//!
//!   1. A spy fire-count driven through the PRODUCTION `VecModel::push` mutator:
//!      a listener that re-enters ONCE fires TWICE (outer change + queued
//!      re-entrant change). A regression that re-drops the re-entrant event
//!      would leave ONE fire.
//!   2. A real installed `log::Log` capture sink records genuine emitted
//!      `log::Record`s: NO ERROR-level record carrying the re-entrant marker is
//!      captured for this bounded, legitimate re-entrancy. The former stop-gap
//!      `log::error!` fired on every release re-entry; its absence here proves
//!      the drop it announced is gone. (The diagnostic-carrying marker now
//!      belongs solely to the hard depth-cap PANIC on unbounded recursion,
//!      exercised by `y8_reentrant_queue_and_cap`.)
//!
//! Profile-independent: identical in debug and release (the former debug-panic /
//! release-drop split is gone). The `#[cfg(not(debug_assertions))]` mod gate the
//! old drop-diagnostic witness needed is therefore removed in `main.rs`.

use openapp_model::ModelChannels;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use log::{Level, LevelFilter, Log, Metadata, Record};
use openapp_model::{ListChange, ListModel, VecModel};

// ── A real `log::Log` capture sink (the openapp-platform E3 pattern). Records
//    accumulate process-wide; the witness selects by level + a marker substring
//    unique to the production diagnostic, so cross-test accumulation (plain
//    `cargo test`) and process isolation (nextest) are both harmless. ─────────
#[derive(Clone, Debug)]
struct CapturedRecord {
    level: Level,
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
        captured().lock().unwrap().push(CapturedRecord {
            level: record.level(),
            message: record.args().to_string(),
        });
    }
    fn flush(&self) {}
}

fn install_capture() {
    // Idempotent: the FIRST installer in this process wins. No other
    // openapp-model test installs a logger (verified), so `CapturingLog` is the
    // sole sink and captures any production diagnostic.
    static INSTALL: OnceLock<()> = OnceLock::new();
    INSTALL.get_or_init(|| {
        let _ = log::set_boxed_logger(Box::new(CapturingLog));
        log::set_max_level(LevelFilter::Trace);
    });
}

/// The marker substring the former release drop-diagnostic carried (and the
/// depth-cap panic still carries). Kept deliberately narrow so no unrelated
/// record can masquerade as it.
const DROP_MARKER: &str = "re-entrant model mutation from inside a listener";

fn drop_diagnostics() -> Vec<CapturedRecord> {
    captured()
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.level == Level::Error && r.message.contains(DROP_MARKER))
        .cloned()
        .collect()
}

/// A listener that re-enters `VecModel::push` ONCE has its re-entrant change
/// DELIVERED after the outer pass (fires twice), and emits NO error diagnostic —
/// the silent-drop the audit flagged is gone, not merely de-silenced.
#[test]
fn reentrant_change_is_delivered_and_emits_no_drop_diagnostic() {
    install_capture();

    let before = drop_diagnostics().len();

    let model: Rc<VecModel<i32>> = Rc::new(VecModel::from(vec![1, 2, 3]));
    let fires = Rc::new(Cell::new(0usize));
    // Re-enter exactly ONCE (bounded, legitimate re-entrancy — not the runaway
    // that trips the hard depth cap).
    let did = Rc::new(Cell::new(false));

    let inner = Rc::clone(&model);
    let fires_in = Rc::clone(&fires);
    let did_in = Rc::clone(&did);
    let _sub = model.subscribe(move |_c: &ListChange| {
        fires_in.set(fires_in.get() + 1);
        if !did_in.replace(true) {
            // Re-enter a mutator: the inner notify QUEUES this change, delivered
            // after the outer pass — the listener is re-invoked for it.
            inner.push(0);
        }
    });

    model.push(7); // outer notify fires the listener; its re-entrant push is queued+delivered.

    // The re-entrant change is DELIVERED (queue-and-deliver), not dropped: the
    // listener fired for the outer change AND the queued re-entrant change.
    assert_eq!(
        fires.get(),
        2,
        "the re-entrant change-event must be DELIVERED after the outer pass (queue-and-deliver) — got {} fires",
        fires.get()
    );
    assert_eq!(
        model.len(),
        5,
        "both the outer and the re-entrant push landed"
    );

    // And NO error diagnostic was emitted: there is no drop to announce.
    let after = drop_diagnostics();
    assert_eq!(
        after.len(),
        before,
        "legitimate bounded re-entrancy must emit NO ERROR diagnostic: the drop the old \
         stop-gap announced is gone (the change is delivered). Captured drop diagnostics: {after:?}"
    );
}
