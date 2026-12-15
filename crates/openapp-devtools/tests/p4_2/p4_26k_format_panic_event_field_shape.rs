//! P4.26k Sub-deliverable E — `signal::effect_panic` event field
//! shape format-stability witnesses.
//!
//! P4.16's E3-fix introduced the (then `widget::on_click_panic`, now
//! `signal::effect_panic` — emitted by `Runtime::flush_for_guarded`, the
//! widget runtime's effect-panic recovery boundary) structured
//! trace event emitted from `crates/openapp-widgets/src/button.rs:830-834`
//! when a Button's `on_click` closure panics. Downstream tools rely
//! on a stable field shape:
//!
//! - `panic_msg` (Str) — the downcast panic payload message.
//! - `origin` (Str) — `"event"` / `"effect"` / `"derived"` / `"unknown"`.
//! - `computation_id` (U64) — the unwinding computation (`effect::run`'s
//!   `effect_id`), `0` when unknown.
//! - `event_id` (U64) — the delivering `Event::id().as_u64()` when
//!   `origin == "event"`, else `0`. (The pre-sweep `widget_kind` Str is
//!   GONE: the runtime's flush boundary does not know the widget; the event
//!   id is the join key.)
//!
//! # Honesty deviation from card spec
//!
//! The card P4.26k Sub-deliverable E spec hedged the fields as
//! `panic_message` (String) + `widget_id` (U64). The maker
//! investigated the actual production seam — `button.rs:830-834` —
//! and the emitted fields are `panic_msg` (Str) + `origin` (Str) + ids
//! (Str). Per card P4.26k honesty requirement (top-of-card § "What
//! NOT to do" + DEVIATION clause) we pin the **actual** production
//! field shape rather than adding `panic_message` / `widget_id`
//! aliases. The shape was already implicitly contracted by
//! `tests/p4_26h_fault_inspected_app_panic.rs:326-369` (P4.26h Sub-A)
//! — this card formally pins it as the v0.1 stable shape.
//!
//! # Singleton-worker pattern
//!
//! Both tests share a single worker thread so the global
//! `openapp_trace` subscriber slot can be installed once and survive
//! across cargo's parallel test runner. Mirrors
//! `tests/p4_26h_fault_inspected_app_panic.rs`'s pattern (the worker
//! name is unique to avoid a thread-name clash).

#![allow(clippy::unusual_byte_groupings)]
#![allow(clippy::type_complexity)]

use std::num::NonZeroU64;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::Point;
use openapp_platform::event::{Modifiers, MouseButton};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, Subscriber, Trace, TraceKind, TraceRecord};
use openapp_widget::Runtime;
use openapp_widgets::button;

// ───────────────────────────────────────────────────────────────────
// RecorderSubscriber — captures Trace into Arc<Mutex<Vec<TraceRecord>>>.
// Same shape as p4_26h_fault_inspected_app_panic.rs.
// ───────────────────────────────────────────────────────────────────

struct RecorderSubscriber {
    captures: Arc<Mutex<Vec<TraceRecord>>>,
}

impl RecorderSubscriber {
    fn new() -> (Self, Arc<Mutex<Vec<TraceRecord>>>) {
        let captures = Arc::new(Mutex::new(Vec::new()));
        let s = Self {
            captures: Arc::clone(&captures),
        };
        (s, captures)
    }
}

impl Subscriber for RecorderSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let owned = to_owned(&trace);
        let mut guard = self.captures.lock().expect("captures lock");
        guard.push(owned);
    }
}

fn to_owned(trace: &Trace<'_>) -> TraceRecord {
    match trace {
        Trace::SpanEnter {
            id,
            parent,
            name,
            fields,
            wall_time_ns,
        } => TraceRecord::new(TraceKind::SpanEnter, (*name).to_string())
            .with_id(Some(*id))
            .with_parent(*parent)
            .with_fields(
                fields
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), to_owned_field(v)))
                    .collect(),
            )
            .with_wall_time_ns(*wall_time_ns),
        Trace::SpanExit { id, duration_ns } => TraceRecord::new(TraceKind::SpanExit, String::new())
            .with_id(Some(*id))
            .with_duration_ns(Some(*duration_ns)),
        Trace::Event {
            name,
            parent,
            fields,
            wall_time_ns,
        } => TraceRecord::new(TraceKind::Event, (*name).to_string())
            .with_parent(*parent)
            .with_fields(
                fields
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), to_owned_field(v)))
                    .collect(),
            )
            .with_wall_time_ns(*wall_time_ns),
    }
}

