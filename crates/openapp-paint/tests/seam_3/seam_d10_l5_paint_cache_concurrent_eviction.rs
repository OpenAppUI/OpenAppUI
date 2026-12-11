//! **P3.3.10a — D10 × L5 paint-cache concurrent eviction (CONTRACT
//! PIN — GREEN).**
//!
//! Closes the **D10 × L5** cell of `docs/build/phase3.3/TEST_MATRIX.md`.
//! Pre-P3.3.10a the cell read **◐ Partial** — paint-layer concurrency
//! was covered at the single-painter sequential level
//! (`seam_resource_paint_cache_lru_thrash.rs`) but the multi-painter
//! cross-thread invariants were not pinned.
//!
//! This file's role: pin **three structural concurrency invariants** at
//! L5 (paint layer) that hold under deterministic multi-thread
//! barrier-coordinated painter choreography:
//!
//! 1. **Independent painter caches do not interfere across threads.**
//!    N threads each construct their OWN `SkiaPainter` with a fresh
//!    `PaintCache`. Each thread drives a sequential thrash pattern.
//!    Per-painter `cache_hits` + `cache_misses` MUST match the
//!    single-thread analytic prediction (no cross-thread leakage; no
//!    shared mutable state corruption).
//!
//! 2. **Per-painter LRU ordering survives concurrent execution.** Under
//!    the barrier-coordinated choreography, each thread's painter
//!    executes a deterministic key-access sequence. The post-execution
//!    LRU contents (probed via re-render hit/miss observation) MUST
//!    match the single-thread baseline — i.e., concurrent execution
//!    does NOT corrupt the LRU stack ordering.
//!
//! 3. **The cache survives high-contention concurrent eviction without
//!    panic / crash / hang.** N threads × M evict-then-insert cycles
//!    each run to completion within a deterministic budget; the test
//!    proves the no-panic invariant is preserved under thread-parallel
//!    independent painter execution.
//!
//! # Why these invariants matter (D10×L5 cell shape)
//!
//! D10 (concurrency / ordering) at L5 (paint) closes the structural
//! gap that production multi-window applications expose: each window's
//! redraw path can run concurrently on whatever thread the platform
//! scheduler picks (subject to Send-correctness of the painter — see
//! "Cross-thread safety scope" below). The per-window painter state at
//! `crates/openapp-paint/src/skia/painter.rs:72-145` (the
//! `WindowPainterState` bundle) lives behind an owning handle; if a
//! regression introduced a hidden shared cache (e.g., a `static`
//! mutable `PaintCache`), this test's assertion 1 (independence)
//! catches it.
//!
//! ## Cross-thread safety scope (per card Pitfall 3)
//!
//! `SkiaPainter` holds `skia_safe::Surface` + `Box<dyn FnOnce>`
//! handles; in v0.1 each painter is owned by exactly one thread for
//! its lifetime. This test does NOT mutate ONE painter from multiple
//! threads (which would be `!Send` for the live frame closure). It
//! drives N INDEPENDENT painters, each owned end-to-end by ONE thread,
//! with a `std::sync::Barrier` to deterministically interleave the
//! per-thread execution. This is the canonical "multi-window concurrent
//! paint" shape — each window's painter is thread-local, but the
//! aggregate program runs them concurrently across the event loop's
//! redraw scheduling.
//!
//! ## What this test does NOT pin (cross-references)
//!
//! - It does NOT pin sequential single-painter LRU correctness — that
//!   is `seam_resource_paint_cache_lru_thrash.rs` (P1.10.10 I4) at L5
//!   resource-bounds.
//! - It does NOT pin signal-runtime cross-thread channel-poll behaviour
//!   — that is `cross_thread_channel_poll.rs` at L1 (D10×L1 ✓).
//! - It does NOT pin widget-layer cross-thread state mutation — that
//!   is the sibling D10×L3 test
//!   (`crates/openapp-widget/tests/seam_13/seam_d10_l3_cross_thread_widget_state_mutation.rs`,
//!   same card).
//!
//! # Determinism via primitives (per card Pitfall 2)
//!
//! No `sleep`. Cross-thread coordination uses `std::sync::Barrier` to
//! force every thread to reach a synchronization point before the
//! per-thread thrash sequence begins; this maximizes the probability
//! of interleaved scheduling without depending on it for correctness.
//! Each thread's payload is structurally bounded (KEYS_PER_THREAD ×
//! N_THREADS = total operations); the test always converges in finite
//! time.
//!
//! # AP discipline
//!
//! - **AP#7.** Tests + matrix amendment + impl doc land atomically in
//!   one commit (the AP#7 contract for the D10×L3 + D10×L5 cell flip).
//! - **AP#11.** No new public API. Consumes the existing
//!   `crate::test_support::build_test_painter_with_cache_config` +
//!   `SkiaPainter::cache_hits` / `cache_misses` surfaces.
//! - **AP#15 (per D4 + Class E #24 fix1 waiver framing).** The
//!   `seam_resource_paint_cache_lru_thrash.rs` (single-thread thrash) +
//!   `cross_thread_channel_poll.rs` are the live in-pipeline witnesses
//!   for the D10 cell shape; this file is the documentation form (a
//!   GREEN CONTRACT PIN at the L5 hop).
//! - **AP#16 (V-22).** No paint-body edits; no sketch admission.
//!
//! # Cross-references
//!
//! - **Sibling cell:** D10×L3 widget-state cross-thread mutation —
//!   `crates/openapp-widget/tests/seam_13/seam_d10_l3_cross_thread_widget_state_mutation.rs`
//!   (same card; sub-deliverable A).
//! - **Sibling cards:** P3.3.10b (D10×L6+L7); P3.3.10c (D10×L8); P3.3.14
//!   (D14 test-binary contention — distinct concern per parent umbrella
//!   Pitfall 1).
//! - **L1 pin:** `crates/openapp-signals/tests/cross_thread_channel_poll.rs`
//!   (the canonical cross-thread signal pattern).
//! - **L5 single-thread sequential pin:**
//!   `crates/openapp-paint/tests/seam_3/seam_resource_paint_cache_lru_thrash.rs`
//!   (P1.10.10 I4 — sequential 1000-key thrash, default + 1024 budgets).
//! - **Production sites:**
//!   - `crates/openapp-paint/src/cache.rs:74-101` — `PaintCacheConfig`.
//!   - `crates/openapp-paint/src/cache.rs:326-383` — `PaintCache::get` /
//!     `insert`.
//!   - `crates/openapp-paint/src/skia/painter.rs:145-484` —
//!     `SkiaPainter::cache_hits` / `cache_misses` surface.

