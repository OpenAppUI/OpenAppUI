//! **P5.0-hardening SOAK / LEAK witness (PLAN.md §8.5b).**
//!
//! Two soak loops, each sampling REAL process RSS (resident set size, via
//! `sysinfo` — the same helper shape the Phase-0/Phase-1 soaks use) and
//! asserting the high-watermark growth from a post-warmup baseline to the end
//! of the loop stays BOUNDED. RSS is band-aid-immune: it is real OS-attributed
//! memory, not an in-process counter a refactor could silently zero out.
//!
//! ## Soak A — `spawn_local` / `spawn_blocking` churn (tokio reference)
//!
//! `tokio_spawner()` holds a long-lived `LocalSet` (its `!Send` futures run
//! at `drain_main_thread_queue()` ticks on the install thread — the A1-fix
//! drive seam; the soak drains every iteration, exactly the frame cadence)
//! and a multi-thread runtime whose blocking pool runs `spawn_blocking`
//! closures. Spawning 100_000 trivial futures + closures through the PUBLIC
//! free fns (`spawn_local` / `spawn_blocking`) and letting each run to
//! completion should reap every tokio task handle AND every drive-seam
//! wrapper (`DriveFuture`/`DriveWaker` Arc per task): the `LocalSet`'s
//! owned-task list must not grow without bound, and the discarded blocking
//! `JoinHandle`s must detach + free. A waker leak, a task-handle leak, or a
//! `LocalSet` bookkeeping leak surfaces as a per-spawn RSS slope crossing the
//! ceiling over the measure window.
//!
//! ## Soak B — `main_thread_post` / `drain_main_thread_queue` churn
//!
//! Every `post` enqueues a `Job` (boxed closure) on the `MainThreadProxy`'s
//! mpsc channel; `drain` `try_recv`s to empty and runs each. A churn loop of
//! post-then-drain must leave the channel empty each iteration — no queued-Job
//! accumulation, no waker accumulation in `Inner`. A drain that fails to fully
//! reap (e.g. a `try_recv` that stops early, or a `Job` box that is cloned
//! rather than moved) surfaces as unbounded mpsc-buffer growth → RSS slope.
//!
//! ## Why RSS (not a counter) is the load-bearing observable
//!
//! A spawn/post leak hides behind any in-process success signal: the aggregator
//! still reaches its total, the drain still returns, `NextWake` still advances.
//! Only real resident memory catches a `LocalSet` that never frees a completed
//! task, an mpsc buffer that grows by one `Box` per post, or a `Waker` clone
//! that is never dropped. No return-value / trace / counter band-aid can move it.
//!
//! ## Why the measurement is a WINDOWED SLOPE with a throttled pool (2026-09-05)
//!
//! The soak used to sample a baseline after a 1_000-iteration warmup and bound
//! total RSS growth to the end of one 100_000-iteration loop, against an 8 MiB
//! ceiling. It failed roughly one run in four — standalone, on an idle machine,
//! with `--test-threads=1` semantics, so not contention with sibling tests.
//! Across 12 isolated runs of the unchanged test, growth ranged 0.36 – 9.95 MiB:
//! the ceiling sat BELOW the observable's own noise floor, so its failures said
//! nothing about leaks. Two terms, neither of them a leak, dominated it.
//!
//! **1. The blocking pool grows.** `spawn_blocking` is fire-and-forget, so an
//! unthrottled loop hands tokio work faster than the pool retires it — and tokio
//! answers a growing queue by GROWING THE POOL (default cap: 512 threads). Each
//! new worker's touched stack is real resident memory, worth several MiB, landing
//! at whatever iteration the machine's load decides. Soak A now bounds the
//! backlog to `MAX_BLOCKING_BACKLOG`, which holds the pool at its steady-state
//! size. This costs the leak hunt nothing: a task-handle, waker or
//! LocalSet-bookkeeping leak accumulates per COMPLETED task, and every task
//! still completes.
//!
//! **2. The allocator expands its arenas.** That is a STEP — unpredictable in
//! placement, never returned to the OS. So each soak now runs TWO windows of
//! equal length: a PRIME window whose only job is to reach steady state, and a
//! MEASURE window whose growth is the assertion, with the baseline sampled
//! BETWEEN them. A leak is a SLOPE, not a step: it costs the same per iteration
//! forever, so it shows up in the measure window in proportion to that window's
//! length, while the step is amortized into the prime window.
//!
//! Measured after both changes, over 11 runs: 0.16 – 2.36 MiB of measure-window
//! growth for soak A and 0.64 – 1.13 MiB for soak B. The ceiling is unchanged at
//! 8 MiB — now several times the observed spread instead of below it — and the
//! per-spawn sensitivity IMPROVES to 42 bytes over the 200_000-iteration window
//! (the old form nominally claimed 84, but could not resolve it).
//!
//! Sensitivity is pinned by revert-replay: leaking a single 200-byte `Box` per
//! measure-window iteration (`std::mem::forget(vec![0u8; 200])` inside `churn`)
//! takes soak A to ~43 MiB of measure-window growth — a dead-straight ~2.26 MiB
//! per 10_000 iterations in the printed series — and flips it RED.
//!
//! ## Env knobs
//!
//! - `ASYNC_SOAK_ITERS` (default 200_000) — length of EACH window, so a soak
//!   runs 2x this many iterations. A smoke run: `ASYNC_SOAK_ITERS=1000`.
//! - `ASYNC_SOAK_RSS_MIB` (default 8) — measure-window growth ceiling in MiB.
//!
//! RUN with `--test-threads=1`: each test installs the process-global
//! `MainThreadProxy` (`OnceLock`, first-install-wins) + the main-thread-only
//! `thread_local!` `Spawner`; parallel test threads would race the install and
//! the off-thread `Spawner`-slot guard. Soak A additionally needs the tokio
//! runtimes built ON the install (main) thread.

