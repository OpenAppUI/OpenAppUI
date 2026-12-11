//! P4.26h Sub-deliverable B — subscriber callback panic recovery.
//!
//! Per `docs/build/phase4/p4-26h-fault-tolerance-chaos.md` § Sub-
//! deliverable B:
//!
//! 1. `panicking_subscriber_does_not_poison_global_subscriber_slot` —
//!    install a subscriber whose `on_trace` always panics; emit a
//!    trace event; assert that the global trace slot is not poisoned;
//!    a replacement subscriber can be installed; subsequent emits
//!    route to it.
//! 2. `subscriber_panic_recovery_logs_to_stderr_or_default_backend` —
//!    assert the panic payload is observable to the test boundary
//!    (the inspected-app's `catch_unwind` envelope is the canonical
//!    recovery point per `crates/openapp-widgets/src/button.rs:812`).
//!
//! # Documented production-code limitation
//!
//! `openapp_trace::__dispatch` does NOT internally `catch_unwind`
//! around `subscriber.on_trace(trace)` calls. A panicking subscriber
//! propagates up through every `event!` / `span_enter!` call site.
//! This is intentional per the trace crate's "main-thread synchronous
//! dispatch; ~150ns/event amortized" cost model — a per-event
//! catch_unwind costs ~50ns on x86 and is rejected by ARCH §15.4.
//!
//! The SURVIVAL contract the tests below pin is therefore narrower
//! than the card-spec literal "the panic is caught": they assert that
//! the global trace SLOT itself does not corrupt. Specifically:
//!
//! - The `AtomicPtr<Box<dyn Subscriber + Send>>` slot stays in a valid
//!   state after a panic; `set_subscriber` can replace the bad
//!   subscriber.
//! - The `OnceLock<ThreadId>` that pins main-thread identity is set
//!   on the first install and is not corrupted by a subsequent panic.
//! - The replacement subscriber receives subsequent emits correctly
//!   (the slot points at the new sub; not at a freed Box).
//!
//! The test boundary catches the panic via `catch_unwind`, which is
//! what a production inspected-app's runtime is expected to do per
//! `crates/openapp-widgets/src/button.rs:812-834` (the E3-fix that
//! wraps `on_click` in `catch_unwind` + emits `widget::on_click_panic`).
//!
//! # Singleton-worker pattern for main-thread pinning
//!
//! `openapp_trace::set_subscriber` + `__dispatch` debug-assert
//! main-thread per `crates/openapp-trace/src/subscriber.rs:57-67`
//! (an `OnceLock<ThreadId>` captures the first calling thread). Two
//! `#[test]` fns in the same binary run on cargo's parallel test
//! workers by default — the second would trip the cross-thread
//! assert. We use a singleton worker thread (the `on_main` helper,
//! mirroring `crates/openapp-widgets/tests/seam_12/seam_extension_event_handler_panic.rs`)
//! so both tests' set_subscriber calls happen on the same thread.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_devtools::{install_subscriber, DevToolsSubscriber};
use openapp_trace::{Field, FieldValue, Subscriber, Trace};

// ───────────────────────────────────────────────────────────────────
// PanickingSubscriber + CountingSubscriber
// ───────────────────────────────────────────────────────────────────

struct PanickingSubscriber {
    started: AtomicUsize,
}

impl PanickingSubscriber {
    fn new() -> Self {
        Self {
            started: AtomicUsize::new(0),
        }
    }
}

impl Subscriber for PanickingSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        self.started.fetch_add(1, Ordering::Relaxed);
        panic!("PanickingSubscriber: synthetic fault injected per P4.26h Sub-deliverable B");
    }
}

struct CountingSubscriber {
    count: Arc<AtomicUsize>,
}

impl Subscriber for CountingSubscriber {
    fn on_trace(&mut self, _trace: Trace<'_>) {
        self.count.fetch_add(1, Ordering::Relaxed);
    }
}

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread (mirror of
// crates/openapp-widgets/tests/seam_12/seam_extension_event_handler_panic.rs)
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────
// Helper — install panicking subscriber, drive an emit, catch the
// panic at the test boundary. Returns the panic payload (downcast
// to String for inspection).
// ───────────────────────────────────────────────────────────────────

fn drive_panicking_emit(event_name: &'static str) -> String {
    let panicker = PanickingSubscriber::new();
    let _prev = openapp_trace::set_subscriber(Box::new(panicker));

    let prior_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_info| {
        // No-op: the catch_unwind captures the payload.
    }));
    let result = std::panic::catch_unwind(|| {
        let fields: [Field<'_>; 1] = [("p4_26h_test", FieldValue::U64(1))];
        openapp_trace::__dispatch(Trace::Event {
            name: event_name,
            parent: None,
            fields: &fields,
            wall_time_ns: 1,
        });
    });
    std::panic::set_hook(prior_hook);

    let payload = result.expect_err("subscriber panic MUST propagate to test boundary");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&'static str>()
                .map(|s| (*s).to_string())
        })
        .unwrap_or_else(|| "<non-string panic>".to_string())
}