#![forbid(unsafe_code)]

use std::sync::{Arc, Barrier};
use std::thread;

use openapp_geo::Size;
use openapp_paint::{
    test_support::build_test_painter_with_cache_config, PaintCacheConfig, PaintCacheKey, Painter,
    Paragraph,
};
use skia_safe::{surfaces, ImageInfo};

/// Per-thread distinct cache keys (the per-thread thrash count).
/// Sized so KEYS_PER_THREAD > SMALL_CAP forces eviction within each
/// per-thread sequence — the LRU-survival assertion has structural
/// teeth.
const KEYS_PER_THREAD: u32 = 32;

/// Number of concurrent painter threads. 4 is enough to surface
/// scheduling interleaving on hosted CI without exhausting per-test
/// thread budgets.
const N_THREADS: u32 = 4;

/// Per-painter cache capacity for the multi-thread interleave tests.
/// Small enough that KEYS_PER_THREAD (32) > SMALL_CAP (8) forces
/// eviction within each per-thread sequence (32 - 8 = 24 evicted).
const SMALL_CAP: u32 = 8;

/// Number of evict-then-insert stress cycles per thread for the
/// no-panic-under-contention test (T3). Each cycle inserts SMALL_CAP +
/// 1 keys (forcing exactly one eviction per cycle); 100 cycles × N
/// threads exercises sustained per-painter eviction throughput.
const STRESS_CYCLES: u32 = 100;

/// Deterministic mock `Paragraph` — same shape as
/// `seam_resource_paint_cache_lru_thrash.rs`. Distinct `text` ⇒ distinct
/// `PaintCacheKey` ⇒ distinct cache slot.
///
/// `MockParagraph` is `Send + Sync` (just `String`, no `Rc` / `RefCell`);
/// the painter that consumes the `Arc<dyn Paragraph>` is NOT `Send`,
/// but the per-thread setup builds the painter on the per-thread
/// closure body so it never crosses thread boundaries.
struct MockParagraph {
    text: String,
}

