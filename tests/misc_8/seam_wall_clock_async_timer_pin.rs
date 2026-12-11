//! **P1.10.11 J5 — Timer-driven async wakeups (wall-clock / scheduler
//! timing seam category). CLOSED — pins the shipped
//! `openapp_async::Timer` surface.**
//!
//! ## Provenance (structural-pin closure)
//!
//! Authored as a forward-looking `#[ignore]`'d structural pin BEFORE the
//! async runtime existed (v0.1: "all framework work runs synchronously on
//! the main thread per ARCH §13"), per the J4 / SA50 AP#11-prevention
//! precedent. Un-ignored by the 2026-07-09 ignore-hygiene sweep as a live
//! RED tracked-debt witness; CLOSED when `openapp_async::Timer` (the
//! monotonic timer-future surface, ARCH §13.2 row 82) landed — this file's
//! bodies now assert against that production surface, per the original
//! un-ignore discipline ("replace the `unreachable!` body when the
//! production surface lands").
//!
//! ## What this pins
//!
//!   1. **J1 discipline (NTP correction defense).** Timer wakeups use a
//!      MONOTONIC clock for the deadline: `Timer::after(d)` arms
//!      `Instant::now() + d` (the `WakeIn` shape), never `SystemTime`.
//!      A 50ms timer must resolve AT OR AFTER 50ms elapsed per
//!      `Instant::now()`, never before (a `SystemTime` regression would
//!      let it fire early on a backward NTP step).
//!   2. **J3 discipline (long-idle resumption).** Timers queued before a
//!      long idle MUST NOT fire as a catch-up storm on resume: each
//!      armed timer wakes AT MOST ONCE. 5 staggered timers (10..50ms)
//!      that all expire during a 100ms parked idle deliver EXACTLY 5
//!      wakes — never an inflated "missed ticks replayed" count.
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! Both assertions are built on the deterministic
//! `Instant::elapsed >= deadline` invariant — never "fires within Xms of
//! deadline" tolerances (the wall-clock-tolerance contract from the pin's
//! original rustdoc). The wake-count assertion is exact (5 registered
//! wakers, at-most-once each ⇒ the observed count can never exceed 5;
//! the deadline-bounded wait only guards liveness).
//!
//! **J6 cross-ref.** The synchronous `timer::interval` facility
//! (timer-autorefresh; `tests/seam_wall_clock_sync_interval_pin.rs`,
//! ARCH row 153) shares the J1/J3 disciplines but is a Future-free
//! main-thread surface — distinct from this ASYNC J5 surface (timer
//! futures + the wheel thread's cross-thread wakes).
//!
//! ## Harness shape
//!
//! The `Timer` future is polled directly with an instrumented
//! counting/parking waker — no reference spawner needed (the wheel's
//! cross-thread wake is spawner-agnostic; driving through
//! `spawn_local` + drains is the composition covered by
//! `crates/openapp-async/tests/drive_canonical_composition_*.rs`).
//! This keeps both tests green under the workspace default feature set
//! (the root dev-dep pins `default-features = false`).

#![forbid(unsafe_code)]

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::{Duration, Instant};

use openapp_async::Timer;

/// A waker that counts every wake and unparks the polling thread.
struct CountingWaker {
    wakes: AtomicUsize,
    target: thread::Thread,
}

impl Wake for CountingWaker {
    fn wake(self: Arc<Self>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        self.target.unpark();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        self.target.unpark();
    }
}