fn to_owned_field(v: &openapp_trace::FieldValue<'_>) -> OwnedFieldValue {
    match v {
        openapp_trace::FieldValue::I64(n) => OwnedFieldValue::I64(*n),
        openapp_trace::FieldValue::U64(n) => OwnedFieldValue::U64(*n),
        openapp_trace::FieldValue::F64(n) => OwnedFieldValue::F64(*n),
        openapp_trace::FieldValue::Bool(b) => OwnedFieldValue::Bool(*b),
        openapp_trace::FieldValue::Str(s) => OwnedFieldValue::Str((*s).to_string()),
        openapp_trace::FieldValue::Debug(d) => OwnedFieldValue::Debug(format!("{d:?}")),
    }
}

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread (mirror of p4_26h_fault_inspected_app_panic.rs).
// Distinct thread name so the OnceLock cells don't clash if cargo
// happens to colocate the test binaries in process memory.
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

fn shared_recorder() -> &'static Mutex<Option<Arc<Mutex<Vec<TraceRecord>>>>> {
    static SHARED: OnceLock<Mutex<Option<Arc<Mutex<Vec<TraceRecord>>>>>> = OnceLock::new();
    SHARED.get_or_init(|| Mutex::new(None))
}

fn install_recorder_once() -> Arc<Mutex<Vec<TraceRecord>>> {
    let mut guard = shared_recorder().lock().expect("shared recorder lock");
    if let Some(existing) = guard.as_ref() {
        return Arc::clone(existing);
    }
    let (sub, captures) = RecorderSubscriber::new();
    let _ = openapp_trace::set_subscriber(Box::new(sub));
    *guard = Some(Arc::clone(&captures));
    captures
}

fn clear_captures(captures: &Arc<Mutex<Vec<TraceRecord>>>) {
    captures.lock().expect("clear captures").clear();
}

/// Drive a panicking Button MouseUp + return the captured panic event
/// records. Shared setup for both tests.
/// Drive one real click on a Button whose `clicked()` subscriber panics with
/// `msg`, deliver it through the runtime's own frame-step-4 flush (the
/// recovery boundary), and return every captured `signal::effect_panic`
/// record plus the button's event id (the expected `event_id` field).
fn drive_button_panic(window_id_lo: u64, msg: &'static str) -> (Vec<TraceRecord>, u64) {
    on_main(move || {
        let captures = install_recorder_once();
        clear_captures(&captures);

        let scope = SignalScope::new();
        let event_id = scope.run(|| {
            let btn = button("Increment");
            let clicked = btn.clicked();
            let event_id = clicked.id().as_u64();
            let _sub_btn_clicked = clicked.subscribe(move |_| panic!("{}", msg));

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(window_id_lo).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(btn));
            runtime.set_root(root_id);
            runtime.layout(openapp_geo::Size {
                width: 200.0,
                height: 40.0,
            });
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(5.0, 5.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            let _ = runtime.flush_signals();
            event_id
        });

        let guard = captures.lock().expect("captures lock");
        let records = guard
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::effect_panic")
            .cloned()
            .collect();
        (records, event_id)
    })
}

