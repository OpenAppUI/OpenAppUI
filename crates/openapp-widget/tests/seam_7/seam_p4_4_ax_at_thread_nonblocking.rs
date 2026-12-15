//! P4.4 AP#15 diagnostic 2 — AT-thread NEVER BLOCKS contract.
//!
//! # What this pins
//!
//! Per the parent card `docs/build/phase4/p4-4-accesskit-incremental-publish.md`
//! § Sub-deliverable D (diagnostic 2) and ARCH §12.6 (lines
//! 4856-4862) + ARCH §13.3 (line 5078 channel-poll seam) + ARCH
//! §13.4 (line 5103 `!Send` runtime).
//!
//! ARCH §12.6 verbatim (lines 4856-4862):
//!
//! ```text
//! **Action requests come from a separate OS thread.** AccessKit's
//! `accesskit_macos::Adapter::update_if_active(...)` is called from the
//! main thread, but the *callback path* — when an AT client requests
//! focus, click, or increment — comes through a `Box<dyn
//! Fn(ActionRequest) + Send>` invoked from the platform's AX thread.
//! The runtime registers a callback that channel-poll forwards the
//! `ActionRequest` to the main thread (see §13.3); the next frame's
//! step 1 dispatches the action through the normal event system.
//! ```
//!
//! P4.4 card § Binding contract #4 (verbatim):
//!
//! ```text
//! Cross-thread callback contract — §12.6 line 4856 + §13.3 channel-
//! poll seam. AccessKit's `ActionRequest` callback is invoked from a
//! separate OS thread (the platform's AX thread). The runtime
//! registers a `Box<dyn Fn(ActionRequest) + Send>` that pushes into a
//! `crossbeam_channel::unbounded` (or equivalent non-blocking channel);
//! the main runtime's step 1 of frame N+1 drains the channel. AT
//! thread MUST NOT block — diagnostic 2 is the proof at 10 threads ×
//! 10 000 actions/sec ≤ 100µs each.
//! ```
//!
//! # Mechanism witness
//!
//! The diagnostic exercises the load-bearing channel-poll seam end-to-
//! end through the three-function skeleton landed in
//! `crates/openapp-widget/src/accessibility_publish.rs`:
//!
//! 1. [`register_action_handler`] — installs the main-thread handler
//!    and returns an [`ActionRequestRouter`] whose
//!    [`ActionRequestRouter::at_thread_send`] is the channel-send
//!    closure the AT thread invokes (production wires this through
//!    `accesskit_macos::Adapter`'s `ActionHandler`).
//! 2. 10 spawned `std::thread` handles each call
//!    `router.at_thread_send(req)` 10 000 times — exactly the
//!    100 000-event AT-thread fan-in shape ARCH §12.6:4856-4862 calls
//!    out. Per-call latency is instrumented via `Instant::now()`
//!    snapshots; the p99 across all 100 000 samples MUST be ≤ 100 µs.
//! 3. Main thread invokes [`drain_pending_actions`] once after every
//!    AT-thread completes its 10 000 sends; the returned vec MUST
//!    contain exactly `N_THREADS * ACTIONS_PER_THREAD = 100 000`
//!    requests — proof that the channel-poll seam delivered every
//!    AT-thread send to the main thread without dropping any.
//!
//! A maker shipping a `Mutex<RuntimeQueue>` lock instead of a non-
//! blocking channel surfaces contention spikes well above 100µs (p99
//! assertion fails); a maker shipping `at_thread_send` as a silent
//! no-op surfaces a delivered-count mismatch (drained.len() == 0 vs
//! 100 000 expected). Either way the AT-thread non-blocking contract
//! is the load-bearing assertion.
//!
//! # Why RED on disk today
//!
//! `register_action_handler`, `ActionRequestRouter::at_thread_send`,
//! and `drain_pending_actions` all have `todo!("P4.4 main maker
//! implements")` bodies at
//! `crates/openapp-widget/src/accessibility_publish.rs`. The test's
//! first call (line ~117 below — `register_action_handler(handler)`)
//! panics on `todo!()` before any thread is spawned. The P4.4 main
//! maker turns this test green by wiring
//! `crossbeam_channel::unbounded::<accesskit::ActionRequest>` (or
//! equivalent) into the router and supplying the registered AT-thread
//! callback as `Box::new(move |req| { let _ = tx.send(req); })`.
//!
//! # Why this redesign — AP#18 fix1 BINDING
//!
//! Pre-fix1 (see `docs/build/impl/p4-4-diagnostics-foundation.md` §
//! Fix1 — 2026-05-17) the test body invoked `WindowAxState::new()`
//! 100 000 times across 10 threads, NOT the AT-thread channel-poll
//! seam its SEAM-TEST-TAXONOMY annotation claimed to pin. The cold
//! verifier's mutation-resistance step 6 found that reverting
//! `WindowAxState::new()` to a non-panicking empty struct turned the
//! test GREEN despite the channel-poll seam being absent — a MASKED
//! MECHANISM (AP#17 BINDING violation). Per the STAFF_GUIDE §4 AP#18
//! fix1 protocol (Class E #24 fix1 `42ab8f1` precedent), the redesign
//! routes the test body through the actual channel-poll seam
//! ([`register_action_handler`] / [`ActionRequestRouter::at_thread_send`]
//! / [`drain_pending_actions`]) so the mechanism witness binds to the
//! mechanism in the annotation string. Tests 1 + 3 were verifier-
//! confirmed structurally sound; only test 2 is redesigned.
//!
//! # Coverage taxonomy
//!
//! Cell: D3 × L8. Kind: `diagnostic`.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_widget::{drain_pending_actions, register_action_handler, ActionRequestRouter};

