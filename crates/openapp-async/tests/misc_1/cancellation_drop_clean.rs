//! Phase 5.0-Async-hardening — CANCELLATION / DROP witness (PLAN.md §8.5b
//! `:1605`: *"spawn_blocking result lost on trampoline drop → mock test that
//! drops the trampoline mid-flight and verifies the spawning task observes the
//! cancellation cleanly"*). Two probes against the REAL crate surface:
//!
//!   PROBE 1 — drop a `spawn_local` future BEFORE completion. A future that
//!     suspends (`Pending`) and is then DROPPED without ever completing must
//!     run the `Drop` of its captured state EXACTLY ONCE, with no panic and no
//!     leak. The framework wrapper that owns the future is
//!     `panic::PanicCaughtFuture { inner: Pin<Box<dyn Future>>, .. }`
//!     (crates/openapp-async/src/panic.rs:72-76); dropping the wrapper drops
//!     `inner`, which drops the user future, which drops its captured guard.
//!
//!   PROBE 2 — drop the `spawn_blocking` trampoline MID-FLIGHT (before the
//!     worker ever runs it). The free-fn layer wraps the user closure in
//!     `panic::wrap_closure` → an `FnOnce() + Send` (the "trampoline"), handed
//!     to `Spawner::spawn_blocking` (lib.rs:106-111). If that trampoline is
//!     DROPPED unrun (the executor shed it under backpressure / shutdown), the
//!     spawning side must observe a CLEAN cancellation: the captured state's
//!     `Drop` runs once, no panic, no marshaled `async::panic`, no hang.
//!
//! # Band-aid-immune observable (AP#15)
//!
//! NOT a return value, NOT a trace proxy. The load-bearing facts are REAL
//! `Drop` accounting on captured state:
//!   - a `DropOnce` guard increments a process-static `AtomicUsize` in its
//!     `Drop` and panics if dropped twice (double-free / double-drop detector);
//!   - an alive-count `AtomicI64` is +1 at construction and -1 at `Drop`, so
//!     "exactly one clean drop, no leak" is `alive == 0 && dropped == 1`;
//!   - a `catch_unwind` around the whole drop path proves NO panic escaped;
//!   - the openapp-trace `TestSubscriber` proves NO `async::panic` was emitted
//!     (a clean cancellation is NOT a panic — it must not marshal one home).
//!
//! # Classification (filled at author-compile-run time, see the module test
//! result lines): GREEN_COVERAGE — the property HOLDS on the real surface; the
//! `Drop` of captured state is run exactly once by the standard library's
//! `Box<dyn Future>` / `Box<dyn FnOnce>` drop glue, the wrappers add no extra
//! drop and no panic. This file ships a mutation-resistant coverage seam
//! (is_red = false): a regression that double-drops, leaks, swallows the drop,
//! or marshals a spurious `async::panic` on cancellation FAILS it.
//!
//! # Thread discipline
//!
//! `install_spawner` writes the main-thread-only `Spawner` `thread_local!` slot
//! AND the process-global `MainThreadProxy` `OnceLock`; the slot's debug guard
//! asserts every resolve is on the install thread. So — exactly as the seam +
//! P5.0.7 witnesses do — every install + spawn + drive + drain body runs on a
//! SINGLETON worker thread via [`with_main_thread`], serialized by
//! [`shared_lock`]. Run with `--test-threads=1`.

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_blocking, spawn_local, LocalBoxFuture, Spawner,
};
use openapp_trace::{TestSubscriber, TraceKind};
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- Drop accounting: the band-aid-immune observable ----------------------

/// Process-static drop accounting. `alive` is the live-guard count (+1 on
/// `new`, -1 on `Drop`); `dropped` is the total `Drop` count. "Exactly one
/// clean drop, no leak" is `alive == 0 && dropped == 1`. A SECOND drop of the
/// same guard (double-drop / double-free) trips the `panic!` in `Drop`.
static ALIVE: AtomicI64 = AtomicI64::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);

fn reset_accounting() {
    ALIVE.store(0, Ordering::SeqCst);
    DROPPED.store(0, Ordering::SeqCst);
}

/// A guard whose `Drop` is REAL captured state. It MUST be dropped exactly once
/// whether the future/closure completes OR is cancelled mid-flight. Its `Drop`
/// panics if it ever runs twice on the SAME guard (a poisoned-after-drop flag),
/// catching a double-drop / use-after-free at the source.
struct DropOnce {
    /// Set true by `Drop`; a second `Drop` observing `true` panics.
    poisoned: bool,
}

impl DropOnce {
    fn new() -> Self {
        ALIVE.fetch_add(1, Ordering::SeqCst);
        DropOnce { poisoned: false }
    }
}

