//! P5.0.7 ACCEPTANCE TEST #3 (CRATES.md Crate 16 Test Strategy `:2691`) —
//! `main_thread_post` channel-poll round-trip: 100 background threads each post
//! via the `Send + Sync` `MainThreadProxy`; ONE `drain_main_thread_queue()`
//! runs all of them on the MAIN `ThreadId` within a single frame; ordering is
//! FIFO PER POSTING THREAD.
//! Card: P5.0.7 (docs/build/phase5.0/p5-0-07-v01-test-suite.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Band-aid-immune observable (AP#15): a REAL ordered buffer
//! (`Mutex<Vec<(usize, u32)>>`) the drained closures push into + the process
//! `ThreadId` each closure ran on — NOT a return value of `post`/`drain`, NOT a
//! flag the code flips, NOT a trace proxy.
//!
//!   - A "fix" that runs the closure inline at `post` time (skipping the queue)
//!     is caught by the post-must-DEFER snapshot (the log is EMPTY before drain).
//!   - A "fix" that runs the closures off the main thread is caught by the
//!     per-closure `current().id() == main_id` record + assertion.
//!   - A "fix" that reorders a single thread's posts is caught by the
//!     FIFO-per-thread ascending-`seq` check (grouped by posting-thread index).
//!
//! Cross-thread interleave is UNSPECIFIED (the spec says FIFO *per posting
//! thread*), so the check groups by thread index `k` and only requires each
//! group's `seq` to be strictly ascending — never a global order.
//!
//! is_red = false — GREEN acceptance test of the finished post/drain bodies
//! (P5.0.6). Authored at execution against the real API.
//!
//! # The `Send + Sync` proxy path (card §3.3)
//!
//! The workers reach the queue through the free fn `main_thread_post`, which
//! resolves the process-global `MainThreadProxy` (the `Send + Sync` event-loop
//! primitive) and `post`s onto it — NEVER the `!Send` `Spawner` `thread_local!`.
//! That this compiles and works FROM 100 background threads IS the proof that
//! the marshal path rides the `Send + Sync` proxy, not the `Spawner` `Arc`.
//!
//! RUN with `--test-threads=1`: `install_spawner` writes the process-global
//! `MainThreadProxy` `OnceLock` (first install wins); serializing keeps a
//! sibling test from racing on that shared global slot.

use openapp_async::{drain_main_thread_queue, install_spawner, main_thread_post, Spawner};
use std::sync::{Arc, Mutex};
use std::thread::{self, ThreadId};

/// Minimal in-test `Spawner` — `install_spawner` needs SOME `Arc<dyn Spawner>`
/// to also install the `MainThreadProxy` this witness exercises. The `spawn_*`
/// methods are never called here (only the proxy/queue path is under test).
struct QueueOnlySpawner;
impl Spawner for QueueOnlySpawner {
    fn spawn_local(&self, _fut: openapp_async::LocalBoxFuture<'static, ()>) {
        unreachable!("round-trip witness never spawns a future");
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("round-trip witness never spawns a closure");
    }
}

const THREADS: usize = 100;
const POSTS_PER_THREAD: u32 = 5;

#[test]
fn hundred_threads_post_then_one_drain_is_fifo_per_thread_on_main() {
    install_spawner(Arc::new(QueueOnlySpawner)); // also installs the MainThreadProxy

    // Record the MAIN ThreadId — the install/drain thread is "the main thread".
    let main_id = thread::current().id();

    // The shared ordered buffer: each drained closure pushes (posting-thread
    // index k, its per-thread sequence number) + the ThreadId it ran on.
    let log: Arc<Mutex<Vec<(usize, u32)>>> = Arc::new(Mutex::new(Vec::new()));
    // The ThreadId each drained closure observed at run time (must be main_id).
    let ran_on: Arc<Mutex<Vec<ThreadId>>> = Arc::new(Mutex::new(Vec::new()));

    // Spawn 100 REAL background threads; each posts POSTS_PER_THREAD ordered
    // closures via `main_thread_post` (the Send + Sync proxy path).
    let mut handles = Vec::with_capacity(THREADS);
    for k in 0..THREADS {
        let log = log.clone();
        let ran_on = ran_on.clone();
        handles.push(thread::spawn(move || {
            for seq in 0..POSTS_PER_THREAD {
                let log = log.clone();
                let ran_on = ran_on.clone();
                main_thread_post(move || {
                    // Recorded at RUN time (during drain). The ThreadId must be
                    // the main thread; the (k, seq) records FIFO-per-thread order.
                    ran_on
                        .lock()
                        .expect("ran_on poisoned")
                        .push(thread::current().id());
                    log.lock().expect("log poisoned").push((k, seq));
                });
            }
        }));
    }

    // Join all workers: every post is now ENQUEUED (but not yet run — post DEFERS).
    for h in handles {
        h.join().expect("a posting worker thread panicked");
    }

    // Band-aid-immune: post DEFERS — nothing has run before the drain.
    assert!(
        log.lock().expect("log poisoned").is_empty(),
        "main_thread_post must DEFER: no closure may run before drain_main_thread_queue()"
    );

    // ONE drain (one frame) runs all THREADS * POSTS_PER_THREAD closures on the
    // main thread.
    drain_main_thread_queue();

    let log = log.lock().expect("log poisoned");
    let ran_on = ran_on.lock().expect("ran_on poisoned");

    let expected_total = THREADS * POSTS_PER_THREAD as usize;
    assert_eq!(
        log.len(),
        expected_total,
        "ONE drain must run ALL {expected_total} posted closures (within a single frame)"
    );

    // Band-aid-immune (a): every drained closure ran on the MAIN thread.
    assert!(
        ran_on.iter().all(|id| *id == main_id),
        "every drained closure MUST run on the main thread (the drain thread), not a worker"
    );

    // Band-aid-immune (b): FIFO PER POSTING THREAD — group by thread index k,
    // assert each group's seq is strictly ascending (0,1,2,3,4). Cross-thread
    // interleave is unspecified and NOT asserted.
    let mut last_seq: Vec<Option<u32>> = vec![None; THREADS];
    let mut seen: Vec<u32> = vec![0; THREADS];
    for &(k, seq) in log.iter() {
        if let Some(prev) = last_seq[k] {
            assert!(
                seq > prev,
                "FIFO-per-thread violated for posting thread {k}: saw seq {seq} after {prev}"
            );
        }
        last_seq[k] = Some(seq);
        seen[k] += 1;
    }

    // And every thread's full run of posts arrived (no drops).
    for (k, &c) in seen.iter().enumerate() {
        assert_eq!(
            c, POSTS_PER_THREAD,
            "posting thread {k} must have all {POSTS_PER_THREAD} of its posts drained, got {c}"
        );
    }
}
