//! ════════════════════════════════════════════════════════════════════
//! PROVE-IT RED WITNESS — bug #12 [P3]
//! `ActionRequestRouter::pending` AtomicUsize UNDERFLOWS to `usize::MAX`
//! under the off-thread `at_thread_send` / main-thread
//! `drain_pending_actions` race.
//! ════════════════════════════════════════════════════════════════════
//!
//! ── The defect (crates/openapp-widget/src/accessibility_publish.rs) ──
//!
//! `at_thread_send` (909-910) does two NON-atomic steps in this order:
//!
//! ```ignore
//! if self.sender.send(req).is_ok() {     // (1) item visible to try_iter NOW
//!     self.pending.fetch_add(1, Release); // (2) counter bumped LATER
//! }
//! ```
//!
//! `drain_pending_actions` (1008-1021) does:
//!
//! ```ignore
//! let drained: Vec<_> = receiver.try_iter().collect();        // collects len items
//! if !drained.is_empty() {
//!     router.pending.fetch_sub(drained.len(), Release);       // subtracts len
//! }
//! ```
//!
//! `std::sync::mpsc::Sender::send` makes the item visible to a concurrent
//! `Receiver::try_iter` the instant step (1) returns — BEFORE step (2)'s
//! `fetch_add` has executed. So a main-thread drain interleaving between
//! (1) and (2) on an off-thread send COLLECTS that item (so `drained.len()`
//! counts it) while `pending` has NOT yet been incremented for it.
//! `fetch_sub(drained.len())` then subtracts MORE than was ever added →
//! the unsigned `pending` wraps below zero to ≈ `usize::MAX`. The lagging
//! `fetch_add` brings it to ≈ `usize::MAX` + 1 (still astronomically huge),
//! and the corruption is PERMANENT: every subsequent balanced add/sub keeps
//! the counter enormous, so `has_pending_actions()` (`load(Acquire) != 0`,
//! line 926) returns `true` FOREVER — a spurious, unkillable wake on an
//! otherwise-idle window.
//!
//! ── Realistic trigger (exactly the production shape) ─────────────────
//!
//! This is precisely the off-thread/main-thread split ARCH §12.6:4856-4862
//! describes: the platform's AX thread invokes `at_thread_send` (the
//! `accesskit_macos` `ForwardingActionHandler` closure), while the main
//! thread drains once per frame via `drain_pending_actions`. The rustdoc
//! at `drain_pending_actions` lines 1010-1018 EXPLICITLY anticipates "an
//! `at_thread_send` racing this drain — possible on Windows where
//! `do_action` may arrive off the window thread" — so an off-thread send
//! concurrent with a main-thread drain is a documented, supported,
//! production interleaving, not a contrived one. We drive ONLY the public
//! API (`register_action_handler` → `Arc<ActionRequestRouter>` →
//! `at_thread_send` from a spawned thread + `drain_pending_actions` /
//! `has_pending_actions` on this thread); we never poke the private counter
//! or call the racy line directly.
//!
//! ── What we assert (band-aid-immune, post-fix-correct) ───────────────
//!
//! After the off-thread sender has issued ALL N sends AND this thread has
//! drained the channel until empty, the TRUE number of outstanding actions
//! is ZERO (everything sent has been drained). A correct counter therefore
//! reads back to 0, so `has_pending_actions()` MUST be `false`. We assert
//! exactly that. We do NOT read the raw `pending` value (it is private) —
//! we observe the user-visible CONSEQUENCE (`has_pending_actions()`), which
//! is the spurious-wake predicate the bug report names.
//!
//! ── Predicted origin/main outcome: RED ───────────────────────────────
//!
//! On buggy origin/main the concurrent send/drain loop hits the
//! (1)→drain→(2) window at least once across its many iterations; that one
//! over-subtraction wraps `pending` to ≈ `usize::MAX` permanently, so the
//! final `has_pending_actions()` returns `true` and the assertion FAILS
//! with the diagnostic below. (The fix — order the `fetch_add` BEFORE the
//! `send`, or otherwise make enqueue+count atomic — makes the counter
//! balance to 0 and the test passes.)
//!
//! ── Why this is NOT a tautology ──────────────────────────────────────
//!
//! On a CORRECT implementation the assertion passes trivially: every send
//! is counted, every drain subtracts exactly what it removed, the counter
//! returns to 0, `has_pending_actions()` is `false`. The test fails ONLY
//! because the buggy ordering lets a drain subtract an item the counter has
//! not yet recorded. The post-quiesce "all drained ⇒ not pending" invariant
//! is the genuine spec contract, asserted positively — not an inverted or
//! contrived predicate.
//!
//! ── Honesty note on determinism ──────────────────────────────────────
//!
//! This is a data race, so the RED is PROBABILISTIC, not bit-deterministic:
//! the trigger needs a drain to land inside the tiny send→fetch_add window
//! at least once. We make that overwhelmingly likely (not certain) by
//! running a long, tightly-interleaved concurrent loop (`N_SENDS`
//! off-thread sends against a continuous main-thread drain spin), repeated
//! over `ROUNDS` independent rounds — a single hit in ANY round permanently
//! corrupts the counter and reds the test. On real multi-core hardware the
//! window is hit readily. A residual (small) chance of a false PASS on
//! buggy main exists; a false FAIL on correct code does not (see tautology
//! note). If this ever flakes GREEN on buggy main, that is a scheduling
//! artifact, NOT an exoneration.
//!
//! ── Coverage taxonomy ────────────────────────────────────────────────
//! Cell: D3 × L8. Kind: prove-it race witness.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use openapp_widget::{drain_pending_actions, register_action_handler, ActionRequestRouter};

