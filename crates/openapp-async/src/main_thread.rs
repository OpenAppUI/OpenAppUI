//! The `MainThreadProxy` event-loop primitive and its process-global
//! `OnceLock` slot.
//!
//! `MainThreadProxy` is the cross-thread hop that brings worker results home:
//! a CONCRETE, framework-owned, **not** user-implementable type (exactly one
//! correct impl — an mpsc `Sender` + a main-thread waker). `Send + Sync` lives
//! HERE, which is precisely why it can be stored in a process-global
//! `OnceLock` — the deliberate compile-contrast to the `Spawner`
//! `thread_local!` (see [`crate::spawner`]).
//!
//! The proxy is the `post` signature and the `OnceLock` global,
//! backed by the FIFO mpsc channel + the main-thread waker + the
//! `post` enqueue-and-wake body + the `drain` try_recv loop.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};

/// A unit of deferred main-thread work. `Send` so a worker thread can post it
/// home across the mpsc channel; `'static` so it outlives the post→drain hop.
type Job = Box<dyn FnOnce() + Send + 'static>;

/// The runtime's main-thread wake handle (the analog of winit's
/// `EventLoopProxy`). `post` calls it after enqueuing so the runtime
/// schedules a frame whose `drain_main_thread_queue()` runs the queued work.
///
/// `Send + Sync` because it is stored inside the `Send + Sync` `Inner` and may
/// be invoked from a worker thread inside `post`. The runtime supplies it
/// through the PUBLIC seam [`crate::install_spawner_with_waker`] (A3-fix);
/// the plain [`crate::install_spawner`] keeps the `None`-waker shape for
/// tests/headless apps, where the drain is driven directly.
type Waker = Box<dyn Fn() + Send + Sync + 'static>;

/// Event-loop primitive: the cross-thread hop that brings worker results home.
///
/// CONCRETE, framework-owned, **not** user-implementable — exactly one correct
/// impl (an mpsc `Sender` + a main-thread waker). `Send + Sync` lives here,
/// which is why the framework can store it in a process-global `OnceLock`.
///
/// An app obtains the installed proxy with [`crate::main_thread_proxy`] and
/// moves a clone into a background thread; [`MainThreadProxy::post`] then runs
/// a closure on the main thread at the next drain, where it may set a `Signal`.
#[derive(Clone)]
pub struct MainThreadProxy(Arc<Inner>);

struct Inner {
    /// The FIFO send side. A single posting thread's sends arrive on the
    /// receiver in send order (`mpsc` preserves per-sender FIFO), which is
    /// exactly the spec's "FIFO per posting thread".
    tx: mpsc::Sender<Job>,
    /// The receive side, drained on the main thread by [`drain`]. Behind a
    /// `Mutex` so `Inner` is `Sync` (an `mpsc::Receiver` is `!Sync`); the lock
    /// is uncontended in practice — only the main thread drains.
    rx: Mutex<mpsc::Receiver<Job>>,
    /// The runtime main-thread wake handle. EMPTY under plain
    /// `install_spawner` (tests/headless); filled under
    /// `install_spawner_with_waker` (the runtime frame-loop wake).
    ///
    /// A `OnceLock` (not a plain `Option`) so a waker-less proxy installed
    /// FIRST by a stray `install_spawner` can still be UPGRADED in place by a
    /// later `install_spawner_with_waker`: the first WAKER wins, but
    /// its arrival is decoupled from the proxy's construction, so a real
    /// runtime waker installed after a plain `install_spawner` is no longer
    /// permanently lost to the first-install-wins global proxy slot. Written
    /// at most once (via [`set_waker`](MainThreadProxy::set_waker)); `post`
    /// reads it with `get`.
    waker: OnceLock<Waker>,
    /// A2-fix (docs/openapp-async-deficiency.md): count of enqueued,
    /// not-yet-drained jobs. Backs the cheap cross-thread pending-work
    /// probe [`has_queued_main_thread_work`] that the `openapp-widget`
    /// runtime's `about_to_wait` reads to decide whether to schedule a
    /// frame (the one-state wake path).
    ///
    /// Discipline: incremented BEFORE the `tx.send` publishes the job
    /// (so a probe that observes the job also observes the count — the
    /// probe may transiently OVER-report between the increment and the
    /// send, which costs at most one spurious frame, but it never
    /// UNDER-reports a published job); decremented by the drain for
    /// exactly the jobs it snapshotted (each drained job was counted by
    /// its own post, so the subtraction cannot underflow).
    queued: AtomicUsize,
}

