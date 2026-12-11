//! P4.26h Sub-deliverable A — inspected-app panic survival.
//!
//! Per `docs/build/phase4/p4-26h-fault-tolerance-chaos.md` § Sub-
//! deliverable A:
//!
//! 1. `inspected_app_click_handler_panics_devtools_captures_it` — mount
//!    a counter-style Button with a panicking `clicked()` subscriber; click;
//!    flush; assert the DevTools subscriber captured the `signal::effect_panic`
//!    event with the panic message field.
//! 2. `inspected_app_panic_does_not_take_down_devtools_subscriber` —
//!    after the panic recovery, emit a normal event; assert it lands
//!    in the ring.
//!
//! # Real fault injection (per card § Binding contract #1)
//!
//! The fault is a REAL panic in the user-supplied `clicked()` subscriber
//! (`|_| panic!(...)`), fired through `Runtime::dispatch_event` and
//! DELIVERED by the runtime's own frame-step-4 flush
//! (`Runtime::flush_signals` → the `flush_for_guarded` recovery boundary;
//! post-2026-09 callback sweep no user code runs inside dispatch). The
//! widget framework's `catch_unwind` integration
//! (`crates/openapp-widgets/src/button.rs:812-834`) is the production
//! seam that catches the panic + emits `signal::effect_panic` via
//! `openapp_trace::event!`. The DevTools subscriber sees the trace
//! event because both wrap-and-emit AND DevTools' ring are running in
//! the same process on the same dispatch thread.
//!
//! # Two valid outcomes (per card § Binding contract #2)
//!
//! Outcome (a) — DevTools captured the failure as a trace event AND
//! the UI surface remains responsive on subsequent frames. The panic
//! is visible in the ring; the inspected app survives.
//!
//! # Reproducibility (per card § Binding contract #4)
//!
//! Uses `mpsc` channel + a singleton worker thread (mirrors
//! `crates/openapp-widgets/tests/seam_12/seam_extension_event_handler_panic.rs`)
//! so the test thread runs the SignalScope work — every widget API
//! requires `SignalScope::new().run(...)` framing. No `sleep`.
//!
//! # Why a singleton worker thread
//!
//! `openapp_signals::SignalScope::run` + `openapp_trace::set_subscriber`
//! pin themselves to the FIRST calling thread's `ThreadId`. Cargo runs
//! `#[test]` fns in parallel by default; the two `#[test]` fns in this
//! file must therefore share a single worker thread (via the
//! `on_main` helper) so the main-thread `OnceLock<ThreadId>` survives
//! across them. Mirrors `seam_extension_event_handler_panic.rs`.

// `0x4_26_a_01` / `0x4_26_a_02` are intentional human-readable
// "card 4.26 row a" tags in the WindowId space — the unusual grouping
// is the readability discipline, not a digit-grouping mistake.
#![allow(clippy::unusual_byte_groupings)]
// `OnceLock<Mutex<Option<Arc<Mutex<Vec<TraceRecord>>>>>>` is the
// canonical cross-thread test-fixture shape that lets the worker thread
// publish + the test thread read the captured trace records. Aliasing
// it would obscure rather than clarify what the synchronisation layers do.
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
// RecorderSubscriber — captures every Trace into a Mutex<Vec<TraceRecord>>
// shared via Arc so the test boundary can inspect the captured records
// after the dispatch path completes. Mirrors DevToolsSubscriber's ring
// shape (FIFO insert; no eviction at the test scale) but exposes the
// captures via an Arc<Mutex<_>> handle instead of an owned ring — the
// test can read the records WITHOUT swapping the subscriber out of the
// global slot.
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
// Singleton worker thread (mirror of seam_extension_event_handler_panic.rs)
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────
// Process-global RecorderSubscriber install.
//
// Both `#[test]` fns drive trace emissions through the SAME global
// `openapp_trace` slot — installed once on first invocation by the
// worker thread. The recorder shape is shared via Arc<Mutex<Vec<_>>>
// so each test can read the captured records without swapping the
// subscriber out.
// ───────────────────────────────────────────────────────────────────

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

