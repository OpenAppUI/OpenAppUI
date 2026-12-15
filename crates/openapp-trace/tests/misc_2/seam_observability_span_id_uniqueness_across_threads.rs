//! **P1.10.3 D5 — Span ID uniqueness across threads.**
//!
//! ## What this test pins
//!
//! Span IDs allocated by the openapp-trace `alloc_span_id` primitive
//! (re-exported as `__alloc_span_id` for macro-expanded code) MUST
//! be globally unique across the entire process — including under
//! concurrent allocation from multiple threads. The underlying
//! mechanism is a process-wide `AtomicU64` counter
//! (`crates/openapp-trace/src/span.rs:30 NEXT_SPAN_ID`) using
//! `fetch_add(1, Ordering::Relaxed)`. Each `fetch_add` is
//! atomic-and-non-zero (the counter starts at 1; overflow back to
//! 0 would require 2^64 calls and is documented as unreachable in
//! `span.rs:36-43`).
//!
//! ## Why allocating spans across threads matters even though
//! `span_enter!` is main-thread-only
//!
//! Per ARCH §15.2 + the `subscriber.rs` SAFETY doc, `dispatch` and
//! `set_subscriber` are main-thread-only — but `__alloc_span_id`
//! itself is thread-safe by design (atomic counter). The
//! main-thread restriction lives on the SUBSCRIBER side (the
//! `AtomicPtr<Box<dyn Subscriber + Send>>` swap), NOT on the
//! id-allocation side. Future runtime patterns (e.g. cross-thread
//! work-stealing where worker threads pre-allocate span ids and
//! marshal both the id AND the payload to the main thread for
//! emission) rely on `alloc_span_id` being safely callable from
//! any thread.
//!
//! D5 pins this contract directly: 4 threads × 1000 calls each =
//! 4000 ids; assert all 4000 are globally unique.
//!
//! ## Bug shape this catches
//!
//! - **A future refactor that introduces a non-atomic counter or
//!   per-thread caches without a uniqueness escape valve.** A
//!   "performance optimization" that buffers id allocation in
//!   thread-local batches but mis-aligns the batch boundaries
//!   would silently reuse ids across threads. D5 catches by
//!   asserting the 4000 collected ids form a strict superset of
//!   their unique-set's cardinality.
//! - **`Ordering::Relaxed` weakening to a non-atomic op.** Per
//!   the Rust Memory Model, `fetch_add(_, Relaxed)` IS atomic
//!   (Relaxed only weakens ordering w.r.t. other operations, NOT
//!   atomicity). A refactor that swaps to a non-atomic `+= 1`
//!   pattern would produce duplicate ids under concurrency. D5
//!   catches this race directly.
//! - **`NonZeroU64::new` panic on overflow.** The wrap-to-zero
//!   path is documented as unreachable but the `expect("span id
//!   counter must be non-zero")` would panic if reached. D5's
//!   4000-id stride does not exercise this path; the documented
//!   contract is "any future regression that forces wrap-to-zero
//!   surfaces as a panic in test rather than UB at runtime."
//!
//! ## Bug shape this catches that single-thread tests can't
//!
//! `span.rs::span_tests::alloc_returns_unique_ids` (the existing
//! single-threaded unit test) only exercises 2 ids on one thread.
//! It cannot catch:
//!
//! - Cross-thread races on the counter — these surface only
//!   under genuine concurrency.
//! - Per-thread caching shape regressions where ids are unique
//!   ON each thread but COLLIDE across threads.
//!
//! ## Test-support discipline (anti-pattern #2 foreign-type)
//!
//! D5 calls `__alloc_span_id` directly. This `pub`-but-
//! `#[doc(hidden)]` API is the macro-expansion shim from
//! `lib.rs:88-92`; it returns the public `SpanId` type which
//! exposes `as_u64() -> u64` for hashing into a uniqueness set.
//! No new __test-support accessor is required.
//!
//! ## Determinism (3-of-3 release deterministic)
//!
//! 4000 allocations of an `AtomicU64` counter across 4 threads
//! complete in ~50µs total. Total wall-clock dominated by the
//! `thread::scope` setup/teardown (~hundreds of µs) — well
//! below any flake-window. The uniqueness assertion is
//! deterministic by construction (all 4000 values produced by an
//! atomic monotonic counter MUST be unique — there is no
//! interleaving order that produces a duplicate).

#![deny(unsafe_code)]

use std::collections::HashSet;
use std::sync::Mutex;
use std::thread;

use openapp_trace::SpanId;