impl MainThreadProxy {
    /// Constructs the proxy with a fresh FIFO channel and **no** waker — the
    /// isolation/test shape installed by [`crate::install_spawner`] (a no-op
    /// wake suffices when the drain is driven directly).
    pub(crate) fn new() -> Self {
        Self::with_waker(None)
    }

    /// Constructs the proxy with an explicit (optional) main-thread waker.
    ///
    /// The runtime reaches this through the PUBLIC install variant
    /// [`crate::install_spawner_with_waker`] (A3-fix,
    /// docs/openapp-async-deficiency.md); the ctor itself stays `pub(crate)`
    /// so the proxy remains framework-constructed (exactly one impl).
    pub(crate) fn with_waker(waker: Option<Waker>) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let waker_slot: OnceLock<Waker> = OnceLock::new();
        if let Some(w) = waker {
            // Infallible: the slot is freshly constructed and empty.
            let _ = waker_slot.set(w);
        }
        MainThreadProxy(Arc::new(Inner {
            tx,
            rx: Mutex::new(rx),
            waker: waker_slot,
            queued: AtomicUsize::new(0),
        }))
    }

    /// Install the runtime main-thread waker onto an ALREADY-CONSTRUCTED proxy
    /// (first waker wins). Returns `true` iff THIS call set the waker.
    ///
    /// This is the upgrade seam: `install_spawner` pins a waker-less
    /// proxy in the process-global first-install-wins slot, and a later
    /// `install_spawner_with_waker` reaches THIS method on that same proxy to
    /// wire the real runtime waker in place — so a stray `install_spawner`
    /// before `WidgetApp::new` no longer permanently strands worker
    /// completions on an idle event loop. If a waker is already present (an
    /// earlier `install_spawner_with_waker`, or the same one twice) this is a
    /// quiet no-op that keeps the first waker.
    fn set_waker(&self, waker: Waker) -> bool {
        self.0.waker.set(waker).is_ok()
    }

    /// Fire the optional native waker and the existing harness settle notifier.
    /// This changes no queue or pending count, and is callable from any thread.
    fn wake(&self) -> bool {
        let fired = if let Some(waker) = self.0.waker.get() {
            waker();
            true
        } else {
            false
        };
        notify_settle();
        fired
    }

    /// Enqueue `work` for the main thread (top of next frame) + wake. Callable
    /// from **any** thread (legal because `MainThreadProxy` is `Send + Sync`).
    ///
    /// FIFO per posting thread: `mpsc::Sender::send` preserves a single
    /// sender's order. `post` **DEFERS** — it never runs `work` inline; the
    /// worker→main hop completes in `drain` (called by
    /// [`drain_main_thread_queue`](crate::drain_main_thread_queue)) on the main
    /// thread.
    pub fn post(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        // A2-fix: publish the pending-work count BEFORE the send so any probe
        // that can observe the job also observes the count (see the `queued`
        // field rustdoc for the over-/under-report analysis).
        self.0.queued.fetch_add(1, Ordering::Release);
        // Enqueue FIFO. The send fails only if the receiver was dropped (the
        // proxy global is `'static`, so in practice it never is); drop the work
        // on that terminal condition rather than panicking a worker thread.
        if self.0.tx.send(work).is_err() {
            // Terminal condition: undo the count for the dropped job so the
            // probe does not report phantom work forever.
            self.0.queued.fetch_sub(1, Ordering::Release);
        }
        // One native-waker implementation also backs try_wake_main_thread;
        // post still nudges the settle notifier in a waker-less test world.
        let _ = self.wake();
    }

    /// **TEST-ONLY seam (lost-wakeup witness).**
    /// Construct a proxy with an explicit real waker, exposed to the
    /// crate-internal `#[cfg(test)] mod tests` lost-wakeup witness below.
    ///
    /// Since the A3-fix, a PUBLIC path to a real waker exists
    /// (`install_spawner_with_waker`, witnessed by
    /// `tests/install_spawner_with_waker_seam.rs`) — but it runs through the
    /// process-global first-install-wins `OnceLock`, so it can be exercised
    /// at most once per test process and never against a fresh, isolated
    /// proxy. This ctor remains the seam that lets the unit witness below
    /// pin the enqueue-before-wake ordering on a PER-PROXY instance,
    /// repeatably — it adds NOTHING to the non-test build
    /// (`#[cfg(test)]`-gated) and changes no production path.
    #[cfg(test)]
    pub(crate) fn with_waker_for_test(waker: Waker) -> Self {
        Self::with_waker(Some(waker))
    }

    /// **TEST-ONLY** — the band-aid-immune liveness observable for the
    /// lost-wakeup witness: is a job already VISIBLE to a drain (enqueued and
    /// happens-before-published) at the instant this is called? Implemented by
    /// the SAME `try_recv` the real `drain` uses, so it cannot diverge from
    /// what a real wake-driven drain would observe. Returns the job (so the
    /// witness can run it FIFO) or `None` if the queue is empty at this instant.
    ///
    /// This is what a wake handler racing `post` would see: if the waker fires
    /// BEFORE the enqueue is published, this returns `None` (the lost-wakeup
    /// signature); if `post` enqueues THEN wakes (the correct order), the waker
    /// observes its job here.
    #[cfg(test)]
    pub(crate) fn try_take_one_for_test(&self) -> Option<Job> {
        let rx = self.0.rx.lock().expect("main-thread queue rx poisoned");
        let job = rx.try_recv().ok();
        if job.is_some() {
            // Keep the A2-fix pending-work count honest: this test seam
            // consumes a job the way a drain would, so it pays the same
            // decrement.
            self.0.queued.fetch_sub(1, Ordering::Release);
        }
        job
    }

    /// Run every `Job` enqueued **at call time** on **this** (the calling, i.e.
    /// main) thread, FIFO. Called by [`drain_main_thread_queue`] from the runtime
    /// frame loop — the drain is where the worker→main hop completes.
    ///
    /// Two invariants (each pinned by a witness):
    ///
    /// 1. **Snapshot at entry.** The batch is drained out of the receiver into a
    ///    local `Vec` *before any job runs*, and the `rx` lock is released
    ///    *before* the run loop. So a job that re-posts (`main_thread_post`)
    ///    during the drain lands in the channel for the **next** drain — never
    ///    consumed by this one (the "top of the *next* frame" contract).
    ///    Running the batch under the held lock instead
    ///    would (a) consume same-drain re-posts — an unbounded/infinite drain for
    ///    a self-re-posting job — and (b) deadlock a job that re-enters the drain.
    ///
    /// 2. **Per-job panic isolation.** Each job runs inside `catch_unwind`, so a
    ///    panicking job neither unwinds out of the drain (abandoning the rest of
    ///    the batch) nor poisons the `rx` mutex (already released before the run
    ///    loop). The remaining jobs still run; the runtime survives.
    fn drain(&self) {
        // 1. Snapshot the currently-queued batch, releasing the rx lock BEFORE
        //    running anything (re-posts defer to the next drain; a re-entrant
        //    drain cannot deadlock on the lock).
        let batch: Vec<Job> = {
            let rx = self.0.rx.lock().expect("main-thread queue rx poisoned");
            std::iter::from_fn(|| rx.try_recv().ok()).collect()
        };
        // A2-fix: settle the pending-work count for exactly the snapshotted
        // batch (each job was counted by its own `post`, so this cannot
        // underflow; re-posts during the run loop below count themselves
        // afresh and stay pending for the NEXT drain).
        if !batch.is_empty() {
            self.0.queued.fetch_sub(batch.len(), Ordering::Release);
        }
        // 2. Run each job isolated — a panic in one cannot abandon the rest of
        //    the batch or poison the queue (the lock is already released).
        for job in batch {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        }
    }
}