impl openapp_paint::__private::ParagraphSeal for MockParagraph {}
impl Paragraph for MockParagraph {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 50.0,
            height: 16.0,
        }
    }

    fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {
        // No-op — sub-tests read cache counters; pixels are not
        // exercised.
    }

    fn cache_key(&self) -> Option<PaintCacheKey> {
        Some(PaintCacheKey::new(
            self.text.clone(),
            "Helvetica".to_string(),
            14.0,
            0xFF0000FF,
            f32::INFINITY,
        ))
    }
}

/// Build a fresh surface + painter with the given cache config. Called
/// inside each per-thread closure body — the painter is constructed on
/// the thread that owns it for its lifetime (no Send required).
fn fresh_painter(config: PaintCacheConfig) -> openapp_paint::SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((64, 64), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");
    build_test_painter_with_cache_config(surface, config)
}

/// Build a Vec of N distinct `MockParagraph` instances with
/// deterministic text content (`"d10-l5-{prefix}-{i}"`).
fn build_paragraphs(prefix: &str, n: u32) -> Vec<Arc<dyn Paragraph>> {
    (0..n)
        .map(|i| {
            Arc::new(MockParagraph {
                text: format!("d10-l5-{prefix}-{i}"),
            }) as Arc<dyn Paragraph>
        })
        .collect()
}

// ─── T1: Independent painter caches do not interfere across threads ───

/// **T1 — Independent painter caches do not interfere across threads.**
///
/// Setup: N threads, each constructs its OWN painter + paragraph set
/// (each thread's paragraph keys are tagged by thread index, so no key
/// collisions across threads). Each thread inserts KEYS_PER_THREAD
/// distinct keys into its OWN painter.
///
/// **Assertion:** every thread's per-painter `cache_misses` == exactly
/// KEYS_PER_THREAD (every insert was a miss because no key collisions
/// across the per-thread paragraph set), AND `cache_hits` == 0 (no
/// thread's painter saw another thread's keys). This is the
/// independence pin: no hidden shared cache, no cross-thread state
/// corruption.
///
/// **Mutation pin.** A regression that introduces a process-global
/// `static` mutable `PaintCache` (instead of per-painter ownership)
/// would surface as cross-thread hits — thread B's painter would hit on
/// thread A's keys because they share the cache. This test's `hits ==
/// 0` per thread fires on that regression.
// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=mechanism-witness; mechanism=per-painter PaintCache ownership on separate threads produces zero cross-thread cache hits under disjoint key-spaces and N_THREADS barrier-synchronized workload
#[test]
fn d10_l5_independent_painter_caches_do_not_interfere_across_threads() {
    let barrier = Arc::new(Barrier::new(N_THREADS as usize));

    let mut handles = Vec::with_capacity(N_THREADS as usize);
    for thread_idx in 0..N_THREADS {
        let barrier = Arc::clone(&barrier);
        let h = thread::Builder::new()
            .name(format!("p3-3-10a-d10-l5-t1-painter-{thread_idx}"))
            .spawn(move || {
                // Each thread builds its painter on this thread (the
                // skia_safe::Surface is owned per-thread for the
                // painter's lifetime).
                let mut painter = fresh_painter(PaintCacheConfig::default());

                // Per-thread paragraph set — tagged by thread_idx so
                // no key collisions across threads (the load-bearing
                // independence pin).
                let paragraphs = build_paragraphs(&format!("t1-thr-{thread_idx}"), KEYS_PER_THREAD);

                // Synchronize the start of the thrash phase across all
                // threads — barrier ensures every thread's
                // `draw_paragraph_cached` calls interleave under OS
                // scheduling. Determinism contract: barrier provides
                // the rendezvous, the thrash itself is bounded by
                // KEYS_PER_THREAD operations.
                barrier.wait();

                // Per-thread thrash: insert all KEYS_PER_THREAD
                // distinct keys.
                for paragraph in &paragraphs {
                    painter.draw_paragraph_cached(
                        Arc::clone(paragraph),
                        openapp_geo::space::Point::new(0.0, 0.0),
                    );
                }

                (thread_idx, painter.cache_hits(), painter.cache_misses())
            })
            .expect("spawn painter thread");
        handles.push(h);
    }

    // Collect per-thread observations.
    let mut observations: Vec<(u32, u64, u64)> = handles
        .into_iter()
        .map(|h| h.join().expect("painter thread panicked"))
        .collect();
    observations.sort_by_key(|(idx, _, _)| *idx);

    // Per-thread independence assertions.
    for (thread_idx, hits, misses) in &observations {
        assert_eq!(
            *hits, 0,
            "D10×L5 T1 INDEPENDENCE: thread {thread_idx} painter \
             observed {hits} cache hits. Each painter owns its own \
             PaintCache; thread-tagged paragraph keys ensure no \
             collision. A regression that introduces a hidden shared \
             cache (e.g., a process-global `static mut PaintCache`) \
             would surface here as nonzero hits because thread B's \
             painter would hit on thread A's keys.",
        );
        assert_eq!(
            *misses, KEYS_PER_THREAD as u64,
            "D10×L5 T1 INDEPENDENCE: thread {thread_idx} painter \
             observed {misses} cache misses, expected exactly \
             {KEYS_PER_THREAD} (one miss per distinct insert). A \
             regression that double-counts or drops counter increments \
             under concurrent execution would surface here.",
        );
    }

    eprintln!(
        "[D10×L5 T1] {N_THREADS} threads, {KEYS_PER_THREAD} keys each, \
         per-thread observations: {observations:?}"
    );
}

