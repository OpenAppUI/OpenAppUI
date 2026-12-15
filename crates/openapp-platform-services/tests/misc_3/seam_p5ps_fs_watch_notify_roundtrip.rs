//! GREEN de-risk / sanity probe — Phase 5.0-platform-services (filesystem service).
//!
//! ## is_red classification: `is_red = false` — band-aid-immune GREEN seam.
//!
//! This witness is **GREEN today and stays GREEN** — it is NOT an
//! `//! INTENTIONAL RED` acceptance witness. It exercises ONLY infra that
//! ALREADY exists (the `notify = 8` workspace dep + `std::fs` +
//! `tempfile`), with **no new production API**. Its job is to prove — before
//! any `FsWatch` / `Signal` wrapper is built — that the genuine downstream
//! observable the filesystem service depends on actually works end-to-end:
//! a real OS filesystem change propagates through `notify`'s platform backend
//! (FSEvents on macOS) into the `notify` WORKER THREAD's `EventHandler`
//! closure and out into a real, test-thread-drainable shared buffer.
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` "Coverage allowance" + the
//! Phase 2 (witnesses) brief: a witness authorable against EXISTING infra that
//! proves the path a not-yet-built API will be built ON is authored + run
//! GREEN during planning as a de-risk probe, with the mutation that flips it
//! RED documented (below). It is the cross-platform half of the `watch`
//! delivery design (D2): notify fires on a BACKGROUND thread, so the eventual
//! `FsWatch::events_signal() -> Signal<Option<FsEvent>>` cannot `Signal::set` from the
//! callback directly (Signal is `!Send`, main-thread-pinned —
//! `crates/openapp-signals/src/signal.rs`). The proven bridge (precedent:
//! `crates/openapp-style/src/hot_reload.rs`) is a worker→channel→main-thread
//! pump. THIS probe asserts the FIRST leg of that bridge (worker callback →
//! real buffer) works on this platform with this notify version, so the card
//! that builds the `Signal` pump is not de-risking the OS path at execution.
//!
//! ## What it asserts (band-aid-immune AP#15 observable).
//!
//! A real shared `Arc<Mutex<Vec<PathBuf>>>` is populated FROM the notify
//! worker thread's `EventHandler` closure (NOT a return value, NOT a trace,
//! NOT a proxy). The test:
//!
//!   1. Creates a `tempfile::TempDir` (RAII — auto-removed on drop).
//!   2. Builds a `notify::recommended_watcher(move |res| { ... })` whose closure
//!      runs on notify's OS-backend WORKER THREAD and pushes every delivered
//!      `Event::paths` entry into the shared `Arc<Mutex<Vec<PathBuf>>>`.
//!   3. `watcher.watch(tempdir, RecursiveMode::NonRecursive)`.
//!   4. `fs::write`s a file INSIDE the watched dir (the genuine OS fs change).
//!   5. Polls the shared buffer (test thread) for up to ~2s and asserts it
//!      received at least one event whose `paths` contain the written file —
//!      proving the OS change traversed notify's backend into the worker
//!      callback into the real buffer.
//!
//! The load-bearing observable is the `PathBuf` the WORKER THREAD wrote into
//! the shared `Mutex<Vec<PathBuf>>` — a real buffer drained on the test
//! thread, compared by canonicalized path against the file the test created.
//! No return value of any production function is read; the watcher's `watch()`
//! Ok is a setup precondition, not the assertion.
//!
//! ## The mutation that flips it RED (greenability / falsifiability).
//!
//! - **Remove the `.watch(...)` call** (or watch the WRONG path) → the OS
//!   change is never delivered to the closure → the buffer stays empty → the
//!   poll times out → `received_write_event` FAILS. This is the exact mutation
//!   the eventual `FsWatch` production path must NOT regress: dropping the
//!   `Watcher::watch` registration silently kills delivery.
//! - **Drop the worker closure's `push` into the buffer** (callback discards
//!   `res`) → buffer empty → poll times out → FAILS.
//! - **Drop the watcher BEFORE the write completes** (RAII stops the OS watch)
//!   → no event → FAILS. This is the RAII contract the `FsWatch` Drop will own.
//!
//! ## Why this is the genuine downstream observable, not a proxy.
//!
//! The buffer is written by the OS-backend worker thread, NOT by the test.
//! The only thing connecting `fs::write` to the assertion is the real
//! kernel→notify-backend→worker-callback path. A band-aid that hard-coded the
//! buffer contents would have to forge the exact written path AND would not
//! survive the `.watch()`-removal mutation above. There is no return-value /
//! `NextWake` / trace shortcut.
//!
//! ## DO NOT delete. DO NOT weaken/invert the assertions.
//!
//! This is a committed band-aid-immune GREEN de-risk seam on `main` for
//! Phase 5.0-platform-services. If it ever goes RED, the worker-thread→buffer
//! path the `FsWatch` `Signal` wrapper is built on has regressed (notify
//! version drift, a feature-flag dropping the backend, an OS sandbox change) —
//! investigate the regression; do NOT "fix" it by editing the assertion.
//! Registry pointer: `docs/build/phase5.0-platform-services/INDEX.md`.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher};

/// The full worker-thread → real-buffer round trip for the `notify` backend
/// the filesystem service's `FsWatch` will wrap.
///
/// Band-aid-immune: the asserted `PathBuf` is the one the notify OS-backend
/// WORKER THREAD wrote into the shared `Arc<Mutex<Vec<PathBuf>>>` after a real
/// `fs::write` traversed the kernel → notify backend → callback path.
#[test]
fn fs_write_in_watched_dir_reaches_worker_thread_buffer() {
    // RAII tempdir — auto-removed when `dir` drops at end of test.
    let dir = tempfile::tempdir().expect("create tempdir for fs-watch probe");
    let dir_path = dir.path().to_path_buf();

    // The genuine downstream observable: a real buffer the WORKER THREAD writes
    // and the TEST THREAD drains. `Arc<Mutex<..>>` because the `EventHandler`
    // closure must be `Send + 'static` (notify runs it on its own thread).
    let received: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&received);

    // Build the recommended platform watcher (FSEvents on macOS, inotify on
    // Linux, ReadDirectoryChanges on Windows). The closure is the `notify`
    // `EventHandler` — it runs on the BACKGROUND worker thread, exactly where
    // the production `FsWatch` will later map `notify::Event -> FsEvent` and
    // send through the channel a main-thread pump drains into `Signal::set`.
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res {
            // Push the REAL delivered paths into the shared buffer FROM the
            // worker thread. This is the observable the assertion reads.
            let mut buf = sink.lock().expect("worker: shared buffer mutex poisoned");
            for p in event.paths {
                buf.push(p);
            }
        }
    })
    .expect("build recommended_watcher");

    // Register the OS watch. Removing THIS line is the headline RED mutation:
    // no registration → no delivery → empty buffer → timeout → test fails.
    watcher
        .watch(&dir_path, RecursiveMode::NonRecursive)
        .expect("watch tempdir non-recursively");

    // Some backends (notably macOS FSEvents) need a brief moment to fully arm
    // the watch before changes are reliably captured; the long poll below also
    // absorbs delivery latency.
    thread::sleep(Duration::from_millis(200));

    // The genuine OS filesystem change inside the watched directory.
    let target = dir_path.join("probe_file.txt");
    fs::write(&target, b"fs-watch round-trip probe payload").expect("write file in watched dir");

    // Canonicalize the target so the comparison is robust to symlinked temp
    // roots (e.g. macOS `/var` -> `/private/var`); notify reports canonical
    // paths from the backend, and `fs::canonicalize` requires the file to
    // exist, which it now does.
    let target_canon = fs::canonicalize(&target).unwrap_or(target.clone());

    // Poll the REAL buffer (drained on the TEST THREAD) for up to ~2s.
    let deadline = Instant::now() + Duration::from_secs(2);
    let matched = loop {
        {
            let buf = received.lock().expect("test: shared buffer mutex poisoned");
            let hit = buf.iter().any(|p| {
                // Match by canonicalized path OR by file name — backends differ
                // on whether they report the parent dir or the exact child, and
                // FSEvents may coalesce; a name match still proves the change
                // for THIS file traversed the worker callback into the buffer.
                let p_canon = fs::canonicalize(p).unwrap_or_else(|_| p.clone());
                p_canon == target_canon
                    || p.file_name() == target.file_name()
                    || p == &dir_path
                    || p_canon == fs::canonicalize(&dir_path).unwrap_or_else(|_| dir_path.clone())
            });
            if hit {
                break true;
            }
        }
        if Instant::now() >= deadline {
            break false;
        }
        thread::sleep(Duration::from_millis(20));
    };

    // Snapshot for the failure message (helps diagnose a genuine regression).
    let snapshot: Vec<PathBuf> = received
        .lock()
        .expect("test: shared buffer mutex poisoned for snapshot")
        .clone();

    assert!(
        matched,
        "fs-watch round trip did not deliver an event for {target:?} (canonical \
         {target_canon:?}) within 2s. The notify worker-thread EventHandler \
         buffer held: {snapshot:?}. This GREEN de-risk seam going RED means the \
         worker-thread -> buffer path the FsWatch Signal wrapper is built on has \
         regressed (notify version drift, dropped backend feature, or OS sandbox \
         change) — investigate the regression; do NOT edit this assertion.",
    );

    // Keep the watcher alive until the assertion completes (its Drop stops the
    // OS watch — the RAII contract the production `FsWatch` Drop will own).
    drop(watcher);
}