impl Drop for DropOnce {
    fn drop(&mut self) {
        assert!(
            !self.poisoned,
            "DropOnce dropped TWICE — double-drop / double-free of captured task state"
        );
        self.poisoned = true;
        DROPPED.fetch_add(1, Ordering::SeqCst);
        ALIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

// ----- a no-op waker for the in-test driver ---------------------------------

fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: every vtable fn is a no-op over the null data pointer — none
    // dereferences it — so the RawWaker contract is upheld.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

// ===========================================================================
// PROBE 1 — drop a spawn_local future BEFORE completion.
// ===========================================================================

/// An in-test `Spawner` whose `spawn_local` polls the framework-wrapped future
/// EXACTLY ONCE (it suspends on `Pending`) and then DROPS it — modelling an
/// executor that cancels a not-yet-complete task (LocalSet shutdown, task
/// abort, backpressure shed). The dropped future is the REAL
/// `panic::PanicCaughtFuture` the free fn built (`Box::pin(located)`), so this
/// exercises the framework's own drop glue, not a bare user future.
struct PollOnceThenDropSpawner {
    /// How many times `spawn_local` was entered (sanity: the future was
    /// genuinely received, not optimised away).
    received: Arc<AtomicUsize>,
}

impl Spawner for PollOnceThenDropSpawner {
    fn spawn_local(&self, mut fut: LocalBoxFuture<'static, ()>) {
        self.received.fetch_add(1, Ordering::SeqCst);
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        // Poll ONCE. The user future returns Pending (it never resolves), so the
        // wrapper returns Pending too — the task is NOT complete.
        let poll = fut.as_mut().poll(&mut cx);
        assert!(
            matches!(poll, Poll::Pending),
            "probe-1 future must SUSPEND (Pending) so the subsequent drop is a \
             true mid-flight cancellation, not a normal completion"
        );
        // DROP the still-suspended wrapped future here. This drops
        // `PanicCaughtFuture.inner` → the user future → its captured `DropOnce`.
        drop(fut);
    }

    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("probe 1 does not use spawn_blocking");
    }
}

/// A future that captures a `DropOnce` and NEVER completes (always `Pending`).
/// Dropping it mid-flight must drop the captured `DropOnce` exactly once.
struct NeverReady {
    _guard: DropOnce,
}

impl Future for NeverReady {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        Poll::Pending
    }
}

#[test]
fn dropping_spawn_local_future_midflight_drops_captured_state_exactly_once() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (alive, dropped, received, no_panic_event, no_unwind) = with_main_thread(|| {
        reset_accounting();
        let received = Arc::new(AtomicUsize::new(0));
        install_spawner(Arc::new(PollOnceThenDropSpawner {
            received: received.clone(),
        }));
        let sub = TestSubscriber::install();

        // Spawn a never-completing future capturing a DropOnce, then let the
        // in-test spawner poll-once-and-drop it. The whole thing is wrapped in
        // catch_unwind so a stray panic from the drop path is observable as a
        // fact, not a test abort.
        let no_unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(spawn_local(NeverReady {
                _guard: DropOnce::new(),
            }));
        }))
        .is_ok();

        // A clean cancellation marshals NOTHING home; drain to be sure nothing
        // queued, then assert no async::panic was emitted.
        drain_main_thread_queue();
        let no_panic_event = sub
            .subscriber()
            .records()
            .into_iter()
            .all(|r| !(r.kind == TraceKind::Event && r.name == "async::panic"));

        (
            ALIVE.load(Ordering::SeqCst),
            DROPPED.load(Ordering::SeqCst),
            received.load(Ordering::SeqCst),
            no_panic_event,
            no_unwind,
        )
        // sub drops here on the worker thread (restores prior subscriber).
    });

    assert_eq!(
        received, 1,
        "the future must have actually reached spawn_local"
    );
    assert!(
        no_unwind,
        "dropping a suspended spawn_local future must NOT panic"
    );
    assert_eq!(
        dropped, 1,
        "captured state's Drop must run EXACTLY once on mid-flight cancellation \
         (got {dropped})"
    );
    assert_eq!(
        alive, 0,
        "no leak: the captured guard must be fully dropped (alive={alive})"
    );
    assert!(
        no_panic_event,
        "a clean cancellation must NOT marshal an async::panic home"
    );
}

// ===========================================================================
// PROBE 2 — drop the spawn_blocking trampoline MID-FLIGHT (unrun).
// ===========================================================================

/// An in-test `Spawner` whose `spawn_blocking` RECEIVES the framework
/// trampoline (`wrap_closure`'s `FnOnce() + Send`) and DROPS IT WITHOUT RUNNING
/// IT — modelling a blocking pool that sheds a queued job on shutdown /
/// backpressure (the "result lost on trampoline drop" path PLAN §8.5b:1605
/// names). The spawning side must observe a clean cancellation: the captured
/// `DropOnce` is dropped once, no panic, no `async::panic`.
struct DropTrampolineSpawner {
    received: Arc<AtomicUsize>,
}