// ───────────────────────────────────────────────────────────────────
// Test 1 — signal::effect_panic event carries a `panic_msg` Str field.
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26K_PANIC_EVENT_PANIC_MSG_FIELD_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=format-stability-witness; mechanism=signal::effect_panic event carries panic_msg field as OwnedFieldValue::Str variant — pinned per the Runtime::flush_for_guarded emit site (openapp-widget runtime.rs) as the stable shape; downstream DevTools panes + future external tools rely on this field name + type; flake-tolerated=fault-injection
#[test]
fn signal_effect_panic_event_carries_panic_msg_str_field() {
    if std::env::var("OPENAPP_P4_26K_PANIC_EVENT_PANIC_MSG_FIELD_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26K_PANIC_EVENT_PANIC_MSG_FIELD_REVERT=1 — \
             panic_msg field-shape pin revert active"
        );
    }
    let (panic_events, _event_id) = drive_button_panic(
        0x4_26_b_01,
        "P4.26k Sub-E: synthetic panic for panic_msg field shape",
    );
    assert_eq!(
        panic_events.len(),
        1,
        "MUST have captured exactly one `signal::effect_panic` event"
    );
    let pe = &panic_events[0];
    let panic_msg_field = pe.fields.iter().find(|(k, _)| k == "panic_msg").expect(
        "`signal::effect_panic` MUST carry a field named exactly \
             `panic_msg` — the recovery boundary's pinned shape. \
             Adding an alias or renaming requires a format-migration card.",
    );
    let (_, v) = panic_msg_field;
    match v {
        OwnedFieldValue::Str(s) => {
            assert!(
                s.contains("P4.26k Sub-E"),
                "panic_msg MUST include the downcast panic payload — got: {s}"
            );
        }
        other => panic!(
            "panic_msg MUST be OwnedFieldValue::Str variant (pinned shape: \
             the boundary emits `panic_msg.as_str()`). Got: {other:?}"
        ),
    }
}

// ───────────────────────────────────────────────────────────────────
// Test 2 — signal::effect_panic event carries the origin arm: `origin` Str
// + `event_id` U64 (the join key that replaced `widget_kind`).
// ───────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=format-stability-witness; mechanism=signal::effect_panic event carries origin field as OwnedFieldValue::Str("event") and event_id as OwnedFieldValue::U64(<Event::id().as_u64()>) — pinned per the Runtime::flush_for_guarded emit site; the pair discriminates an Event-subscriber fault from a plain effect / derived fault and joins it to the widget's event for DevTools pane filters; flake-tolerated=fault-injection
#[test]
fn signal_effect_panic_event_carries_origin_str_and_event_id_u64_fields() {
    if std::env::var("OPENAPP_P4_26K_PANIC_EVENT_WIDGET_KIND_FIELD_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26K_PANIC_EVENT_WIDGET_KIND_FIELD_REVERT=1 — \
             origin field-shape pin revert active"
        );
    }
    let (panic_events, event_id) = drive_button_panic(
        0x4_26_b_02,
        "P4.26k Sub-E: synthetic panic for origin field shape",
    );
    assert_eq!(
        panic_events.len(),
        1,
        "MUST have captured exactly one `signal::effect_panic` event"
    );
    let pe = &panic_events[0];
    let origin_field = pe.fields.iter().find(|(k, _)| k == "origin").expect(
        "`signal::effect_panic` MUST carry a field named exactly \
             `origin` — the recovery boundary's pinned shape. Renaming \
             requires a format-migration card.",
    );
    match &origin_field.1 {
        OwnedFieldValue::Str(s) => {
            assert_eq!(
                s, "event",
                "origin MUST equal exactly \"event\" for an `Event` \
                 subscriber panic (a plain `effect` body reports \
                 \"effect\", a `derived` body \"derived\")."
            );
        }
        other => panic!(
            "origin MUST be OwnedFieldValue::Str variant (pinned shape: \
             the boundary emits a `&'static str`). Got: {other:?}"
        ),
    }
    let event_id_field = pe
        .fields
        .iter()
        .find(|(k, _)| k == "event_id")
        .expect("`signal::effect_panic` MUST carry a field named exactly `event_id`");
    match &event_id_field.1 {
        OwnedFieldValue::U64(n) => {
            assert_eq!(
                *n, event_id,
                "event_id MUST be the delivering event's `Event::id().as_u64()` \
                 — the join key a DevTools pane uses to find the widget"
            );
        }
        other => panic!("event_id MUST be OwnedFieldValue::U64 variant. Got: {other:?}"),
    }
    let computation_id = pe.fields.iter().find_map(|(k, v)| match v {
        OwnedFieldValue::U64(n) if k == "computation_id" => Some(*n),
        _ => None,
    });
    assert!(
        computation_id.is_some_and(|id| id != 0),
        "computation_id (U64) names the unwinding dispatcher effect — non-zero \
         when the origin is known; got {computation_id:?}"
    );
}