#![allow(clippy::cast_precision_loss)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

// ─────────────────────────────────────────────────────────────────────────
// RSS sampling — same helper shape as tests/phase1_10_lifecycle_soak.rs and
// tests/p0_14_phase0_soak.rs. Returns resident bytes for THIS process.
// ─────────────────────────────────────────────────────────────────────────
fn rss_bytes() -> Option<u64> {
    let mut sys =
        System::new_with_specifics(RefreshKind::new().with_processes(ProcessRefreshKind::new()));
    let pid = Pid::from(std::process::id() as usize);
    sys.refresh_process(pid);
    sys.process(pid).map(sysinfo::Process::memory)
}

/// Length of EACH window (prime + measure); a soak runs `2 * iters()` total.
fn iters() -> u64 {
    std::env::var("ASYNC_SOAK_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(200_000)
}

/// Ceiling on the MEASURE window's RSS growth.
fn ceiling_bytes() -> u64 {
    let mib: u64 = std::env::var("ASYNC_SOAK_RSS_MIB")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8);
    mib * 1024 * 1024
}

// ─────────────────────────────────────────────────────────────────────────
// Soak A — spawn_local / spawn_blocking churn through the tokio spawner.
// ─────────────────────────────────────────────────────────────────────────
#[cfg(feature = "tokio")]
#[test]
fn spawn_local_and_blocking_soak_bounded_rss() {
    use openapp_async::{
        drain_main_thread_queue, install_spawner, spawn_blocking, spawn_local, tokio_spawner,
    };

    let n = iters();
    let ceiling = ceiling_bytes();
    eprintln!(
        "[async-soak-A] ASYNC_SOAK_ITERS={n} ceiling={} MiB \
         (set ASYNC_SOAK_ITERS=1000 for a smoke run)",
        ceiling / (1024 * 1024)
    );

    // Install the REAL tokio spawner ON this (main) thread — its LocalSet +
    // current_thread runtime are entered here, and the blocking-pool runtime
    // lives for the whole soak.
    install_spawner(tokio_spawner());

    // Real accumulators so the optimizer cannot elide the spawned work; also a
    // liveness cross-check that the futures/closures actually ran (a no-op stub
    // would leave these at zero and we'd catch the harness regressing).
    let local_runs = Arc::new(AtomicU64::new(0));
    let blocking_runs = Arc::new(AtomicU64::new(0));

    // How far the blocking pool is allowed to fall behind. `spawn_blocking` is
    // fire-and-forget, so an unthrottled loop hands tokio work faster than the
    // pool retires it — and tokio answers a growing queue by GROWING THE POOL
    // (its default cap is 512 threads). Each new worker's touched stack is real
    // resident memory, so the backlog, not any leak, becomes the dominant term:
    // it is worth several MiB, it lands at an unpredictable iteration, and it
    // scales with whatever else the machine is doing. Bounding the backlog keeps
    // the pool at its steady-state size so the soak measures RESIDENCY, which is
    // what a leak moves. It costs the leak hunt nothing: a task-handle, waker or
    // LocalSet-bookkeeping leak accumulates per COMPLETED task, and every task
    // still completes.
    const MAX_BLOCKING_BACKLOG: u64 = 64;
    let mut spawned_blocking: u64 = 0;

    // One soak iteration: a trivial !Send future (run at the SAME iteration's
    // drain tick — the A1-fix frame cadence) plus a trivial Send closure on the
    // blocking pool, then the back-pressure wait above.
    let mut churn = |_i: u64| {
        let lr = local_runs.clone();
        drop(spawn_local(async move {
            lr.fetch_add(1, Ordering::Relaxed);
        }));
        drain_main_thread_queue();
        let br = blocking_runs.clone();
        spawn_blocking(move || {
            br.fetch_add(1, Ordering::Relaxed);
        });
        spawned_blocking += 1;
        while spawned_blocking.saturating_sub(blocking_runs.load(Ordering::Relaxed))
            > MAX_BLOCKING_BACKLOG
        {
            std::thread::yield_now();
        }
    };

    // ── PRIME window: drive the tokio runtime's thread pool, the LocalSet
    //    context and — the load-bearing one — the process allocator's arena
    //    expansion to steady state. That expansion is a STEP of several MiB that
    //    lands at an unpredictable iteration and is never returned to the OS; if
    //    it lands inside the measured window it reads as a leak. See the module
    //    rustdoc for the measured spread this replaced.
    for i in 0..n {
        churn(i);
    }

    let baseline = rss_bytes().unwrap_or(0);
    eprintln!(
        "[async-soak-A] baseline RSS (after the {n}-iteration prime window) = {baseline} bytes"
    );

    // ── MEASURE window: the same churn again. A leak costs the same per
    //    iteration forever, so whatever it adds shows up HERE. Sample every 10k
    //    to catch the high-watermark, not just the endpoint.
    let mut hi_watermark = baseline;
    let mut series: Vec<(u64, u64)> = vec![(0, baseline)];
    for i in 0..n {
        churn(i);
        if i % 10_000 == 0 {
            if let Some(cur) = rss_bytes() {
                hi_watermark = hi_watermark.max(cur);
                series.push((i, cur));
            }
        }
    }

    // Settle: any tick re-armed by the final iteration lands in the NEXT
    // drain (snapshot semantics); drain until every future has run, bounded.
    {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while local_runs.load(Ordering::Relaxed) < 2 * n && std::time::Instant::now() < deadline {
            drain_main_thread_queue();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    let final_rss = rss_bytes().unwrap_or(0);
    hi_watermark = hi_watermark.max(final_rss);
    let growth = hi_watermark.saturating_sub(baseline);

    eprintln!(
        "[async-soak-A] final RSS = {final_rss} bytes; measure-window high-watermark = \
         {hi_watermark}; growth over the post-prime baseline = {growth} bytes ({} MiB); \
         ceiling = {} MiB\n[async-soak-A] measure-window series (iter, rss) = {series:?}",
        growth / (1024 * 1024),
        ceiling / (1024 * 1024),
    );

    // Liveness: spawn_local futures all ran to completion at the drain ticks
    // (the A1-fix drive seam). spawn_blocking is off-thread + fire-and-forget
    // so its count may lag; we only assert >0 to confirm the pool path is live.
    let local_total = local_runs.load(Ordering::Relaxed);
    assert_eq!(
        local_total,
        2 * n,
        "every spawn_local future must run to completion (real aggregator); \
         a no-op stub would leave this short"
    );
    assert!(
        blocking_runs.load(Ordering::Relaxed) > 0,
        "the spawn_blocking pool path must be live (real off-thread runs)"
    );

    // The load-bearing band-aid-immune assertion: REAL resident memory growth
    // across 100k spawns stays bounded — no task-handle / waker / LocalSet leak.
    assert!(
        growth < ceiling,
        "RSS grew {growth} bytes (measure-window high-watermark {hi_watermark} - \
         post-prime baseline {baseline}) over the {n} spawn_local/spawn_blocking cycles \
         of the MEASURE window — exceeds the {} MiB ceiling. The allocator's one-time \
         arena step is amortized into the equally long PRIME window that ran first, so \
         growth here is a per-spawn SLOPE: a tokio task-handle, waker, or LocalSet \
         bookkeeping leak. Series (iter, rss): {series:?}",
        ceiling / (1024 * 1024)
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Soak B — main_thread_post / drain_main_thread_queue churn.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn post_then_drain_soak_bounded_rss() {
    use openapp_async::{
        drain_main_thread_queue, install_spawner, main_thread_post, LocalBoxFuture, Spawner,
    };

    // Minimal Spawner so install_spawner can ALSO install the MainThreadProxy
    // (the global this soak exercises). The spawn_* methods are never called.
    struct QueueOnlySpawner;
    impl Spawner for QueueOnlySpawner {
        fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
            unreachable!("post/drain soak never spawns a future");
        }
        fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
            unreachable!("post/drain soak never spawns a closure");
        }
    }

    let n = iters();
    let ceiling = ceiling_bytes();
    eprintln!(
        "[async-soak-B] ASYNC_SOAK_ITERS={n} ceiling={} MiB",
        ceiling / (1024 * 1024)
    );

    install_spawner(Arc::new(QueueOnlySpawner));

    let runs = Arc::new(AtomicU64::new(0));

    // One soak iteration: post a batch, then drain to empty — the channel must
    // return to empty every time (no queued-Job accumulation). A batch per drain
    // exercises the `try_recv` loop, not just a 1-in-1-out path.
    const BATCH: u64 = 4;
    let churn = || {
        for _ in 0..BATCH {
            let r = runs.clone();
            main_thread_post(move || {
                r.fetch_add(1, Ordering::Relaxed);
            });
        }
        drain_main_thread_queue();
    };

    // ── PRIME window: mpsc block allocation + the process allocator's arena
    //    expansion reach steady state here, so the MEASURE window below sees a
    //    slope and not a step (module rustdoc).
    for _ in 0..n {
        churn();
    }

    let baseline = rss_bytes().unwrap_or(0);
    eprintln!(
        "[async-soak-B] baseline RSS (after the {n}-iteration prime window) = {baseline} bytes"
    );

    // ── MEASURE window.
    let mut hi_watermark = baseline;
    let mut series: Vec<(u64, u64)> = vec![(0, baseline)];
    for i in 0..n {
        churn();
        if i % 10_000 == 0 {
            if let Some(cur) = rss_bytes() {
                hi_watermark = hi_watermark.max(cur);
                series.push((i, cur));
            }
        }
    }

    let final_rss = rss_bytes().unwrap_or(0);
    hi_watermark = hi_watermark.max(final_rss);
    let growth = hi_watermark.saturating_sub(baseline);

    eprintln!(
        "[async-soak-B] final RSS = {final_rss} bytes; measure-window high-watermark = \
         {hi_watermark}; growth over the post-prime baseline = {growth} bytes ({} MiB); \
         ceiling = {} MiB\n[async-soak-B] measure-window series (iter, rss) = {series:?}",
        growth / (1024 * 1024),
        ceiling / (1024 * 1024),
    );

    // Liveness: every posted closure ran exactly once at drain (deferred FIFO).
    let expected = 2 * n * BATCH;
    assert_eq!(
        runs.load(Ordering::Relaxed),
        expected,
        "every posted closure must run exactly once at drain (real aggregator)"
    );

    // Band-aid-immune: REAL resident memory over the MEASURE window's post/drain
    // cycles stays bounded — no queued-Job or waker accumulation in the mpsc.
    assert!(
        growth < ceiling,
        "RSS grew {growth} bytes (measure-window high-watermark {hi_watermark} - \
         post-prime baseline {baseline}) over the {n} post/drain cycles of the MEASURE \
         window — exceeds the {} MiB ceiling. The allocator's one-time arena step is \
         amortized into the equally long PRIME window that ran first, so growth here is \
         a per-post SLOPE: queued-Job or waker accumulation in the MainThreadProxy \
         mpsc. Series (iter, rss): {series:?}",
        ceiling / (1024 * 1024)
    );
}