// ───────────────────────────────────────────────────────────────────
// Test 1 — Inspected-app click-handler panic → DevTools captures
// `signal::effect_panic`.
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_INSPECTED_PANIC_CAPTURE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=DevTools survives an inspected-app click-subscriber panic and reports outcome-a: the widget runtime's effect-panic recovery boundary (Runtime::flush_for_guarded, the frame-step-4 flush) contains the panic + emits signal::effect_panic with the downcast panic_msg field and the origin/event_id join key; the DevTools subscriber receives the trace event in the ring; ap19_promoted_in=P4.26l; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-ship-gates
#[test]
fn inspected_app_click_handler_panics_devtools_captures_it() {
    if std::env::var("OPENAPP_P4_26H_INSPECTED_PANIC_CAPTURE_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_INSPECTED_PANIC_CAPTURE_REVERT=1 — inspected-app panic capture revert active"
        );
    }
    on_main(|| {
        let captures = install_recorder_once();
        clear_captures(&captures);

        let scope = SignalScope::new();
        let event_id = scope.run(|| {
            // Build a Button whose `clicked()` subscriber panics. Nothing
            // runs inside dispatch (owner ruling #1); the subscriber runs at
            // the runtime's frame-step-4 flush, whose recovery boundary
            // (`Runtime::flush_for_guarded`) captures the panic + emits the
            // `signal::effect_panic` event via `openapp_trace::event!`.
            let btn = button("Increment");
            let clicked = btn.clicked();
            let event_id = clicked.id().as_u64();
            let _sub_btn_clicked =
                clicked.subscribe(|_| panic!("P4.26h Sub-A: synthetic Increment-handler panic"));

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4_26_a_01).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(btn));
            runtime.set_root(root_id);

            runtime.layout(openapp_geo::Size {
                width: 200.0,
                height: 40.0,
            });

            // A real click: MouseDown + MouseUp inside the button's bounds.
            // The MouseUp FIRES `clicked()`; the subscriber has not run yet.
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
            // Frame step 4 — the runtime's OWN flush delivers the subscriber
            // through the recovery boundary. Returning from here is the
            // "does not take down the inspected app" half of outcome (a).
            let _ = runtime.flush_signals();
            event_id
        });

        let guard = captures.lock().expect("captures lock");
        let panic_events: Vec<&TraceRecord> = guard
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::effect_panic")
            .collect();
        assert_eq!(
            panic_events.len(),
            1,
            "DevTools subscriber MUST have captured exactly ONE \
             `signal::effect_panic` event from the panicking subscriber. \
             Captured trace records: {} total ({} event names)",
            guard.len(),
            guard
                .iter()
                .map(|r| r.name.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        );

        let pe = panic_events[0];
        let str_field = |key: &str| {
            pe.fields.iter().find_map(|(k, v)| match v {
                OwnedFieldValue::Str(s) if k == key => Some(s.clone()),
                _ => None,
            })
        };
        let u64_field = |key: &str| {
            pe.fields.iter().find_map(|(k, v)| match v {
                OwnedFieldValue::U64(n) if k == key => Some(*n),
                _ => None,
            })
        };
        let panic_msg = str_field("panic_msg").expect(
            "`signal::effect_panic` MUST carry a `panic_msg` field \
             (Runtime::flush_for_guarded's documented shape)",
        );
        assert!(
            panic_msg.contains("P4.26h Sub-A: synthetic Increment-handler panic"),
            "panic_msg MUST include the original panic message — the boundary \
             downcasts the payload to String or &'static str. Got: {panic_msg}"
        );
        // The origin arm (formerly `widget_kind == "button"`): at the flush the
        // runtime does not know the widget; the delivering EVENT is the join key.
        assert_eq!(
            str_field("origin").as_deref(),
            Some("event"),
            "origin MUST be \"event\" for a `clicked()` subscriber panic"
        );
        assert_eq!(
            u64_field("event_id"),
            Some(event_id),
            "event_id MUST be the panicking button's `clicked().id().as_u64()` \
             so a DevTools pane can join the fault to the widget's event"
        );
    });
}

// ───────────────────────────────────────────────────────────────────
// Test 2 — After the panic, the DevTools subscriber accepts further
// trace events normally. The trace pipeline survives.
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_INSPECTED_PANIC_RECOVERY_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives an inspected-app click-handler panic and reports outcome-a continued: the subscriber accepts a subsequent normal trace event without panic or state corruption — the global trace slot did not poison; flake-tolerated=fault-injection
#[test]
fn inspected_app_panic_does_not_take_down_devtools_subscriber() {
    if std::env::var("OPENAPP_P4_26H_INSPECTED_PANIC_RECOVERY_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_INSPECTED_PANIC_RECOVERY_REVERT=1 — inspected-app panic recovery revert active"
        );
    }
    on_main(|| {
        let captures = install_recorder_once();
        clear_captures(&captures);

        let scope = SignalScope::new();
        scope.run(|| {
            // First: drive the same panicking Button MouseUp as test
            // 1 so we exercise the recovery path. Re-using the setup
            // keeps the test self-contained.
            let btn = {
                let __w = button("Increment");
                __w.clicked()
                    .listen(|_| panic!("P4.26h Sub-A recovery: synthetic panic"));
                __w
            };
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4_26_a_02).unwrap()));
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
            // Deliver the subscriber through the runtime's own flush so the
            // panic actually happens (and is caught) before the recovery probe.
            let _ = runtime.flush_signals();
        });

        assert_eq!(
            captures
                .lock()
                .expect("fault count")
                .iter()
                .filter(|r| r.kind == TraceKind::Event && r.name == "signal::effect_panic")
                .count(),
            1,
            "precondition: the synthetic subscriber panic was delivered and \
             reported once before the recovery probe"
        );

        // Inspected-app forward progress: emit a NEW, unrelated trace
        // event after the panic. It MUST land in the recorder.
        let pre_count = captures.lock().expect("pre count").len();
        let fields: [openapp_trace::Field<'_>; 1] =
            [("recovery_marker", openapp_trace::FieldValue::U64(0xABCD))];
        openapp_trace::__dispatch(Trace::Event {
            name: "p4_26h.post_panic_recovery",
            parent: None,
            fields: &fields,
            wall_time_ns: 0xDEAD_BEEF,
        });
        let post_count = captures.lock().expect("post count").len();
        assert!(
            post_count > pre_count,
            "after the click-handler panic recovery, a fresh trace \
             event MUST land in the subscriber (the trace slot is not \
             poisoned). pre={pre_count}, post={post_count}"
        );

        // The marker event is present with the original field.
        let guard = captures.lock().expect("guard");
        let marker = guard
            .iter()
            .find(|r| r.kind == TraceKind::Event && r.name == "p4_26h.post_panic_recovery")
            .expect("recovery marker event MUST be present in the ring");
        let marker_val = marker.fields.iter().find_map(|(k, v)| {
            if k == "recovery_marker" {
                if let OwnedFieldValue::U64(n) = v {
                    Some(*n)
                } else {
                    None
                }
            } else {
                None
            }
        });
        assert_eq!(
            marker_val,
            Some(0xABCD),
            "recovery-marker field value preserved through the trace pipeline"
        );
    });
}