/// **D5 — 4 threads × 1000 spans concurrent: all IDs unique.**
///
/// Each thread allocates 1000 span ids via `__alloc_span_id` and
/// pushes them into a shared `Vec<SpanId>` under a Mutex (the
/// Mutex serializes the PUSH; the `__alloc_span_id` calls are
/// concurrent — that is where the contention is asserted).
/// After all threads join, the 4000 ids are inserted into a
/// `HashSet` and the cardinality is asserted to equal 4000.
///
/// Note: this test does NOT route through the singleton-worker
/// harness used by D1-D4. `__alloc_span_id` is thread-safe by
/// design (it does NOT touch the global subscriber slot or the
/// thread-local parent stack — see `span.rs:30-43`); the
/// `assert_main_thread()` check defends `dispatch` /
/// `set_subscriber` ONLY, not span-id allocation. We can call
/// `__alloc_span_id` directly from any thread without tripping
/// the safety contract.
#[test]
fn seam_observability_span_id_uniqueness_4_threads_1000_spans() {
    const N_THREADS: usize = 4;
    const N_PER_THREAD: usize = 1000;

    let collected: Mutex<Vec<SpanId>> = Mutex::new(Vec::with_capacity(N_THREADS * N_PER_THREAD));

    thread::scope(|s| {
        let mut handles = Vec::with_capacity(N_THREADS);
        for _ in 0..N_THREADS {
            let collected_ref = &collected;
            handles.push(s.spawn(move || {
                let mut local = Vec::with_capacity(N_PER_THREAD);
                for _ in 0..N_PER_THREAD {
                    let id = openapp_trace::__alloc_span_id();
                    local.push(id);
                }
                // Push under the lock — single contention point AFTER
                // the concurrent allocation completes.
                let mut guard = collected_ref.lock().expect("collected mutex poisoned");
                guard.extend(local);
            }));
        }
        // thread::scope ensures all handles join before this returns;
        // explicit join is unnecessary but documents intent.
        for h in handles {
            h.join().expect("worker thread panicked");
        }
    });

    let collected = collected.into_inner().expect("collected mutex poisoned");
    let total = collected.len();
    assert_eq!(
        total,
        N_THREADS * N_PER_THREAD,
        "expected {expected} ids collected across {N_THREADS} threads, \
         got {total}. Worker push path is dropping ids.",
        expected = N_THREADS * N_PER_THREAD,
    );

    // Hash all 4000 ids; assert cardinality == count.
    let mut set: HashSet<u64> = HashSet::with_capacity(total);
    for id in &collected {
        let raw = id.as_u64();
        assert!(
            set.insert(raw),
            "duplicate span id {raw} found across {N_THREADS} concurrent \
             threads. The atomic-counter discipline in span.rs:30 has \
             regressed — `fetch_add(1, Ordering::Relaxed)` MUST produce \
             unique values under concurrency. A refactor that introduced \
             per-thread caching without a uniqueness escape valve, or \
             swapped to a non-atomic increment, would surface here."
        );
    }

    assert_eq!(
        set.len(),
        total,
        "set cardinality {set_len} ≠ total ids {total}; duplicates present",
        set_len = set.len(),
    );
}

/// **D5 — strictly-monotonic id allocation order property
/// (per-thread observation).**
///
/// A weaker but related invariant scoped per-thread: within a
/// single thread's local id-allocation sequence, every observed
/// id is strictly greater than the previously-observed id. The
/// process-wide `AtomicU64::fetch_add` discipline guarantees
/// monotonic progression — even under interleaving from other
/// threads, the SAME thread's sequential `fetch_add` calls
/// observe strictly-increasing values.
///
/// We do NOT assert a process-wide contiguous range (a
/// concurrent test in the same process — including
/// `trace_tests.rs` running in parallel under cargo's default
/// multi-threaded test harness — may also allocate ids,
/// interleaving with this test's allocations and creating
/// "gaps" from this test's perspective). Per-thread monotonic
/// is the strongest invariant that does not require global
/// test serialization.
#[test]
fn seam_observability_span_id_strictly_increasing_per_thread() {
    const N_THREADS: usize = 4;
    const N_PER_THREAD: usize = 1000;

    let per_thread: Mutex<Vec<Vec<u64>>> = Mutex::new(Vec::with_capacity(N_THREADS));

    thread::scope(|s| {
        let mut handles = Vec::with_capacity(N_THREADS);
        for _ in 0..N_THREADS {
            let per_thread_ref = &per_thread;
            handles.push(s.spawn(move || {
                let mut local = Vec::with_capacity(N_PER_THREAD);
                for _ in 0..N_PER_THREAD {
                    local.push(openapp_trace::__alloc_span_id().as_u64());
                }
                let mut guard = per_thread_ref.lock().expect("mutex poisoned");
                guard.push(local);
            }));
        }
        for h in handles {
            h.join().expect("worker thread panicked");
        }
    });

    let per_thread = per_thread.into_inner().expect("mutex poisoned");
    assert_eq!(
        per_thread.len(),
        N_THREADS,
        "expected {N_THREADS} per-thread vecs"
    );

    for (t_idx, ids) in per_thread.iter().enumerate() {
        assert_eq!(
            ids.len(),
            N_PER_THREAD,
            "thread {t_idx} produced {} ids (expected {N_PER_THREAD})",
            ids.len()
        );
        // Per-thread strictly-increasing.
        for i in 1..ids.len() {
            assert!(
                ids[i] > ids[i - 1],
                "thread {t_idx}: id at idx {i} ({}) is not > prior id at idx {prev_i} ({}). \
                 Per-thread sequential `fetch_add(1)` MUST observe strictly-increasing \
                 values. A refactor that introduces non-atomic increment or per-thread \
                 caching would surface here.",
                ids[i],
                ids[i - 1],
                prev_i = i - 1,
            );
        }
    }
}