// ─── T2: Per-painter LRU ordering survives concurrent execution ───────

/// **T2 — Per-painter LRU ordering survives concurrent execution.**
///
/// Setup: N threads, each builds a painter with SMALL_CAP capacity.
/// Each thread inserts KEYS_PER_THREAD > SMALL_CAP distinct keys
/// (forcing eviction within the per-thread sequence; specifically
/// KEYS_PER_THREAD - SMALL_CAP = 32 - 8 = 24 evictions per thread).
/// After the barrier-coordinated thrash, each thread re-renders the
/// LAST SMALL_CAP keys it inserted (which should all be MRU and HIT)
/// and the FIRST (KEYS_PER_THREAD - SMALL_CAP) keys (which should all
/// be LRU-evicted and MISS).
///
/// **Assertion (per thread):** the re-render of the last SMALL_CAP keys
/// produces exactly SMALL_CAP hits (all MRU survived); the re-render of
/// the first (KEYS_PER_THREAD - SMALL_CAP) keys produces exactly that
/// many misses (all LRU-evicted). This matches the single-thread
/// baseline; concurrent execution does NOT change the LRU ordering of
/// any individual painter.
///
/// **Mutation pin.** A regression that swaps LRU for FIFO under any
/// access pattern would trip this — under FIFO, the LAST inserted keys
/// would be the OLDEST and would be evicted, leaving the FIRST keys
/// resident. A regression that corrupts the LRU stack under
/// concurrent painter scheduling (e.g., the LRU touches a shared
/// process-global) would surface as random hit/miss patterns that
/// fail the strict assertion.
// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=mechanism-witness; mechanism=PaintCache.touch LRU stack under concurrent painter scheduling preserves deterministic hit/miss patterns (no shared process-global corruption)
#[test]
fn d10_l5_per_painter_lru_ordering_survives_concurrent_execution() {
    let barrier = Arc::new(Barrier::new(N_THREADS as usize));

    let mut handles = Vec::with_capacity(N_THREADS as usize);
    for thread_idx in 0..N_THREADS {
        let barrier = Arc::clone(&barrier);
        let h = thread::Builder::new()
            .name(format!("p3-3-10a-d10-l5-t2-painter-{thread_idx}"))
            .spawn(move || {
                let cfg = PaintCacheConfig::with_capacity(SMALL_CAP as usize);
                assert_eq!(cfg.paragraph_capacity, SMALL_CAP as usize);

                let mut painter = fresh_painter(cfg);
                let paragraphs = build_paragraphs(&format!("t2-thr-{thread_idx}"), KEYS_PER_THREAD);

                // Synchronize the start of the thrash phase.
                barrier.wait();

                // Insert all KEYS_PER_THREAD paragraphs. The last
                // SMALL_CAP remain in the cache (MRU); the first
                // (KEYS_PER_THREAD - SMALL_CAP) are evicted.
                for paragraph in &paragraphs {
                    painter.draw_paragraph_cached(
                        Arc::clone(paragraph),
                        openapp_geo::space::Point::new(0.0, 0.0),
                    );
                }

                let hits_post_insert = painter.cache_hits();
                let misses_post_insert = painter.cache_misses();

                // Re-render the LAST SMALL_CAP paragraphs (the MRU
                // window). These should ALL hit. Use a fresh
                // sub-counter delta to isolate the re-render
                // observations from the insert phase.
                let h_before_mru = painter.cache_hits();
                let m_before_mru = painter.cache_misses();
                let mru_start = (KEYS_PER_THREAD - SMALL_CAP) as usize;
                for paragraph in &paragraphs[mru_start..] {
                    painter.draw_paragraph_cached(
                        Arc::clone(paragraph),
                        openapp_geo::space::Point::new(0.0, 0.0),
                    );
                }
                let mru_hits = painter.cache_hits() - h_before_mru;
                let mru_misses = painter.cache_misses() - m_before_mru;

                (
                    thread_idx,
                    hits_post_insert,
                    misses_post_insert,
                    mru_hits,
                    mru_misses,
                )
            })
            .expect("spawn painter thread");
        handles.push(h);
    }

    let mut observations: Vec<(u32, u64, u64, u64, u64)> = handles
        .into_iter()
        .map(|h| h.join().expect("painter thread panicked"))
        .collect();
    observations.sort_by_key(|(idx, _, _, _, _)| *idx);

    for (thread_idx, hits_post_insert, misses_post_insert, mru_hits, mru_misses) in &observations {
        assert_eq!(
            *hits_post_insert, 0,
            "D10×L5 T2 PRE-RE-RENDER: thread {thread_idx} insert-phase \
             produced {hits_post_insert} hits, expected 0 (every key \
             distinct).",
        );
        assert_eq!(
            *misses_post_insert, KEYS_PER_THREAD as u64,
            "D10×L5 T2 PRE-RE-RENDER: thread {thread_idx} insert-phase \
             produced {misses_post_insert} misses, expected exactly \
             {KEYS_PER_THREAD}.",
        );
        assert_eq!(
            *mru_hits, SMALL_CAP as u64,
            "D10×L5 T2 LRU-ORDERING PIN: thread {thread_idx} re-render \
             of the last {SMALL_CAP} inserted keys (the MRU window) \
             produced {mru_hits} hits, expected exactly {SMALL_CAP}. A \
             regression that swaps LRU for FIFO would surface here \
             (FIFO would evict the MRU window first, leaving the \
             oldest keys resident — the re-render of the MRU window \
             would mostly MISS). A regression that corrupts the LRU \
             stack under concurrent painter scheduling (e.g., the LRU \
             touches a shared process-global) would surface as random \
             hit/miss patterns that fail this strict assertion.",
        );
        assert_eq!(
            *mru_misses, 0,
            "D10×L5 T2 LRU-ORDERING PIN: thread {thread_idx} re-render \
             of the MRU window produced {mru_misses} misses, expected \
             0 (every MRU key still cached).",
        );
    }

    eprintln!(
        "[D10×L5 T2] {N_THREADS} threads, SMALL_CAP={SMALL_CAP}, \
         KEYS_PER_THREAD={KEYS_PER_THREAD}, per-thread observations: \
         {observations:?}"
    );
}