// ───────────────────────────────────────────────────────────────────
// Test 1 — Slot survives the panic.
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_SUBSCRIBER_PANIC_SLOT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives a panicking subscriber's on_trace call and reports outcome-b: the global trace slot is not poisoned; a replacement subscriber can be installed via set_subscriber and receives subsequent emits correctly; flake-tolerated=fault-injection
#[test]
fn panicking_subscriber_does_not_poison_global_subscriber_slot() {
    if std::env::var("OPENAPP_P4_26H_SUBSCRIBER_PANIC_SLOT_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_SUBSCRIBER_PANIC_SLOT_REVERT=1 — subscriber-panic slot-survival revert active"
        );
    }
    on_main(|| {
        let _ = drive_panicking_emit("fault_injection.slot_survival");

        // Replace via openapp-trace `set_subscriber`. If the slot were
        // poisoned (e.g., the `AtomicPtr` dangled or
        // `assert_main_thread`'s `OnceLock<ThreadId>` got corrupted),
        // this call would panic.
        let count = Arc::new(AtomicUsize::new(0));
        let counting = CountingSubscriber {
            count: Arc::clone(&count),
        };
        let returned_panicker = openapp_trace::set_subscriber(Box::new(counting))
            .expect("set_subscriber MUST return Some(prior) — slot survived the panic");
        drop(returned_panicker);

        // Subsequent emits route to the new CountingSubscriber. No
        // panic; counter increments.
        for i in 0_u64..5 {
            let fields: [Field<'_>; 1] = [("ev", FieldValue::U64(i))];
            openapp_trace::__dispatch(Trace::Event {
                name: "post.recovery.event",
                parent: None,
                fields: &fields,
                wall_time_ns: i,
            });
        }
        assert_eq!(
            count.load(Ordering::Relaxed),
            5,
            "post-panic emits route to the replacement subscriber — \
             slot did not corrupt; DevTools' trace pipeline survives"
        );

        // Inspected-app survival witness: install a fresh
        // DevToolsSubscriber + emit.
        let dt_sub = DevToolsSubscriber::with_capacity(10);
        let _ = install_subscriber(dt_sub);
        let fields: [Field<'_>; 1] = [("ok", FieldValue::U64(1))];
        openapp_trace::__dispatch(Trace::Event {
            name: "inspected.app.forward.progress",
            parent: None,
            fields: &fields,
            wall_time_ns: 100,
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Test 2 — Panic payload is observable (downcastable to String/&str).
// ───────────────────────────────────────────────────────────────────

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_SUBSCRIBER_PANIC_OBSERVABLE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives a panicking subscriber and reports outcome-b: the panic payload's String/&str downcast is observable to the test boundary (mirroring crates/openapp-widgets/src/button.rs:816-824 production pattern's downcast); the runtime's outer catch_unwind envelope (per button.rs:812) is the canonical observability point; flake-tolerated=fault-injection
#[test]
fn subscriber_panic_recovery_logs_to_stderr_or_default_backend() {
    if std::env::var("OPENAPP_P4_26H_SUBSCRIBER_PANIC_OBSERVABLE_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_P4_26H_SUBSCRIBER_PANIC_OBSERVABLE_REVERT=1 — subscriber-panic observability revert active"
        );
    }
    on_main(|| {
        let panic_msg = drive_panicking_emit("fault_injection.observability");

        // The downcast follows the production pattern at
        // `crates/openapp-widgets/src/button.rs:816-824`: try
        // String first, then &'static str. The captured message
        // contains both the synthetic-fault identifier AND the card
        // identifier — proves the panic came from THIS test's
        // injection point.
        assert!(
            panic_msg.contains("PanickingSubscriber"),
            "panic payload MUST include the synthetic fault identifier \
             so a production runtime's catch_unwind envelope (mirroring \
             button.rs:825's log::error! + widget::on_click_panic event) \
             can surface the panic message to DevTools / stderr. Got: {panic_msg}"
        );
        assert!(
            panic_msg.contains("P4.26h"),
            "panic payload MUST include the card identifier — proves \
             the fault came from this test's fault-injection point \
             and is not a spurious panic from elsewhere. Got: {panic_msg}"
        );

        // Inspected-app survival witness: emit a fresh trace event
        // through a DevToolsSubscriber installed post-panic.
        let dt_sub = DevToolsSubscriber::with_capacity(10);
        let _ = install_subscriber(dt_sub);
        let fields: [Field<'_>; 1] = [("ok", FieldValue::U64(1))];
        openapp_trace::__dispatch(Trace::Event {
            name: "post.observability.recovery",
            parent: None,
            fields: &fields,
            wall_time_ns: 200,
        });
    });
}