// LEGAL precisely because MainThreadProxy IS Send + Sync — the deliberate
// compile-contrast to the Spawner thread_local!.
static MAIN_THREAD_PROXY: OnceLock<MainThreadProxy> = OnceLock::new();

// ───────────────────────────────────────────────────────────────────────
// hu-07 — SETTLE NOTIFIER (docs/build/harness-upgrade/hu-07-async-settle.md).
//
// A process-global `(Mutex<bool>, Condvar)` a blocking settle loop parks on:
// `HeadlessHarness::run_until` drains + advances one frame, then parks the
// real thread up to a couple of milliseconds on THIS condvar. Every `post`
// (a worker's `main_thread_post`, or a reference spawner's drive tick — both
// ride the same choke point) signals it, so a completion wakes the parked
// loop immediately and the CPU stays idle otherwise (no fixed sleep).
//
// The static is ALWAYS compiled — `notify_settle` is on the production `post`
// path — but it is only ever POPULATED by `settle_notifier()`, whose sole
// caller is the harness (behind `App::main_thread_notifier`). Until a settle
// loop asks for it, `SETTLE_NOTIFIER.get()` is `None` and `notify_settle` is a
// single relaxed load that returns immediately, so production `post` pays
// essentially nothing.
// ───────────────────────────────────────────────────────────────────────
static SETTLE_NOTIFIER: OnceLock<Arc<(Mutex<bool>, Condvar)>> = OnceLock::new();