/// Threads to spawn — per spec line "10 threads × 10000 actions".
const N_THREADS: usize = 10;
/// Per-thread action-callback invocations.
const ACTIONS_PER_THREAD: usize = 10_000;
/// p99 latency bound — per ARCH §12.6 implicit + P4.4 spec
/// "≤ 100µs each".
const P99_BUDGET_NS: u64 = 100_000;
/// Total drained-action count contract: the channel-poll seam MUST
/// deliver every AT-thread send to the main thread.
const EXPECTED_TOTAL: usize = N_THREADS * ACTIONS_PER_THREAD;

/// Build a synthetic `accesskit::ActionRequest` whose fields exercise
/// the channel-send path. The exact `action` + `target` choices are
/// irrelevant to the seam contract (the seam is type-erased over
/// `ActionRequest`); the load-bearing property is that the AT thread
/// can construct + send 10 000 of these per thread without blocking.
fn synth_action_request(seq: u64) -> accesskit::ActionRequest {
    accesskit::ActionRequest {
        action: accesskit::Action::Click,
        // P4.11.1.1 (accesskit 0.23): `target` split into
        // `target_tree` + `target_node`.
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit::NodeId(seq),
        data: None,
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=diagnostic; mechanism=AT-thread invocations of ActionRequestRouter::at_thread_send (the production channel-send closure registered via register_action_handler / accesskit_macos::Adapter) deliver every request to main-thread drain_pending_actions without blocking — 10 threads × 10000 actions; total drained == 100000 AND p99 per-call latency ≤ 100µs (ARCH §12.6:4856-4862 + §13.3:5078)
#[test]
fn seam_p4_4_ax_at_thread_callback_is_nonblocking() {
    // Main-thread handler — invoked once per drained action by
    // `drain_pending_actions` in the production shape. The diagnostic
    // does NOT depend on the handler firing (the drained-vec length is
    // the load-bearing observation), but a real registration shape
    // still requires a closure. `Arc<AtomicU64>` is a Send + Sync
    // accumulator the closure can capture without leaning on dev-deps.
    let handler_invocations = Arc::new(AtomicU64::new(0));
    let handler_invocations_for_closure = Arc::clone(&handler_invocations);
    let main_thread_handler = move |_req: openapp_widget::AxActionRequest| {
        handler_invocations_for_closure.fetch_add(1, Ordering::Relaxed);
    };

    // Install the main-thread handler. Today this hits
    // `todo!("P4.4 main maker implements")` inside
    // `register_action_handler` and the test panics here — the
    // RED-on-disk shape. Mutation B (revert `register_action_handler`
    // to `ActionRequestRouter { _skeleton_placeholder: () }`) makes the
    // call succeed but the channel-poll seam is absent, so the
    // post-drain assertion fails on `drained.len() == 0 vs 100000`.
    let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(main_thread_handler));

    // Spawn 10 AT-thread workers. Each thread plays the role of the
    // platform's AX thread (a non-main OS thread inside
    // `accesskit_macos`) invoking the registered Box-closure
    // ACTIONS_PER_THREAD times. The Box-closure in production is the
    // `at_thread_send`-equivalent — a non-blocking channel send.
    let mut handles = Vec::with_capacity(N_THREADS);
    for thread_idx in 0..N_THREADS {
        let router = Arc::clone(&router);
        let h = thread::spawn(move || -> Vec<Duration> {
            // Per-call latency samples for the p99 computation. The
            // diagnostic's non-blocking contract is "every AT-thread
            // call returns in ≤ 100µs at p99"; a `Mutex<Queue>`-backed
            // seam stalls under 100k actions/sec / 10 threads and
            // breaches this budget.
            let mut samples = Vec::with_capacity(ACTIONS_PER_THREAD);
            for action_idx in 0..ACTIONS_PER_THREAD {
                let seq =
                    (thread_idx as u64) * (ACTIONS_PER_THREAD as u64) + (action_idx as u64) + 1;
                let req = synth_action_request(seq);
                let t0 = Instant::now();
                // *** LOAD-BEARING CALL ***
                // `at_thread_send` is the channel-send seam: production
                // wires `Box::new(move |req| { let _ = tx.send(req); })`
                // here. Today the skeleton body is `todo!()` so this
                // panics on the first iteration of every thread; once
                // the main maker lands the channel, this becomes the
                // p99-instrumented hot path.
                router.at_thread_send(req);
                samples.push(t0.elapsed());
            }
            samples
        });
        handles.push(h);
    }

    // Drain every AT-thread worker; record panic count so the
    // assertion path surfaces a clear "AT thread panicked" diagnostic
    // before the channel-drain + p99 computation runs.
    let panicked_threads = AtomicU64::new(0);
    let mut all_samples: Vec<Duration> = Vec::with_capacity(EXPECTED_TOTAL);
    for h in handles {
        match h.join() {
            Ok(samples) => all_samples.extend(samples),
            Err(_) => {
                panicked_threads.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    // Assertion #1 — no AT thread panicked while calling
    // `at_thread_send`. RED-on-disk shape today: every thread panics
    // inside the `todo!()` body and this assertion fires with
    // panicked_threads == N_THREADS.
    assert_eq!(
        panicked_threads.load(Ordering::SeqCst),
        0,
        "every AT thread spawn must NOT panic inside \
         `ActionRequestRouter::at_thread_send`; today the skeleton hits \
         `todo!(\"P4.4 main maker implements\")`, which the P4.4 main maker \
         replaces with a non-blocking channel-send \
         (ARCH §12.6:4856-4862 + §13.3:5078)"
    );

    // Main-thread drain — production step 1 of frame N+1 per
    // ARCH §12.6:4858. The drained vec MUST contain every AT-thread
    // send.
    let drained = drain_pending_actions(&router);

    // Assertion #2 — delivered count: the channel-poll seam delivered
    // every AT-thread `at_thread_send` to the main thread. This is the
    // mutation-resistance load-bearing assertion: a no-op
    // `register_action_handler` (mutation B) returns drained.len() ==
    // 0; reverting `WindowAxState::new()` to non-panicking (mutation A)
    // does not affect this assertion because the test never calls
    // `WindowAxState::new()`.
    assert_eq!(
        drained.len(),
        EXPECTED_TOTAL,
        "channel-poll seam must deliver every AT-thread `at_thread_send` \
         to main-thread `drain_pending_actions` — expected {} drained \
         actions across 10 threads × 10000 sends, got {} (ARCH §12.6:4858 \
         + §13.3:5078 channel-poll contract; a no-op `register_action_handler` \
         drops every send)",
        EXPECTED_TOTAL,
        drained.len()
    );

    // Assertion #3 — p99 AT-thread per-call latency ≤ 100µs. A
    // `Mutex<RuntimeQueue>`-backed seam stalls under 100k actions/sec
    // across 10 threads and breaches this budget; a non-blocking
    // channel send does not.
    assert_eq!(
        all_samples.len(),
        EXPECTED_TOTAL,
        "expected {} latency samples (10 threads × 10000 sends), got {}",
        EXPECTED_TOTAL,
        all_samples.len()
    );
    let mut sorted = all_samples;
    sorted.sort();
    let p99_idx = (sorted.len() * 99) / 100;
    let p99 = sorted[p99_idx];
    assert!(
        p99.as_nanos() as u64 <= P99_BUDGET_NS,
        "p99 AT-thread `at_thread_send` latency exceeded {}ns budget — got {}ns \
         over {} samples; a `Mutex<RuntimeQueue>`-backed seam stalls under 100k \
         actions/sec across 10 threads (ARCH §12.6:4856-4862 channel-poll \
         contract)",
        P99_BUDGET_NS,
        p99.as_nanos(),
        sorted.len()
    );
}