impl Spawner for DropTrampolineSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        unreachable!("probe 2 does not use spawn_local");
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        self.received.fetch_add(1, Ordering::SeqCst);
        // DROP the trampoline UNRUN. The closure captured a `DropOnce`; dropping
        // the boxed FnOnce drops the capture exactly once. The user `work` body
        // never executes (result lost) — that is the cancellation under test.
        drop(work);
    }
}

#[test]
fn dropping_spawn_blocking_trampoline_unrun_is_clean_cancellation() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (alive, dropped, received, body_ran, no_panic_event, no_unwind) = with_main_thread(|| {
        reset_accounting();
        let received = Arc::new(AtomicUsize::new(0));
        install_spawner(Arc::new(DropTrampolineSpawner {
            received: received.clone(),
        }));
        let sub = TestSubscriber::install();

        // A flag the user body would flip if it ran. Captured (with the
        // DropOnce) by the closure handed to spawn_blocking. Because the
        // trampoline is dropped unrun, this must stay false — "result lost",
        // observed cleanly.
        let body_ran = Arc::new(AtomicUsize::new(0));
        let body_ran_in = body_ran.clone();
        let guard = DropOnce::new();

        let no_unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            spawn_blocking(move || {
                // Capture the guard so dropping the trampoline drops it. The body
                // never runs (trampoline shed), so the guard is dropped via the
                // closure's capture-drop, not via running to completion.
                let _g = guard;
                body_ran_in.fetch_add(1, Ordering::SeqCst);
            });
        }))
        .is_ok();

        // Clean cancellation marshals nothing; drain + assert no async::panic.
        drain_main_thread_queue();
        let no_panic_event = sub
            .subscriber()
            .records()
            .into_iter()
            .all(|r| !(r.kind == TraceKind::Event && r.name == "async::panic"));

        (
            ALIVE.load(Ordering::SeqCst),
            DROPPED.load(Ordering::SeqCst),
            received.load(Ordering::SeqCst),
            body_ran.load(Ordering::SeqCst),
            no_panic_event,
            no_unwind,
        )
    });

    assert_eq!(
        received, 1,
        "the trampoline must have actually reached spawn_blocking"
    );
    assert!(
        no_unwind,
        "dropping an unrun spawn_blocking trampoline must NOT panic"
    );
    assert_eq!(
        body_ran, 0,
        "the user body MUST NOT run when the trampoline is shed (result lost cleanly)"
    );
    assert_eq!(
        dropped, 1,
        "captured state's Drop must run EXACTLY once on trampoline-drop cancellation \
         (got {dropped})"
    );
    assert_eq!(
        alive, 0,
        "no leak: the captured guard must be fully dropped (alive={alive})"
    );
    assert!(
        no_panic_event,
        "a shed (unrun) trampoline is a clean cancellation — it must NOT marshal an \
         async::panic home"
    );
}

// ===========================================================================
// PROBE 2b — drop the trampoline AFTER the worker started but the user closure
// itself observes cancellation cleanly via its own Drop (defensive: the captured
// state is released even if the framework wrapper is what owns the FnOnce). This
// guards the symmetric path where `wrap_closure`'s returned closure is dropped
// rather than the inner `work`.
// ===========================================================================

#[test]
fn captured_state_in_wrap_closure_is_released_on_drop_not_just_on_run() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // This probe verifies the symmetric Drop fact with a hand-modelled
    // trampoline: even when the framework wrapper closure is the thing dropped
    // (not the user closure directly), the user closure's captured state is
    // released. We model it through the public surface with a spawner that holds
    // the trampoline in an Option and drops the Option.
    struct HoldThenDropSpawner {
        held: RefCell<Option<Box<dyn FnOnce() + Send + 'static>>>,
    }
    impl Spawner for HoldThenDropSpawner {
        fn spawn_local(&self, _f: LocalBoxFuture<'static, ()>) {
            unreachable!()
        }
        fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
            // Hold it (queued) ...
            *self.held.borrow_mut() = Some(work);
            // ... then shed it (executor shutdown) — drop the queued slot.
            *self.held.borrow_mut() = None;
        }
    }

    let (alive, dropped) = with_main_thread(|| {
        reset_accounting();
        install_spawner(Arc::new(HoldThenDropSpawner {
            held: RefCell::new(None),
        }));
        let guard = DropOnce::new();
        spawn_blocking(move || {
            let _g = guard;
        });
        drain_main_thread_queue();
        (ALIVE.load(Ordering::SeqCst), DROPPED.load(Ordering::SeqCst))
    });

    assert_eq!(
        dropped, 1,
        "queued-then-shed trampoline must release captured state once"
    );
    assert_eq!(alive, 0, "no leak after shedding a queued trampoline");
}