/// Lazily create + return the process-global settle notifier (first call wins;
/// every caller shares the one `Arc`). The `bool` is a "work arrived since you
/// last checked" latch: `post` sets it `true` under the lock and notifies; a
/// parker consumes it back to `false` after each wake. The `lib.rs`
/// `main_thread_notifier` free fn delegates here.
pub(crate) fn settle_notifier() -> Arc<(Mutex<bool>, Condvar)> {
    SETTLE_NOTIFIER
        .get_or_init(|| Arc::new((Mutex::new(false), Condvar::new())))
        .clone()
}

/// Signal the settle notifier IFF a settle loop has installed one. A no-op
/// (one `OnceLock::get`) when none is installed — the production case.
fn notify_settle() {
    if let Some(pair) = SETTLE_NOTIFIER.get() {
        let (lock, cvar) = &**pair;
        // A poisoned lock here means a parker panicked mid-wait; recover the
        // guard rather than propagating — signalling is best-effort liveness,
        // never a correctness gate (the parker's own timeout still fires).
        let mut arrived = lock.lock().unwrap_or_else(|e| e.into_inner());
        *arrived = true;
        cvar.notify_all();
    }
}

/// Ensure the process-global proxy exists, WITHOUT a waker (the plain
/// `install_spawner` / tests-headless shape). First install wins; a later call
/// over an existing proxy is a quiet no-op that leaves the installed proxy —
/// including any waker a sibling `install_spawner_with_waker` has since wired —
/// untouched.
pub(crate) fn install_proxy() {
    let _ = MAIN_THREAD_PROXY.get_or_init(MainThreadProxy::new);
}

/// Ensure the process-global proxy exists AND wire the runtime main-thread
/// `waker` onto it (first waker wins).
///
/// If a plain `install_spawner` already pinned a waker-less proxy in the
/// first-install-wins slot, this UPGRADES that same proxy in place rather than
/// dropping the waker on the floor — so a stray `install_spawner` before
/// `WidgetApp::new` no longer permanently strands worker completions on an idle
/// event loop. If a waker is already present it is kept (first waker wins).
pub(crate) fn install_proxy_with_waker(waker: Waker) {
    let proxy = MAIN_THREAD_PROXY.get_or_init(MainThreadProxy::new);
    let _ = proxy.set_waker(waker);
}

pub(crate) fn try_wake() -> bool {
    MAIN_THREAD_PROXY.get().is_some_and(MainThreadProxy::wake)
}

/// A handle to the installed process-global proxy, or `None` before any
/// `install_spawner*` variant has run. The `lib.rs` `main_thread_proxy` free fn
/// delegates here.
pub(crate) fn installed_proxy() -> Option<MainThreadProxy> {
    MAIN_THREAD_PROXY.get().cloned()
}

/// Resolves the process-global proxy. Panics if `install_spawner` was not called.
pub(crate) fn proxy() -> &'static MainThreadProxy {
    MAIN_THREAD_PROXY.get().expect("install_spawner not called")
}

/// Drain the process-global queue on the main thread. The `lib.rs`
/// `drain_main_thread_queue` free fn delegates here.
/// Headless-harness seam: while held, `drain` / `try_drain` leave the queue
/// untouched (jobs stay queued, `queued` stays counted). Production never sets
/// it; `HeadlessHarness::faults().delay_async(d)` holds it for `d` of the
/// harness's synthetic time.
static DRAIN_HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_drain_hold(held: bool) {
    DRAIN_HOLD.store(held, Ordering::Release);
}

pub(crate) fn drain_held() -> bool {
    DRAIN_HOLD.load(Ordering::Acquire)
}

pub(crate) fn drain() {
    if drain_held() {
        return;
    }
    proxy().drain();
}

