//! **P4.7.18 (E5) Witness — `dispatch()` drops every trace while a
//! `DevToolsScopeGuard` is held.**
//!
//! ## What this seam-witness pins
//!
//! ARCH §15.5 binds the DevTools window's render cycles to NOT feedback into
//! the inspected widget tree; the producer-side extension of that binding
//! (P4.7.18) is that the inspector must not trace its OWN rendering into the
//! shared ring it READS. The mechanism is a producer-side, thread-local,
//! depth-counted suppression scope: while a [`DevToolsScopeGuard`] is alive on
//! the current thread, `openapp_trace::dispatch()` DROPS every trace at the
//! source — before it reaches ANY subscriber (the `DevToolsSubscriber` ring
//! AND the `ForwardingShim`).
//!
//! This witness pins the `dispatch()` drop in isolation, in the crate that
//! owns it (`openapp-trace`).
//!
//! ## is_red
//!
//! **is_red = false** — this is a GREEN-AFTER-FIX seam, NOT a behavioral RED.
//! Per the binding Phase-4.8 greenability lesson, a clean *behavioral* RED is
//! INFEASIBLE in `openapp-trace`: the genuine spec-mandated downstream
//! observable (zero DevTools-self `widget::paint` records in the *shared* ring)
//! is only reachable once P4.7.19 registers the DevTools-window predicate in
//! the `openapp-devtools` crate (which holds the guard across the DevTools
//! window's `Runtime::tick`). So P4.7.18 gates on this mutation-resistant GREEN
//! seam in `openapp-trace` instead. The cross-crate acceptance redx
//! `crates/openapp-devtools/tests/p4_7/p4_7_redx_event_flood_self_tracing.rs` STAYS
//! RED until P4.7.19 lands the registration — this card does NOT green it.
//!
//! ## Observable (band-aid-immune — the REAL number of `on_trace` calls)
//!
//! A spy `Subscriber` whose `on_trace` `fetch_add(1)`s a shared `AtomicUsize`.
//! We assert, against the REAL `dispatch()` path driven by the REAL `event!`
//! macro:
//!
//! 1. with NO guard held, one `event!` MOVES the counter (the spy is wired to
//!    the real dispatch path — guards against a vacuous pass);
//! 2. while a `DevToolsScopeGuard` is held, several `event!`s leave the counter
//!    UNMOVED (the genuine effect: `dispatch()` dropped them before `on_trace`);
//! 3. after the guard drops, an `event!` MOVES the counter again (emission
//!    RESUMES — suppression is scoped, not permanent).
//!
//! This is the REAL count of `on_trace` calls the spy received from the REAL
//! `dispatch()` — NOT a return value, NOT a `DEVTOOLS_SUPPRESS_DEPTH` getter,
//! NOT a "did we set the cell" proxy. A band-aid that merely zeroed a counter
//! (or suppressed only the trace EVENT) without actually short-circuiting
//! `dispatch()` would still let the spy's `on_trace` run under the held guard,
//! so step (2) FAILS. AP#18 revert-replay: revert the `dispatch()` drop → the
//! held-guard emissions reach the spy → the counter moves → step (2) RED.
//!
//! ## Nesting (depth-counted, not a bool)
//!
//! A second sub-test holds two nested guards and asserts emission stays
//! suppressed after the INNER guard drops (depth still 1) and only resumes once
//! the OUTER guard drops (depth 0) — the property a `bool` flag would violate.
//!
//! ## Anchors
//!
//! - Spec: `docs/ARCHITECTURE.md` §15.5 (DevTools no-feedback-loop) +
//!   `crates/openapp-trace/src/subscriber.rs:277` (`dispatch`, the scope drop)
//!   + `crates/openapp-widget/src/runtime.rs:6884` (`Runtime::tick`, the
//!     frame-boundary guard hold — registered by P4.7.19).
//! - Gap (pre-card): `dispatch()` had no scope filter; `Runtime::tick` had no
//!   frame-boundary guard.
//! - Registry: `docs/build/phase4.7-completion/INDEX.md` (P4.7.18 row).
//!
//! ## Run note
//!
//! `dispatch()`'s (unconditional, debug-AND-release) `assert_main_thread()`
//! pins the SUBSCRIBER slot to the FIRST thread that touches it across the
//! whole binary. Cargo's default test
//! runner gives each `#[test]` its own worker thread, so both tests route their
//! bodies through ONE shared singleton worker via `on_main` (the in-tree idiom,
//! mirroring `p4_26g_set_subscriber_semantics.rs`). The guard is created,
//! emitted-under, and dropped all ON that one worker thread, keeping the
//! thread-local depth coherent. A process-wide `shared_lock` serializes the two
//! tests on the shared slot, and each restores the prior occupant. Run in DEBUG.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` this test. DO NOT weaken/invert the assertions to make it
//! pass — they assert the genuine spec-mandated drop-at-source effect.

// T5 (feature-matrix airtightness): this witness asserts that emits OUTSIDE the
// DevTools scope DO reach the subscriber (and those inside are dropped) — a
// delivery contract, so it requires the emit macros to expand to real work —
// gated on `instrumentation`.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_trace::{event, set_subscriber, DevToolsScopeGuard, Subscriber, Trace};

