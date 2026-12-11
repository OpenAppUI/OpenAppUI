//! P4.7c lever (c) — **mouse_move dispatch coalescing** at the DevTools
//! ring-ingest boundary.
//!
//! # What this witness pins
//!
//! A continuous mouse sweep emits one `runtime::dispatch_event` Event per
//! `MouseMove` (the SA67 / Amendment-1 BINDING: emitted on EVERY dispatch
//! entry — see `runtime.rs` `dispatch_event_inner`). With DevTools open,
//! a hover gesture therefore floods the shared trace ring with hundreds of
//! near-identical `event_kind="mouse_move"` records, which (1) drown the
//! Event Log pane in noise and (2) evict genuinely useful records
//! (`signal::set`, `widget::paint`) out of the 10 000-slot FIFO ring.
//!
//! The production emission CANNOT change — the cross-window M5 seam
//! (`seam_xwindow_dispatcher_routes_interleaved_events.rs`) correlates the
//! dispatch stream 1:1 against the dispatched event sequence, and it reads
//! its OWN `openapp_trace::TestSubscriber`, never the DevTools ring. So the
//! coalescing lives at the ring INGEST boundary
//! (`DevToolsSubscriber::on_trace`): a `runtime::dispatch_event` mouse_move
//! whose immediately-preceding ring record is ALSO a `runtime::dispatch_event`
//! mouse_move for the SAME `window_id` folds into that tail record — bumping
//! a synthesized `coalesced` count field — instead of appending a new record.
//!
//! # Representation (synthesized `coalesced` field, not a typed struct field)
//!
//! The fold count is carried as an appended `("coalesced", U64(n))` entry on
//! the folded tail record's existing `fields` vec (added only on the FIRST
//! fold; a singleton dispatch record stays byte-identical to today). This:
//!   - rides the existing field rendering (`format_event_log_line` prints
//!     `coalesced=37` with no formatter change) and serialization
//!     (`chrome_json` / `dump` surface the burst size for free);
//!   - never enters `redact`'s path (key-name redaction targets sensitive
//!     STRING keys, not a numeric `coalesced`);
//!   - keeps the entire feature in ONE production file (`subscriber.rs`).
//!
//! # Why this is a faithful AP#15 RED witness
//!
//! Every assertion uses only PRE-EXISTING public APIs (`DevToolsSubscriber`,
//! `Subscriber::on_trace`, `records()`, `TraceRecord.fields`), so the file
//! COMPILES today. The fold arms FAIL today (today's ring keeps every
//! mouse_move as its own record → `len()` is N, not 1; no `coalesced` field
//! exists). They turn GREEN when `on_trace` folds. The two scope-guard arms
//! (singleton-not-annotated, scroll-not-folded) PASS today and must STAY
//! green — they fence the fold so it can never over-broaden.
//!
//! Drives `on_trace` directly on a locally-constructed subscriber: no global
//! subscriber install, no process-global state, fully parallel-safe.

use openapp_devtools::DevToolsSubscriber;
use openapp_trace::{FieldValue, OwnedFieldValue, Subscriber, Trace, TraceKind, TraceRecord};

/// Feed one `runtime::dispatch_event` Event into the subscriber's ring,
/// carrying the production field shape (`window_id` + `event_kind`).
fn feed_dispatch(sub: &mut DevToolsSubscriber, window_id: u64, event_kind: &'static str) {
    let fields = [
        ("window_id", FieldValue::U64(window_id)),
        ("event_kind", FieldValue::Str(event_kind)),
    ];
    sub.on_trace(Trace::Event {
        name: "runtime::dispatch_event",
        parent: None,
        fields: &fields,
        wall_time_ns: 0,
    });
}

/// Feed a `runtime::dispatch_event` carrying the FULL production field
/// shape: the two macro-injected leading fields (`file`, `line`) that
/// `openapp_trace::event!` prepends to every real record, THEN `window_id`
/// + `event_kind`. The fold predicate must key on field NAMES (never
/// positions) so the leading `file`/`line` — the `line` U64 in particular —
/// never masquerade as the window key.
fn feed_dispatch_production_shape(sub: &mut DevToolsSubscriber, window_id: u64) {
    let fields = [
        (
            "file",
            FieldValue::Str("crates/openapp-widget/src/runtime.rs"),
        ),
        ("line", FieldValue::U64(3358)),
        ("window_id", FieldValue::U64(window_id)),
        ("event_kind", FieldValue::Str("mouse_move")),
    ];
    sub.on_trace(Trace::Event {
        name: "runtime::dispatch_event",
        parent: None,
        fields: &fields,
        wall_time_ns: 0,
    });
}

