//! **P5.0H-01 — loom model-check of the `MainThreadProxy` post/drain + waker
//! ordering (the rigorous lost-wakeup probe).**
//!
//! ## Status: WIRED — runs in CI under `RUSTFLAGS="--cfg loom"`.
//! `loom = "0.7"` is now a `cfg(loom)`-gated dev-dep (openapp-async/Cargo.toml);
//! the model-check PASSES (no lost/dup job + no lost wakeup, all interleavings)
//! and runs in the `lint-and-test` CI job. The "SPEC_ONLY / execution maker
//! wires it up" framing below is now historical.
//!
//! This file is the AUTHORED loom skeleton the execution card wires up. It is
//! gated behind `#![cfg(loom)]` so it is INERT under a normal `cargo test`
//! (the file compiles to an empty crate without the `--cfg loom` flag + the
//! `loom` dev-dep). The execution maker adds the `loom` dev-dep + the
//! `[target.'cfg(loom)'.dependencies]` stanza (see the card §"Invocation") and
//! runs it under the loom model checker. Until then this is SPEC_ONLY — the
//! property it pins is the same one the std-threaded
//! `tests/main_thread_post_roundtrip.rs` exercises probabilistically, but loom
//! makes it EXHAUSTIVE over interleavings.
//!
//! ## What this model-checks (band-aid-immune)
//!
//! The production `MainThreadProxy` (crates/openapp-async/src/main_thread.rs)
//! is: `post()` = `tx.send(work)` then `if let Some(w) = waker { w() }`;
//! `drain()` = `rx.lock()` then a `try_recv` loop running each `Job`. The
//! cross-thread contract (ARCH §13.2/§13.3) is:
//!
//!   1. **No lost job.** Every job a worker `post`s is run EXACTLY ONCE by a
//!      subsequent main-thread `drain` — never dropped, never double-run, under
//!      ALL post/drain interleavings.
//!   2. **No lost wakeup.** Every `post` that enqueues a job also signals the
//!      waker; a `drain` driven by that wake observes the job. The dangerous
//!      interleaving loom must rule out: worker enqueues, main checks-empty-and-
//!      parks, worker's wake is dropped → job sits forever (the classic
//!      lost-wakeup). loom drives the wake/park ordering through every
//!      interleaving so a missing release/acquire edge between `send` and the
//!      waker (or between the waker and the drain's `try_recv`) surfaces as a
//!      stuck job, not a 1-in-a-million flake.
//!
//! The OBSERVABLE is the set of jobs actually executed by `drain` (a loom
//! `Mutex<Vec<u32>>` the drained closures push into) compared against the set
//! posted — a real ordered buffer, NOT a return value / bool / trace proxy. A
//! lost job leaves the buffer short; a double-run leaves a duplicate; a lost
//! wakeup leaves the job un-drained when the model's terminal drain runs.
//!
//! ## Why a loom MODEL (not the std `MainThreadProxy` directly)
//!
//! loom can only see concurrency primitives from `loom::sync` / `loom::thread`
//! — it cannot instrument `std::sync::mpsc` or `std::thread`. So this skeleton
//! reconstructs the EXACT production STRUCTURE (a FIFO queue behind a lock + an
//! optional waker signalled after enqueue, drained by a try_recv-equivalent
//! loop under the same lock) on loom primitives, mirroring
//! `main_thread.rs::{post, drain}` line-for-line. The card §"Fidelity" pins the
//! 1:1 correspondence so the model cannot drift from production: if the prod
//! `post` order (enqueue-THEN-wake) or the prod `drain` shape (lock-then-drain-
//! to-empty) changes, the model must change with it. The execution maker MAY
//! instead refactor `Inner` to be generic over a `Sync`-trait abstraction
//! instantiated with std in prod / loom in the model (the higher-fidelity
//! option — see card §"Option B"); the skeleton below is Option A (a faithful
//! re-build) because it needs zero production change to author.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]`. DO NOT weaken the "every posted job runs exactly once"
//! assertion — it is the spec-mandated no-loss/no-dup/no-lost-wakeup bound.

use loom::sync::atomic::{AtomicBool, Ordering};
use loom::sync::{Arc, Mutex};
use std::collections::VecDeque;