/// **J5.a — Async timer fires AT OR AFTER deadline, never before.**
///
/// Registers a 50ms `Timer` future, drives it to completion with a
/// parking waker, and asserts the monotonic elapsed time at resolution
/// is `>= 50ms` (per `Instant::now()`). Pins the J1 clock-defense
/// requirement: a `SystemTime`-based deadline could fire early under a
/// backward NTP step; the monotonic contract cannot.
#[test]
fn seam_wall_clock_j5_async_timer_fires_at_or_after_deadline_never_before() {
    const DEADLINE: Duration = Duration::from_millis(50);

    let waker_impl = Arc::new(CountingWaker {
        wakes: AtomicUsize::new(0),
        target: thread::current(),
    });
    let waker = Waker::from(Arc::clone(&waker_impl));
    let mut cx = Context::from_waker(&waker);

    let pre = Instant::now();
    let mut timer = Timer::after(DEADLINE);

    // Drive to completion: poll, park until woken, re-poll. Liveness is
    // deadline-bounded (10s) so a wheel regression fails loudly instead
    // of hanging the suite.
    let liveness = Instant::now() + Duration::from_secs(10);
    loop {
        match Pin::new(&mut timer).poll(&mut cx) {
            Poll::Ready(()) => break,
            Poll::Pending => {
                // J1: a pending poll before the deadline is the correct
                // shape — but a poll must NEVER report Ready early
                // (asserted below via the elapsed check at Ready).
                assert!(
                    Instant::now() < liveness,
                    "J5.a liveness: the 50ms timer never resolved within 10s — \
                     the wheel thread is not firing wakes"
                );
                thread::park_timeout(Duration::from_millis(100));
            }
        }
    }
    let elapsed = pre.elapsed();

    assert!(
        elapsed >= DEADLINE,
        "J1 monotonic-deadline invariant violated: the 50ms timer resolved \
         after only {elapsed:?} — timers must fire AT OR AFTER their \
         monotonic deadline, never before (a SystemTime-based deadline \
         would regress exactly this way under a backward NTP step)"
    );
}

/// **J5.b — Async timers do not fire as a catch-up storm on long-idle
/// resume.**
///
/// Arms 5 timers with deadlines 10/20/30/40/50ms, parks the "executor"
/// (nothing polls, nothing drains) for 100ms so every deadline expires
/// during the idle, then asserts EXACTLY 5 wakes were delivered — one
/// per armed timer, never an inflated "missed ticks replayed all at
/// once" count — and that a single resume pass observes every timer
/// `Ready`.
#[test]
fn seam_wall_clock_j5_async_timers_no_catch_up_storm_on_idle_resume() {
    let waker_impl = Arc::new(CountingWaker {
        wakes: AtomicUsize::new(0),
        target: thread::current(),
    });
    let waker = Waker::from(Arc::clone(&waker_impl));
    let mut cx = Context::from_waker(&waker);

    // Register 5 staggered timers (one poll each arms one wheel entry).
    let mut timers: Vec<Timer> = (1..=5)
        .map(|i| Timer::after(Duration::from_millis(10 * i)))
        .collect();
    for t in timers.iter_mut() {
        assert!(
            Pin::new(t).poll(&mut cx).is_pending(),
            "a freshly-armed staggered timer polled Ready before its \
             deadline — J1 violation"
        );
    }

    // Long idle: the polling side is parked well past every deadline.
    thread::sleep(Duration::from_millis(100));

    // Liveness-bounded settle: all 5 wakes must arrive (the wheel fires
    // them as the deadlines passed during the idle).
    let liveness = Instant::now() + Duration::from_secs(10);
    while waker_impl.wakes.load(Ordering::SeqCst) < 5 {
        assert!(
            Instant::now() < liveness,
            "J5.b liveness: only {} of 5 timer wakes arrived within 10s",
            waker_impl.wakes.load(Ordering::SeqCst)
        );
        thread::park_timeout(Duration::from_millis(100));
    }

    // J3: EXACTLY one wake per armed timer — 5 registrations, at-most-
    // once each. Any inflated count is a catch-up storm.
    let wakes = waker_impl.wakes.load(Ordering::SeqCst);
    assert_eq!(
        wakes, 5,
        "J3 no-catch-up-storm invariant violated: 5 armed timers \
         delivered {wakes} wakes on idle-resume (each queued timer must \
         fire AT MOST ONCE — never 'missed ticks replayed')"
    );

    // Single resume drive: every timer reads Ready in one pass.
    for (i, t) in timers.iter_mut().enumerate() {
        assert!(
            Pin::new(t).poll(&mut cx).is_ready(),
            "timer {i} still Pending after its deadline passed during \
             the idle — the single resume pass must observe every \
             expired timer Ready"
        );
    }
}