/// Feed an arbitrary non-dispatch Event (used to break a fold run).
fn feed_event(sub: &mut DevToolsSubscriber, name: &'static str) {
    let fields = [("signal", FieldValue::U64(7))];
    sub.on_trace(Trace::Event {
        name,
        parent: None,
        fields: &fields,
        wall_time_ns: 0,
    });
}

/// Read the synthesized `coalesced` count off a record, if present.
fn coalesced_of(rec: &TraceRecord) -> Option<u64> {
    rec.fields
        .iter()
        .find(|(k, _)| k == "coalesced")
        .and_then(|(_, v)| match v {
            OwnedFieldValue::U64(n) => Some(*n),
            _ => None,
        })
}

/// Read the `event_kind` string off a record, if present.
fn event_kind_of(rec: &TraceRecord) -> Option<&str> {
    rec.fields
        .iter()
        .find(|(k, _)| k == "event_kind")
        .and_then(|(_, v)| match v {
            OwnedFieldValue::Str(s) => Some(s.as_str()),
            _ => None,
        })
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=ring-contents-witness; mechanism=DevToolsSubscriber::on_trace folds consecutive same-window runtime::dispatch_event mouse_move records into the ring tail via a synthesized `coalesced` count field — drives on_trace directly + reads REAL ring contents (records()/fields), NOT a getter/return-value proxy.
#[test]
fn five_consecutive_mouse_moves_fold_to_one_record() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for _ in 0..5 {
        feed_dispatch(&mut sub, 1, "mouse_move");
    }

    assert_eq!(
        sub.len(),
        1,
        "five consecutive same-window mouse_move dispatches must fold to ONE ring record"
    );
    let recs: Vec<&TraceRecord> = sub.records().collect();
    assert_eq!(recs[0].kind, TraceKind::Event);
    assert_eq!(recs[0].name, "runtime::dispatch_event");
    assert_eq!(event_kind_of(recs[0]), Some("mouse_move"));
    assert_eq!(
        coalesced_of(recs[0]),
        Some(5),
        "the folded record must report a coalesced count of 5"
    );
}

/// Scope guard (STAYS GREEN): a lone dispatch is NOT annotated — a singleton
/// record stays byte-identical to today (no spurious `coalesced` field).
#[test]
fn single_mouse_move_is_not_annotated() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    feed_dispatch(&mut sub, 1, "mouse_move");

    assert_eq!(sub.len(), 1);
    let recs: Vec<&TraceRecord> = sub.records().collect();
    assert_eq!(
        coalesced_of(recs[0]),
        None,
        "an unfolded singleton dispatch must carry NO coalesced field"
    );
}

/// A different `event_kind` between two mouse_move runs breaks the fold:
/// [mouse_move ×3][mouse_down][mouse_move ×2] → three distinct records.
#[test]
fn intervening_event_kind_breaks_the_fold_run() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for _ in 0..3 {
        feed_dispatch(&mut sub, 1, "mouse_move");
    }
    feed_dispatch(&mut sub, 1, "mouse_down");
    for _ in 0..2 {
        feed_dispatch(&mut sub, 1, "mouse_move");
    }

    assert_eq!(
        sub.len(),
        3,
        "the discrete mouse_down must split the two move runs"
    );
    let recs: Vec<&TraceRecord> = sub.records().collect();
    assert_eq!(event_kind_of(recs[0]), Some("mouse_move"));
    assert_eq!(coalesced_of(recs[0]), Some(3));
    assert_eq!(event_kind_of(recs[1]), Some("mouse_down"));
    assert_eq!(
        coalesced_of(recs[1]),
        None,
        "the discrete event is never folded"
    );
    assert_eq!(event_kind_of(recs[2]), Some("mouse_move"));
    assert_eq!(coalesced_of(recs[2]), Some(2));
}

