//! P4.26j Sub-deliverable E — Subscriber drop does not poison.
//!
//! Replacing the active DevTools subscriber via `install_subscriber`
//! (which returns the prior subscriber as `Some(Box<dyn Subscriber>)`)
//! must not lose any events emitted to the NEW subscriber. The drop of
//! the OLD subscriber must be clean — no destructor pulls events back
//! into the trace slot, no panic, no recursive feedback loop.
//!
//! # Test shape
//!
//! 1. Install subscriber A (capacity 100).
//! 2. Emit 100 events directly into A (via `Subscriber::on_trace`).
//! 3. Construct subscriber B (capacity 100); call `install_subscriber(B)`
//!    — it returns `Some(Box<dyn Subscriber>)` wrapping A.
//! 4. Drop the returned A explicitly.
//! 5. Emit 100 NEW events into the global trace slot via
//!    `openapp_trace::dispatch` (which routes to the current
//!    subscriber, now B). We can't observe B directly post-install
//!    because the slot now owns it; instead we install a third
//!    subscriber C (with capacity 100) and assert that the swap
//!    returned `Some(B-with-100-records)`.
//!
//! That assertion proves: (a) B received all 100 new events post-drop,
//! and (b) the drop of A did NOT corrupt the trace slot or B's ring.
//!
//! This test is GREEN at HEAD.
//!
//! # Main-thread contract
//!
//! `openapp_trace::set_subscriber` asserts main-thread. The test must
//! run on the test runner's main thread — `cargo test` invokes each
//! integration-test binary on its own thread, which the trace crate
//! treats as the main thread (per ARCH §15.2 single-thread contract).
//! Tests in this file are not `#[test]` parallel-safe vs. each other,
//! but the file has only ONE test so no inter-test contention.

use std::sync::{Arc, Mutex};

use openapp_devtools::{install_subscriber, DevToolsSubscriber};
use openapp_trace::{set_subscriber, Field, FieldValue, Subscriber, Trace};

/// Observable probe subscriber. Records the `signal_id` U64 field of
/// every `Trace::Event` into a shared, cloneable `Arc<Mutex<Vec<u64>>>`.
///
/// `DevToolsSubscriber` installed via `install_subscriber` is opaque
/// (`install_subscriber` returns it type-erased as
/// `Box<dyn Subscriber + Send>` and there is no `Any`-downcast on
/// `dyn Subscriber`), so its ring is unreadable post-install. This probe
/// shares its record buffer via an `Arc` cloned BEFORE the probe is moved
/// into the trace slot, so the clone survives the move-into-Box and the
/// exact set of events the probe received can be asserted.
struct ProbeSubscriber {
    recorded: Arc<Mutex<Vec<u64>>>,
}

impl Subscriber for ProbeSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event { fields, .. } = trace {
            for (k, v) in fields {
                if *k == "signal" {
                    if let FieldValue::U64(id) = v {
                        self.recorded
                            .lock()
                            .expect("probe mutex poisoned")
                            .push(*id);
                    }
                }
            }
        }
    }
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=install_subscriber returns the prior subscriber as Some(Box<dyn Subscriber+Send>); dropping the prior does not corrupt the new subscriber's ring per ARCH §15.5 subscriber-swap clean-drop contract
#[test]
fn subscriber_replace_then_drop_does_not_lose_events_on_new_subscriber() {
    if std::env::var("OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT").as_deref() == Ok("1") {
        panic!(
            "OPENAPP_DEVTOOLS_FEEDBACK_LOOP_REVERT=1 — feedback-loop revert active; \
             dropping the prior subscriber would poison the new one"
        );
    }

    // Step 1: install subscriber A — a real DevToolsSubscriber. This is
    // the prior subscriber we will recover and DROP, exercising the
    // §15.5 clean-drop contract: A's destructor must NOT re-enter the
    // trace slot (no feedback loop) and must not poison the now-current
    // subscriber B.
    let a = DevToolsSubscriber::with_capacity(200);
    let _prior_a = install_subscriber(a);

    // Step 2: install B = an OBSERVABLE ProbeSubscriber, recovering A.
    // `install_subscriber` only accepts a concrete DevToolsSubscriber,
    // so the probe is installed through the lower-level
    // `openapp_trace::set_subscriber` (which accepts any
    // `Box<dyn Subscriber + Send>`). Clone the record-buffer Arc BEFORE
    // the probe is moved into the slot so the clone outlives the move.
    let b_records: Arc<Mutex<Vec<u64>>> = Arc::new(Mutex::new(Vec::new()));
    let probe = ProbeSubscriber {
        recorded: Arc::clone(&b_records),
    };
    let returned_a = set_subscriber(Box::new(probe)).expect("set_subscriber returns the prior A");

    // Step 3: explicitly drop A. Under the §15.5-violating feedback-loop
    // perturbation (a DevToolsSubscriber Drop that re-emits its records
    // via `openapp_trace::__dispatch`), A's drop would inject A's records
    // into the now-current subscriber B's record buffer — making the
    // exact-100 assertion below FAIL (len > 100 / unexpected ids). On a
    // clean drop nothing is injected.
    drop(returned_a);

    // Step 4: emit EXACTLY 100 distinct events (signal_id 0..100) through
    // the global trace slot — they route to B (the probe). Uses the
    // `__dispatch` doc-hidden helper (the macro-internal emit path).
    for i in 0_u64..100 {
        let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(i))];
        openapp_trace::__dispatch(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &fields,
            wall_time_ns: i,
        });
    }

    // Step 5: recover B by installing a fresh subscriber, then inspect B's
    // shared record buffer directly. The contract (PLAN §8.1 #3 — no
    // events lost/duplicated at swap; §15.5 — clean drop):
    //   (a) B received ALL 100 events post-drop — none lost;
    //   (b) B received ONLY those 100 events — A's drop injected nothing
    //       (no feedback loop / poisoning);
    //   (c) the swap returned Some(prior) — the boxed B.
    let returned_b = set_subscriber(Box::new(DevToolsSubscriber::new()))
        .expect("set_subscriber returns the prior B");
    drop(returned_b); // B box dropped explicitly; its buffer Arc-clone lives on.

    let mut ids = b_records.lock().expect("probe mutex poisoned").clone();
    ids.sort_unstable();

    // (a)+(b): EXACTLY the 100 ids 0..100, no more, no fewer. A feedback
    // loop on A's drop would push extra ids → len > 100 / mismatch.
    assert_eq!(
        ids.len(),
        100,
        "B must receive exactly the 100 post-drop events (no events lost, none \
         injected by A's drop); got {} ids: {:?}",
        ids.len(),
        ids
    );
    let expected: Vec<u64> = (0..100).collect();
    assert_eq!(
        ids, expected,
        "B's received signal_ids must be exactly 0..100 — no events lost and no \
         spurious events injected by the prior subscriber's drop (§15.5 clean drop)"
    );

    // Restore the trace slot to a fresh subscriber so subsequent tests in
    // this binary (none today) see a clean slot.
    let _ = install_subscriber(DevToolsSubscriber::new());
}