/// A2-fix: non-panicking drain. Returns `false` (a quiet no-op) when no
/// `install_spawner*` variant has run yet; `true` once a proxy is installed
/// (the drain ran — possibly over an empty queue). The `lib.rs`
/// `try_drain_main_thread_queue` free fn delegates here.
pub(crate) fn try_drain() -> bool {
    match MAIN_THREAD_PROXY.get() {
        Some(proxy) => {
            if !drain_held() {
                proxy.drain();
            }
            true
        }
        None => false,
    }
}

/// A2-fix: cheap pending-work probe over the process-global proxy. `false`
/// when no proxy is installed. The `lib.rs` `has_queued_main_thread_work`
/// free fn delegates here. `Acquire` pairs with `post`'s `Release` increment
/// so a probe that runs after a worker's post observes the count.
pub(crate) fn has_queued_work() -> bool {
    MAIN_THREAD_PROXY
        .get()
        .is_some_and(|proxy| proxy.0.queued.load(Ordering::Acquire) > 0)
}

// ===========================================================================
// P5.0-HARDENING WITNESS — LOST-WAKEUP RACE: post() must ENQUEUE-then-WAKE.
// Card: docs/build/phase5.0-hardening/p50h-01-lost-wakeup-race.md
// Registry: docs/build/phase5.0-hardening/INDEX.md § Witness registry.
//
// THE PROPERTY (the unreachable half the integration witness
// `tests/seam_main_thread_post_lost_wakeup.rs` documents but cannot pin):
// inside `post`, the `tx.send(work)` enqueue MUST happen-before the
// `waker()` call. A wake handler that drains the queue when it fires MUST,
// on EVERY post, find its job already enqueued. If `post` were ever written
// wake-THEN-send (or the send were not published before the wake), the very
// first wake would drain an EMPTY queue → the classic lost wakeup: the job
// sits stranded until some unrelated later wake.
//
// WHY THIS LIVES IN `src` (a crate-internal `#[cfg(test)]` unit witness, not
// only an integration test): the public path to a real waker
// (`install_spawner_with_waker`, A3-fix — its own integration witness is
// `tests/install_spawner_with_waker_seam.rs`) runs through the process-global
// first-install-wins `OnceLock`, so `tests/` can exercise it at most once
// per process and never on a fresh, isolated proxy. This module's
// `with_waker_for_test` seam pins the same ordering PER-PROXY, repeatably,
// with the waker re-entering the very instance it is attached to.
//
// BAND-AID-IMMUNE OBSERVABLE (AP#15): a per-wake LIVENESS BIT recorded by a
// REAL waker. The waker, when fired by `post`, drains one job via the same
// `try_recv` the real `drain` uses (`try_take_one_for_test`) and records
// `true` iff a job was already visible, then RUNS that job into an ordered
// run-buffer. The assertions:
//   (1) all 50 liveness bits are `true` (no wake ever saw an empty queue —
//       enqueue-before-wake holds for every post);
//   (2) the run-buffer is the exact FIFO `[0,1,..,49]` (the jobs the WAKER
//       drained are the posted jobs, in order — not a return value, not a
//       bool the code flips, not a trace/NextWake proxy: a real ordered
//       buffer of work that actually executed).
// A wake-then-send mutation flips bit 0 to `false` → assertion (1) RED. A
// band-aid that ran the job inline in `post` (skipping the queue) leaves the
// waker's drain empty → bit `false` → RED. A reordering band-aid breaks the
// FIFO equality (2).
//
// EXPECTED: GREEN_COVERAGE — `post` is `tx.send(work)` THEN `waker()`
// (main_thread.rs `post`), and `mpsc::send`'s release is visible to the
// waker's `try_recv` acquire, so every wake observes its job. This ships a
// mutation-resistant seam for the ordering the integration witness cannot
// reach.
//
// is_red = false (the property HOLDS). DO NOT `#[ignore]`. DO NOT delete.
// DO NOT weaken assertion (1) to "most" — it is the per-post no-lost-wakeup
// bound.
// ===========================================================================
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex as StdMutex, Weak};

    /// The REAL waker fires this many times — one per post.
    const POSTS: u32 = 50;

    /// Shared, waker-reachable state: the proxy the waker re-enters to drain,
    /// and the two band-aid-immune observables (per-wake liveness bits + the
    /// ordered run-buffer of jobs the waker actually drained-and-ran).
    struct WakeObserver {
        /// A `Weak` to the SAME proxy `Inner` the waker is attached to, set
        /// once right after construction. `Weak` (not a strong clone) avoids
        /// an `Inner`→waker→observer→`Inner` reference cycle that would leak
        /// the proxy (miri/leak-checker clean).
        proxy: OnceLock<Weak<Inner>>,
        /// Per-wake liveness bit: `true` iff, at the instant the waker fired,
        /// its job was already visible to a drain. The no-lost-wakeup signal.
        saw_job_on_wake: StdMutex<Vec<bool>>,
        /// The ordered buffer of job payloads the WAKER drained and ran — the
        /// real executed-work observable (FIFO ground truth).
        ran: StdMutex<Vec<u32>>,
    }

    #[test]
    fn waker_fires_only_after_job_is_enqueued() {
        let obs: Arc<WakeObserver> = Arc::new(WakeObserver {
            proxy: OnceLock::new(),
            saw_job_on_wake: StdMutex::new(Vec::new()),
            ran: StdMutex::new(Vec::new()),
        });

        // Build the REAL waker. On every fire (called by `post` AFTER its
        // `tx.send`), it re-enters the SAME proxy and drains ONE job via the
        // same `try_recv` a real drain uses, recording whether a job was
        // already visible (the liveness bit) and running it into `ran`.
        let waker: Waker = {
            let obs = Arc::clone(&obs);
            Box::new(move || {
                let inner = obs
                    .proxy
                    .get()
                    .expect("waker fired before proxy was published to the observer")
                    .upgrade()
                    .expect("proxy dropped while a wake was in flight");
                let proxy = MainThreadProxy(inner);
                // The load-bearing observation: is the just-posted job already
                // enqueued at wake time? Enqueue-before-wake => Some(job).
                match proxy.try_take_one_for_test() {
                    Some(job) => {
                        obs.saw_job_on_wake.lock().unwrap().push(true);
                        // Run the drained job — it pushes its payload into
                        // `ran`, the real executed-work buffer.
                        job();
                    }
                    None => {
                        // LOST WAKEUP signature: the waker fired but its job was
                        // not yet visible — a wake-then-send / unpublished-send
                        // ordering bug. Record the failing bit; the assertion
                        // below makes it RED.
                        obs.saw_job_on_wake.lock().unwrap().push(false);
                    }
                }
            })
        };

        let proxy = MainThreadProxy::with_waker_for_test(waker);
        // Publish a `Weak` to the proxy's `Inner` to the waker BEFORE any post
        // so the first wake can re-enter it. `Weak` so the waker's capture of
        // the observer does not form a strong `Inner`↔waker cycle.
        obs.proxy
            .set(Arc::downgrade(&proxy.0))
            .unwrap_or_else(|_| panic!("proxy published twice"));

        // 50 posts. Each `post` does `tx.send(work)` THEN `waker()`; the waker
        // (above) drains-and-runs exactly that job, recording the liveness bit.
        for i in 0..POSTS {
            // The job, when run by the waker's drain, records its payload into
            // the ordered run-buffer.
            let obs = Arc::clone(&obs);
            proxy.post(Box::new(move || {
                obs.ran.lock().unwrap().push(i);
            }));
        }

        // (1) Every wake saw its job already enqueued — no lost wakeup, ever.
        let bits = obs.saw_job_on_wake.lock().unwrap();
        assert_eq!(
            bits.len() as u32,
            POSTS,
            "the real waker must fire exactly once per post (got {} fires for \
             {POSTS} posts)",
            bits.len()
        );
        assert!(
            bits.iter().all(|&b| b),
            "LOST WAKEUP: a wake fired while its job was NOT yet visible to a \
             drain — enqueue-before-wake is violated. Per-post liveness bits: \
             {bits:?} (first `false` index is the offending post)"
        );

        // (2) The jobs the WAKER drained-and-ran are the posted jobs, FIFO —
        // the real executed-work observable, not a proxy.
        let ran = obs.ran.lock().unwrap();
        let expected: Vec<u32> = (0..POSTS).collect();
        assert_eq!(
            *ran, expected,
            "the wake-driven drains must run every posted job exactly once, in \
             FIFO order (a dropped/duplicated/reordered job breaks this)"
        );

        // Belt-and-suspenders: after every wake drained its own job, a final
        // real `drain` must find the queue EMPTY (the waker, not a stray later
        // drain, delivered everything — no job was stranded).
        drop(bits);
        drop(ran);
        proxy.drain();
        assert_eq!(
            obs.ran.lock().unwrap().len() as u32,
            POSTS,
            "a trailing real drain ran extra jobs => some post was NOT delivered \
             by its own wake (stranded until an unrelated drain) — lost wakeup"
        );
    }
}