/// Cross-window mouse_move streams never merge — folding keys on `window_id`
/// so per-window dispatch routing stays observable.
#[test]
fn mouse_moves_for_different_windows_do_not_fold_together() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for _ in 0..2 {
        feed_dispatch(&mut sub, 1, "mouse_move");
    }
    for _ in 0..2 {
        feed_dispatch(&mut sub, 2, "mouse_move");
    }

    assert_eq!(
        sub.len(),
        2,
        "window-1 and window-2 move runs stay distinct records"
    );
    let recs: Vec<&TraceRecord> = sub.records().collect();
    assert_eq!(coalesced_of(recs[0]), Some(2));
    assert_eq!(coalesced_of(recs[1]), Some(2));
}

/// An intervening non-dispatch event (`signal::set`) breaks the run:
/// [mouse_move ×2][signal::set][mouse_move ×2] → three records.
#[test]
fn intervening_non_dispatch_event_breaks_the_fold_run() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for _ in 0..2 {
        feed_dispatch(&mut sub, 1, "mouse_move");
    }
    feed_event(&mut sub, "signal::set");
    for _ in 0..2 {
        feed_dispatch(&mut sub, 1, "mouse_move");
    }

    assert_eq!(
        sub.len(),
        3,
        "the signal::set record must split the two move runs"
    );
    let recs: Vec<&TraceRecord> = sub.records().collect();
    assert_eq!(coalesced_of(recs[0]), Some(2));
    assert_eq!(recs[1].name, "signal::set");
    assert_eq!(coalesced_of(recs[1]), None);
    assert_eq!(coalesced_of(recs[2]), Some(2));
}

/// Scope guard (STAYS GREEN): only `mouse_move` folds. A continuous `scroll`
/// dispatch stream is deliberately NOT folded in this lever — each scroll
/// dispatch keeps its own record. Pins the conservative scope so an
/// over-broad implementation that folds all dispatch kinds turns this RED.
#[test]
fn scroll_dispatch_is_not_folded() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for _ in 0..3 {
        feed_dispatch(&mut sub, 1, "scroll");
    }

    assert_eq!(
        sub.len(),
        3,
        "scroll dispatch is out of scope for the mouse_move fold — each keeps its own record"
    );
    let recs: Vec<&TraceRecord> = sub.records().collect();
    for r in recs {
        assert_eq!(coalesced_of(r), None);
    }
}

/// The fold keys on field NAMES, so the macro-injected leading `file`/`line`
/// fields that every PRODUCTION `runtime::dispatch_event` carries are
/// tolerated — and the `line` U64 never masquerades as `window_id`. Feeds
/// the full production field shape; three moves still fold to one record.
#[test]
fn production_field_shape_with_leading_file_line_still_folds() {
    let mut sub = DevToolsSubscriber::with_capacity(100);
    for _ in 0..3 {
        feed_dispatch_production_shape(&mut sub, 1);
    }

    assert_eq!(
        sub.len(),
        1,
        "the macro-injected leading file/line fields must not block the fold"
    );
    let recs: Vec<&TraceRecord> = sub.records().collect();
    assert_eq!(event_kind_of(recs[0]), Some("mouse_move"));
    assert_eq!(
        coalesced_of(recs[0]),
        Some(3),
        "fold count is keyed off window_id (10) not the line number (3358)"
    );
}

/// The fold preserves useful records that a naive append-flood would evict:
/// at a FULL ring, folding into the mouse_move tail neither grows the ring
/// nor pushes the older `signal::set` out. This is the functional payoff of
/// folding at ingest rather than at render time.
#[test]
fn folding_at_a_full_ring_does_not_evict_the_useful_record() {
    let mut sub = DevToolsSubscriber::with_capacity(2);
    feed_event(&mut sub, "signal::set"); // a record we want to keep
    feed_dispatch(&mut sub, 1, "mouse_move"); // ring now full: [signal::set, mouse_move]
    for _ in 0..3 {
        feed_dispatch(&mut sub, 1, "mouse_move"); // all fold into the tail
    }

    assert_eq!(
        sub.len(),
        2,
        "the fold must not grow the ring past capacity"
    );
    let recs: Vec<&TraceRecord> = sub.records().collect();
    assert_eq!(
        recs[0].name, "signal::set",
        "the useful record survives — a naive append-flood would have evicted it"
    );
    assert_eq!(event_kind_of(recs[1]), Some("mouse_move"));
    assert_eq!(coalesced_of(recs[1]), Some(4));
}