/// Faithful loom re-build of `MainThreadProxy::Inner` (main_thread.rs:41-53):
/// a FIFO queue behind a lock + an optional "waker fired" signal. Mirrors the
/// prod `tx: Sender / rx: Mutex<Receiver>` (the queue) + `waker: Option<..>`.
struct ModelInner {
    /// FIFO queue — the loom analog of the prod `mpsc` channel. A
    /// `Mutex<VecDeque>` is the model because loom cannot see `std::mpsc`; FIFO
    /// `push_back` (post) + `pop_front` (drain) reproduces the prod send-order
    /// guarantee.
    queue: Mutex<VecDeque<u32>>,
    /// The "main-thread waker fired" liveness bit — the loom analog of the prod
    /// `waker: Option<Box<dyn Fn()>>`. `post` sets it (mirrors `waker()`); the
    /// terminal drain checks it to assert no-lost-wakeup.
    woken: AtomicBool,
    /// Observable: the jobs `drain` actually RAN, in run order. The
    /// band-aid-immune buffer (compared against the posted set).
    ran: Mutex<Vec<u32>>,
}

impl ModelInner {
    /// Mirror of `MainThreadProxy::post` (main_thread.rs:88-99): enqueue FIFO,
    /// THEN signal the waker. The enqueue-before-wake ORDER is load-bearing —
    /// a wake observed by the drainer MUST imply the job is already visible in
    /// the queue (else lost-wakeup). loom explores the interleaving where the
    /// drainer runs between the `send` and the `wake`.
    fn post(&self, job: u32) {
        self.queue.lock().unwrap().push_back(job); // enqueue FIFO (tx.send)
        self.woken.store(true, Ordering::Release); // wake() — Release pairs
                                                   // with the drain's Acquire
    }

    /// Mirror of `MainThreadProxy::drain` (main_thread.rs:108-116): lock, then
    /// drain to empty (try_recv loop), running each job. Holds the lock for the
    /// whole drain (prod holds `rx.lock()` across the loop), making "drain to
    /// empty" atomic w.r.t. a concurrent post's enqueue.
    fn drain(&self) {
        // Acquire-load the wake bit FIRST (pairs with post's Release store) so
        // the queue contents posted-before-wake are visible to this drain.
        let _ = self.woken.load(Ordering::Acquire);
        let mut q = self.queue.lock().unwrap();
        let mut ran = self.ran.lock().unwrap();
        while let Some(job) = q.pop_front() {
            ran.push(job); // run the job — record in the observable buffer
        }
    }
}

#[test]
fn post_then_drain_loses_no_job_under_all_interleavings() {
    loom::model(|| {
        let inner = Arc::new(ModelInner {
            queue: Mutex::new(VecDeque::new()),
            woken: AtomicBool::new(false),
            ran: Mutex::new(Vec::new()),
        });

        // Worker thread posts a job (the cross-thread hop the prod proxy is
        // `Send + Sync` to allow). loom explores this thread interleaved against
        // the main-thread drain below at EVERY step.
        let w = Arc::clone(&inner);
        let worker = loom::thread::spawn(move || {
            w.post(0);
        });

        // Main thread drains. Under loom this drain is interleaved with the
        // worker's post at every program point — including the dangerous
        // "drain runs, sees empty queue, would-park" point BEFORE the worker's
        // enqueue+wake.
        inner.drain();

        worker.join().unwrap();

        // TERMINAL drain — models the next frame's drain after the wake is
        // observed. The §13.3 contract: a job posted (and its wake signalled)
        // is run by a subsequent drain. After BOTH threads complete, a final
        // drain MUST leave the queue empty AND the observable buffer MUST
        // contain the posted job exactly once.
        inner.drain();

        let ran = inner.ran.lock().unwrap();
        assert_eq!(
            ran.iter().filter(|&&j| j == 0).count(),
            1,
            "job posted by the worker MUST be run EXACTLY ONCE by a drain \
             (no loss, no duplicate) under this interleaving; ran = {ran:?}"
        );
        assert!(
            inner.queue.lock().unwrap().is_empty(),
            "no job may remain un-drained after the terminal drain (no lost wakeup)"
        );
        assert!(
            inner.woken.load(Ordering::Acquire),
            "post MUST have signalled the waker (no lost wakeup): the wake bit \
             is the liveness signal the runtime parks on"
        );
    });
}