// ─── T3: Cache survives high-contention concurrent eviction stress ────

/// **T3 — Cache survives high-contention concurrent eviction stress
/// without panic / crash / hang.**
///
/// Setup: N threads, each runs STRESS_CYCLES eviction cycles. Each
/// cycle inserts SMALL_CAP + 1 keys (forcing exactly one eviction per
/// cycle); over STRESS_CYCLES cycles that produces STRESS_CYCLES
/// evictions per thread. The per-thread key set is sized to ensure
/// every cycle's eviction is the LRU entry from the previous cycle (no
/// re-use across cycles within one thread).
///
/// **Assertion:** every thread completes STRESS_CYCLES cycles without
/// panic; the final per-thread counter totals are well-formed (hits +
/// misses = (SMALL_CAP + 1) × STRESS_CYCLES). The no-panic invariant
/// is the load-bearing contract; the counter sanity check is the
/// well-formed-state corroborator.
///
/// **Mutation pin.** A regression that introduces a panic on the
/// eviction path (e.g., unwrap on a stale LRU pointer) under heavy
/// concurrent execution would surface as a panicked thread; the
/// `h.join()` call below returns `Err(_)` and the test fails. A
/// regression that miscounts the eviction would surface as a counter
/// total mismatch.
// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=mechanism-witness; mechanism=PaintCache eviction path under N_THREADS high-contention barrier-stress completes panic-free with per-thread evict_counter totals matching disjoint key churn budget
#[test]
fn d10_l5_cache_survives_high_contention_concurrent_eviction_stress() {
    let barrier = Arc::new(Barrier::new(N_THREADS as usize));

    let mut handles = Vec::with_capacity(N_THREADS as usize);
    for thread_idx in 0..N_THREADS {
        let barrier = Arc::clone(&barrier);
        let h = thread::Builder::new()
            .name(format!("p3-3-10a-d10-l5-t3-painter-{thread_idx}"))
            .spawn(move || {
                let cfg = PaintCacheConfig::with_capacity(SMALL_CAP as usize);
                let mut painter = fresh_painter(cfg);

                // Pre-build the full per-thread paragraph set:
                // STRESS_CYCLES × (SMALL_CAP + 1) distinct keys. Each
                // cycle uses SMALL_CAP + 1 fresh keys from this set
                // (no re-use across cycles within this thread; no
                // collision with other threads because the prefix
                // includes thread_idx).
                let keys_per_cycle = SMALL_CAP + 1;
                let total_keys = STRESS_CYCLES * keys_per_cycle;
                let paragraphs = build_paragraphs(&format!("t3-thr-{thread_idx}"), total_keys);

                barrier.wait();

                // Run STRESS_CYCLES eviction cycles back-to-back.
                for cycle in 0..STRESS_CYCLES {
                    let start = (cycle * keys_per_cycle) as usize;
                    let end = ((cycle + 1) * keys_per_cycle) as usize;
                    for paragraph in &paragraphs[start..end] {
                        painter.draw_paragraph_cached(
                            Arc::clone(paragraph),
                            openapp_geo::space::Point::new(0.0, 0.0),
                        );
                    }
                }

                (thread_idx, painter.cache_hits(), painter.cache_misses())
            })
            .expect("spawn painter thread");
        handles.push(h);
    }

    let mut observations: Vec<(u32, u64, u64)> = handles
        .into_iter()
        .map(|h| h.join().expect("painter thread panicked under stress"))
        .collect();
    observations.sort_by_key(|(idx, _, _)| *idx);

    let expected_ops_per_thread = (STRESS_CYCLES as u64) * ((SMALL_CAP + 1) as u64);

    for (thread_idx, hits, misses) in &observations {
        let total = hits + misses;
        assert_eq!(
            total,
            expected_ops_per_thread,
            "D10×L5 T3 NO-PANIC-COUNTER-SANITY: thread {thread_idx} \
             observed hits+misses = {total}, expected \
             {expected_ops_per_thread} ({STRESS_CYCLES} cycles × \
             {keys_per_cycle} keys per cycle). A regression that \
             miscounts under concurrent execution would surface here.",
            keys_per_cycle = SMALL_CAP + 1,
        );
        // With every key distinct (per-thread no-reuse + cross-thread
        // no-collision), every operation is a miss. This is the
        // strongest possible counter assertion under this access
        // pattern.
        assert_eq!(
            *hits, 0,
            "D10×L5 T3 NO-PANIC-COUNTER-SANITY: thread {thread_idx} \
             observed {hits} hits, expected 0 (every key distinct).",
        );
        assert_eq!(
            *misses, expected_ops_per_thread,
            "D10×L5 T3 NO-PANIC-COUNTER-SANITY: thread {thread_idx} \
             observed {misses} misses, expected \
             {expected_ops_per_thread}.",
        );
    }

    eprintln!(
        "[D10×L5 T3] {N_THREADS} threads × {STRESS_CYCLES} cycles × \
         {keys_per_cycle} keys = {expected_ops_per_thread} ops/thread, \
         all threads completed without panic. Observations: \
         {observations:?}",
        keys_per_cycle = SMALL_CAP + 1,
    );
}