/// Off-thread sends issued per round. Large enough that the main-thread
/// drain spin is virtually guaranteed to interleave inside the
/// `send`→`fetch_add` window at least once on real hardware.
const N_SENDS: u64 = 200_000;
/// Independent rounds. A single over-subtraction in ANY round permanently
/// corrupts the shared counter, so more rounds only raise the hit
/// probability; we keep this modest to bound wall-clock.
const ROUNDS: u32 = 8;

/// A synthetic `accesskit::ActionRequest` — the exact shape the production
/// AT-thread closure forwards. Field choices are irrelevant to the counter
/// race (the seam is type-erased over `ActionRequest`); the load-bearing
/// property is that an off-thread `at_thread_send` enqueues it via
/// `Sender::send` then `fetch_add`s as two separate steps.
fn synth_action_request(seq: u64) -> accesskit::ActionRequest {
    accesskit::ActionRequest {
        action: accesskit::Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit::NodeId(seq),
        data: None,
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=prove-it; mechanism=an off-thread sequence of public ActionRequestRouter::at_thread_send calls concurrent with main-thread drain_pending_actions hits the send→fetch_add window so a drain over-subtracts ActionRequestRouter::pending, wrapping it below zero to ≈usize::MAX; after the sender finishes and the channel is fully drained the TRUE outstanding count is 0 so has_pending_actions() MUST be false — buggy origin/main returns true (permanent underflow corruption ⇒ spurious wake) per accessibility_publish.rs:909-910 vs :1008-1021
#[test]
fn pending_counter_never_underflows_under_off_thread_send_drain_race() {
    // One router shared across the off-thread sender and the main-thread
    // drainer, exactly as production shares `Arc<ActionRequestRouter>`
    // between the `accesskit_macos` AT-thread closure and the per-window
    // `Runtime::tick` step-1a drain. The handler is a no-op: this witness
    // is about the COUNTER, not handler dispatch.
    let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));

    for round in 0..ROUNDS {
        // Signals the drainer to stop once the sender has issued every send.
        let sender_done = Arc::new(AtomicBool::new(false));

        // ── Off-thread sender: plays the platform AX thread. Issues N_SENDS
        //    `at_thread_send` calls (each = Sender::send then a SEPARATE
        //    fetch_add) as fast as it can, then flips `sender_done`. ───────
        let sender_router = Arc::clone(&router);
        let sender_flag = Arc::clone(&sender_done);
        let sender = thread::spawn(move || {
            for i in 0..N_SENDS {
                let seq = (round as u64) * N_SENDS + i + 1;
                // *** GENUINE PRODUCTION ENTRY POINT ***
                // The non-atomic send-then-fetch_add whose window the
                // main-thread drain below races into.
                sender_router.at_thread_send(synth_action_request(seq));
            }
            sender_flag.store(true, Ordering::Release);
        });

        // ── Main-thread drainer: spins `drain_pending_actions` (the exact
        //    per-frame step-1a call) continuously while the sender runs. Each
        //    drain's `try_iter().collect()` can scoop an item whose
        //    `fetch_add` has not landed yet → `fetch_sub(len)` over-subtracts
        //    → `pending` wraps under zero. Keep draining until the sender is
        //    done AND a final drain comes back empty, so by the time we stop,
        //    every sent item HAS been removed from the channel. ─────────────
        loop {
            let _drained = drain_pending_actions(&router);
            if sender_done.load(Ordering::Acquire) {
                // Sender finished issuing. Drain once more to clear anything
                // enqueued just before it stopped; if that came back empty we
                // have provably removed every item this round produced.
                if drain_pending_actions(&router).is_empty() {
                    break;
                }
            }
        }

        sender.join().expect("off-thread AX sender must not panic");

        // Belt-and-suspenders: drain to a fixed point so the channel is
        // unambiguously empty before the invariant check (covers any item
        // sent in the gap between the last in-loop drain and the join).
        while !drain_pending_actions(&router).is_empty() {}

        // ── THE INVARIANT ────────────────────────────────────────────────
        // The sender issued exactly N_SENDS sends this round; we have drained
        // the channel to empty. The TRUE number of outstanding (queued-but-
        // not-drained) actions is therefore ZERO. A correct `pending` counter
        // reads back to 0, so `has_pending_actions()` MUST be `false`.
        //
        // RED on origin/main: a drain that scooped an item before its
        // `fetch_add` over-subtracted, wrapping `pending` to ≈ usize::MAX;
        // that corruption is permanent, so this reads `true`. The failure
        // mode is a spurious, unkillable `about_to_wait` wake on an idle
        // window (bug #12's named consequence).
        assert!(
            !router.has_pending_actions(),
            "bug #12 (accessibility_publish.rs:909-910 vs :1008-1021): after \
             the off-thread sender issued {N_SENDS} `at_thread_send` calls in \
             round {round} and the main thread drained the channel to empty, \
             ZERO actions remain queued — so `has_pending_actions()` MUST be \
             `false`. It returned `true`, meaning the `pending` AtomicUsize \
             underflowed below zero (to ≈ usize::MAX) when a `drain_pending_\
             actions` `try_iter().collect()` scooped an item BEFORE that send's \
             `fetch_add(1)` landed, so `fetch_sub(drained.len())` over-\
             subtracted. The corruption is permanent: the wake predicate now \
             reports a phantom pending action forever, spuriously waking an \
             idle window every quiescence. FIX: make enqueue+count atomic \
             w.r.t. the drain (e.g. `fetch_add` BEFORE `send`, or `store(0)` \
             on drain), so the counter can never be subtracted below the \
             number actually added."
        );
    }
}