// ─── Singleton-worker harness (mirrors p4_26g_set_subscriber_semantics.rs) ──

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Run `f` on the one shared worker thread so `set_subscriber` + `dispatch` +
/// the `DevToolsScopeGuard` thread-local all live on the SAME thread (the
/// §15.2 single-thread contract + the per-thread suppression depth).
use openapp_test_worker::on_main;

/// A spy subscriber that bumps a shared atomic for each `Trace::Event` its
/// `on_trace` actually receives. The count is the genuine downstream observable
/// — it moves iff `dispatch()` reached `bx.on_trace(trace)`.
struct CountingSpy {
    events: Arc<AtomicUsize>,
}

impl Subscriber for CountingSpy {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Trace::Event { .. } = trace {
            self.events.fetch_add(1, Ordering::SeqCst);
        }
    }
}

#[test]
fn dispatch_drops_events_while_devtools_scope_held() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let events = Arc::new(AtomicUsize::new(0));
    let events_w = Arc::clone(&events);

    on_main(move || {
        let prior = set_subscriber(Box::new(CountingSpy {
            events: Arc::clone(&events_w),
        }));

        // (1) No guard held: emission reaches the spy. Proves the spy is wired
        // to the real dispatch path (non-vacuity).
        event!("p4_7c_18::before");
        let after_before = events_w.load(Ordering::SeqCst);
        assert_eq!(
            after_before, 1,
            "with no DevToolsScopeGuard held, an event! must reach the spy's on_trace \
             via the real dispatch() path; observed {after_before} (the spy is not wired \
             to dispatch, so the rest of this test would be vacuous)"
        );

        // (2) Guard held: dispatch() must DROP every emit before on_trace.
        {
            let _guard = DevToolsScopeGuard::new();
            event!("p4_7c_18::suppressed::a");
            event!("p4_7c_18::suppressed::b");
            event!("p4_7c_18::suppressed::c");

            let while_held = events_w.load(Ordering::SeqCst);
            assert_eq!(
                while_held, after_before,
                "while a DevToolsScopeGuard is held, dispatch() must DROP every trace AT \
                 THE SOURCE (ARCH §15.5 no-feedback-loop) so NONE reach the spy's \
                 on_trace; spy count moved from {after_before} to {while_held} — the \
                 guard did not suppress emission (a band-aid that didn't short-circuit \
                 dispatch would fail exactly here)"
            );
        }

        // (3) Guard dropped: emission RESUMES (scoped, not permanent).
        event!("p4_7c_18::after");
        let after_drop = events_w.load(Ordering::SeqCst);
        assert_eq!(
            after_drop,
            after_before + 1,
            "after the DevToolsScopeGuard drops, emission must RESUME — a single \
             post-drop event! must reach the spy; count went from {after_before} \
             (pre-guard) to {after_drop} after the post-drop emit (expected {})",
            after_before + 1
        );

        if let Some(prev) = prior {
            let _ = set_subscriber(prev);
        }
    });
}

#[test]
fn nested_guards_keep_suppression_until_outermost_drops() {
    let _g = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let events = Arc::new(AtomicUsize::new(0));
    let events_w = Arc::clone(&events);

    on_main(move || {
        let prior = set_subscriber(Box::new(CountingSpy {
            events: Arc::clone(&events_w),
        }));

        // Baseline: one emit reaches the spy (non-vacuity + sets the reference).
        event!("p4_7c_18::nested::base");
        let base = events_w.load(Ordering::SeqCst);
        assert_eq!(
            base, 1,
            "baseline emit must reach the spy; observed {base} (dispatch path not wired)"
        );

        let outer = DevToolsScopeGuard::new();
        {
            let inner = DevToolsScopeGuard::new();
            event!("p4_7c_18::nested::depth2");
            assert_eq!(
                events_w.load(Ordering::SeqCst),
                base,
                "with two nested guards held (depth 2), emission must be suppressed"
            );
            drop(inner);

            // INNER dropped, OUTER still held → depth is 1, NOT 0. A `bool`
            // flag would have flipped to false here and wrongly re-enabled
            // emission.
            event!("p4_7c_18::nested::after_inner");
            assert_eq!(
                events_w.load(Ordering::SeqCst),
                base,
                "after the INNER guard drops but the OUTER is still held (depth 1), \
                 emission must STAY suppressed — a depth COUNTER, not a bool, is \
                 required; spy count moved, so the inner drop wrongly re-enabled \
                 emission"
            );
        }

        drop(outer);
        // OUTER dropped → depth 0 → emission resumes.
        event!("p4_7c_18::nested::after_outer");
        assert_eq!(
            events_w.load(Ordering::SeqCst),
            base + 1,
            "after the OUTERMOST guard drops (depth 0), emission must resume; the \
             post-drop emit did not reach the spy"
        );

        if let Some(prev) = prior {
            let _ = set_subscriber(prev);
        }
    });
}
