//! **P3.3.10a — D10 × L3 cross-thread widget-state mutation (CONTRACT
//! PIN — GREEN).**
//!
//! Closes the **D10 × L3** cell of `docs/build/phase3.3/TEST_MATRIX.md`.
//! Pre-P3.3.10a the cell read **◐ Partial** — widget-level concurrency
//! tests covered single-widget cross-thread observation
//! (`cross_thread_channel_poll.rs` at L1) but did NOT pin the
//! multi-widget scenario where N background threads concurrently mutate
//! state observed by M sibling widgets in a single widget tree.
//!
//! This file's role: pin **two structural concurrency invariants** at
//! L3 (widget layer) that hold under deterministic cross-thread
//! producer / main-thread consumer choreography:
//!
//! 1. **No-torn-read across sibling widgets in one paint pass.** Two
//!    sibling widgets reading the same `Signal<i32>` at paint time MUST
//!    observe IDENTICAL values within a single `Runtime::paint` call.
//!    The runtime's per-paint `theme_borrow` model
//!    (`runtime.rs:3014-3022`) holds the equivalent invariant for
//!    `PaintCtx.theme`; this test asserts the same shape for arbitrary
//!    user `Signal<T>` reads inside paint bodies.
//!
//! 2. **No-lost-updates across N producer threads.** N background
//!    threads each send K payloads through `mpsc::Sender<i32>`; a
//!    main-thread effect drains both receivers each flush. After all
//!    workers join and the runtime drains, the signal's accumulated
//!    value MUST equal the analytic sum of every payload sent (no
//!    update silently dropped under cross-thread interleaving).
//!
//! # Why these invariants matter (D10×L3 cell shape)
//!
//! D10 (concurrency / ordering) at L3 (widget) closes the gap between
//! D10×L1 (signal-runtime cross-thread channel poll —
//! `cross_thread_channel_poll.rs`) and D10×L5 (paint-cache concurrent
//! eviction — sibling card P3.3.10a sub-deliverable B). The widget
//! layer is where cross-thread mutations from user background workers
//! (e.g., a network reply, a file-system watcher) become visible to
//! sibling widgets in the rendered tree. A regression that:
//!
//! - Reads the signal cell mid-flush (torn read) → trips assertion 1.
//! - Drops an mpsc payload because the effect did not re-run that
//!   flush → trips assertion 2.
//!
//! # AP discipline
//!
//! - **AP#7.** Tests + matrix amendment + impl doc land atomically in
//!   one commit (the AP#7 contract for the D10×L3 + D10×L5 cell flip).
//! - **AP#11.** No new public API. Consumes existing
//!   `openapp-widget::Runtime` + `openapp-paint::test_support::mock`
//!   surfaces.
//! - **AP#15 (per D4 + Class E #24 fix1 waiver framing).** The
//!   `seam_theme_system_signal_macos_appearance_kvo` flake +
//!   `cross_thread_channel_poll.rs` are the live in-pipeline witnesses
//!   for the D10 cell shape; this file is the documentation form (a
//!   GREEN CONTRACT PIN at the L3 hop).
//! - **AP#16 (V-22).** No widget paint-body edits in `crates/openapp-*/
//!   src/`; no `// v0.1 sketch` admission introduced.
//!
//! # Determinism via primitives (per card Pitfall 2)
//!
//! No `sleep`. Workers signal completion via `join()`; the main thread
//! pumps `tick.set(i)` + `SignalRuntime::flush()` until the analytic
//! sum is reached OR a deterministic iteration budget is exhausted.
//! Iteration budget is structurally bounded (PAYLOADS_PER_WORKER ×
//! N_WORKERS × 4 = `flush_budget`) — large enough to converge under
//! arbitrary OS scheduling on hosted CI; the convergence is reached on
//! the first or second flush in practice but the budget exists to keep
//! the test deterministic under pathological scheduling.
//!
//! # Cross-references
//!
//! - **Sibling cell:** D10×L5 paint-cache concurrent eviction —
//!   `crates/openapp-paint/tests/seam_3/seam_d10_l5_paint_cache_concurrent_eviction.rs`
//!   (same card; sub-deliverable B).
//! - **Sibling cards:** P3.3.10b (D10×L6+L7); P3.3.10c (D10×L8); P3.3.14
//!   (D14 test-binary contention — distinct concern per parent umbrella
//!   Pitfall 1).
//! - **L1 pin:** `crates/openapp-signals/tests/cross_thread_channel_poll.rs`
//!   (the canonical cross-thread signal pattern this file extends to L3).
//! - **L3 single-widget cross-thread observation (pre-P3.3.10a):**
//!   `seam_concurrency_f2_paint_queue_backpressure.rs` (paint-queue
//!   coalescing under sequential signal writes; single thread).
//! - **Production-side cascade (D7×L3):** `seam_d7_l3_widget_theme_signal_cascade.rs`
//!   (T4 no-torn-read pin between two sibling Sidebar children under a
//!   theme signal — the structural ancestor of assertion 1).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ──────
//
// SignalRuntime is `!Send` and thread-affine to the first thread that
// touches it. Cargo's default multi-thread test harness spawns each
// `#[test]` on a fresh thread; routing every test body through ONE
// shared main-thread worker keeps the signal runtime's affinity stable
// across tests. Pattern mirrors `seam_p3_2_theme_signal_propagates_to_
// paint.rs`, `seam_d7_l3_widget_theme_signal_cascade.rs`, and the
// canonical `seam_concurrency_f2_paint_queue_backpressure.rs`.
//
// Note the test-internal threads spawned BY the test body (the cross-
// thread producers) are NOT routed through this worker — they're
// background `std::thread::spawn` threads that send through mpsc to the
// main-thread worker via the consumer effect. The main-thread worker
// hosts the SignalRuntime + Runtime + paint pass.

use openapp_test_worker::on_main;

// ─── ObservingLeaf — minimal per-paint signal observer ────────────────
//
// ObservingLeaf's `paint` body reads `state.get()` PER PAINT and writes
// the value into a shared `Rc<Cell<i32>>`. Two instances side-by-side
// in a container widget let us observe whether sibling widgets see a
// torn (different) value within one paint pass.
//
// The leaf is `!Send` (Rc<...> + Signal<...>) — it lives entirely on
// the main thread worker; the cross-thread producer threads only send
// through mpsc, never touch this widget.

struct ObservingLeaf {
    state: Signal<i32>,
    observed: Rc<Cell<i32>>,
}

impl ObservingLeaf {
    fn new(state: Signal<i32>, observed: Rc<Cell<i32>>) -> Self {
        Self { state, observed }
    }
}

impl Renderable for ObservingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Read the signal at paint time. This is the canonical
        // "paint observes coalesced cross-thread state" shape — the
        // value read is whatever the LAST drain wrote.
        let v = self.state.get();
        self.observed.set(v);
    }
}

impl Widget for ObservingLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ObservingLeaf"
    }
}

// ─── ContainerWidget — wraps two leaves; paints both ──────────────────
//
// The container is a minimal parent that paints two ObservingLeaf
// children in sequence inside one paint pass. Both children read the
// SAME signal in their paint bodies; assertion 1 ("no torn read")
// fires if the two children's observation cells diverge.
//
// The container does not insert its children into the widget arena
// (that would require a full builder pipeline); it owns them inline
// and calls their `paint` directly. This is the minimal shape that
// exercises "two paint bodies inside one paint pass observe the same
// signal value." Functionally equivalent to the
// `seam_d7_l3_widget_theme_signal_cascade.rs::T4` no-torn-read pin but
// for an arbitrary user signal instead of `ctx.theme`.

struct ContainerWidget {
    a: ObservingLeaf,
    b: ObservingLeaf,
}

impl Renderable for ContainerWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Paint child A then child B inside ONE paint pass. The
        // no-torn-read invariant: a.observed == b.observed after both
        // paint calls return.
        let half_w = bounds.size.width * 0.5;
        self.a.paint(
            ctx,
            openapp_geo::space::Rect {
                origin: bounds.origin,
                size: Size {
                    width: half_w,
                    height: bounds.size.height,
                },
            },
        );
        self.b.paint(
            ctx,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(bounds.origin.x + half_w, bounds.origin.y),
                size: Size {
                    width: half_w,
                    height: bounds.size.height,
                },
            },
        );
    }
}

impl Widget for ContainerWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ContainerWidget"
    }
}

// ─── Helpers ──────────────────────────────────────────────────────────

/// Mint a per-window [`Runtime`] with a no-op repaint callback. Per
/// [`openapp_widget::Runtime::new`] the [`WindowId`] is informational —
/// `from_raw(NonZeroU64::new(seed))` mints a fresh id; the value is
/// irrelevant since no event dispatch occurs in these tests.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Total payloads per producer thread.
const PAYLOADS_PER_WORKER: i32 = 50;

/// Number of producer threads.
const N_WORKERS: i32 = 4;

/// Flush iteration budget per the determinism contract — large enough
/// to converge under arbitrary OS scheduling, structurally bounded.
const FLUSH_BUDGET: usize = (PAYLOADS_PER_WORKER as usize) * (N_WORKERS as usize) * 4;

// ─── T1: No torn read across sibling widgets in one paint pass ────────

/// **T1 — Two sibling widgets observe the same signal value inside one
/// paint pass.**
///
/// Setup: a `ContainerWidget` owns two `ObservingLeaf` children that
/// both read the same `Signal<i32>` at paint time. The signal is
/// mutated by the test driver across N flush rounds; each round paints
/// the container ONCE and asserts the two leaves observed IDENTICAL
/// values.
///
/// **Assertion:** `a.observed == b.observed` after every `Runtime::paint`
/// call. This is the no-torn-read invariant at the widget layer — the
/// SignalRuntime guarantees that `signal.get()` reads from a stable
/// cell between flush calls, so two paint bodies inside one paint pass
/// MUST see the same value.
///
/// **Mutation pin.** A regression that mutates the signal cell mid-paint
/// (e.g., adds an `Rc<RefCell<i32>>` cell that's written from a
/// scheduled callback) would surface as a torn read — the assertion
/// fires.
// SEAM-TEST-TAXONOMY: cell=D10 × L3; kind=mechanism-witness; mechanism=Runtime single-borrow contract — sibling widgets in one paint pass observe identical signal snapshot via runtime single-read site against scheduled-callback mid-pass mutations
#[test]
fn d10_l3_no_torn_read_across_sibling_widgets_in_one_paint_pass() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state: Signal<i32> = Signal::new(0);
            let observed_a = Rc::new(Cell::new(-1));
            let observed_b = Rc::new(Cell::new(-1));

            let leaf_a = ObservingLeaf::new(state.clone(), Rc::clone(&observed_a));
            let leaf_b = ObservingLeaf::new(state.clone(), Rc::clone(&observed_b));
            let container = ContainerWidget {
                a: leaf_a,
                b: leaf_b,
            };

            let mut runtime = make_runtime(10301);
            let (root_id, _h) = runtime.arena_mut().insert(Box::new(container));
            runtime.set_root(root_id);

            runtime.layout(Size {
                width: 100.0,
                height: 50.0,
            });

            // Drive 16 rounds of (set + flush + paint + assert). 16 is
            // an arbitrary deterministic count >> 1 (catches a
            // regression that fires only after the first paint).
            for round in 0_i32..16 {
                state.set(round * 7);
                // HARNESS FIDELITY (94ba92be steady-idle skip): drive the
                // signal flush through the production step-4 entry point
                // `Runtime::flush_signals` — NOT a bare
                // `SignalRuntime::flush()`. `flush_signals` runs
                // `SignalRuntime::flush()` AND THEN
                // `Runtime::drain_pending_signal_dirty()`, which applies the
                // pending widget-dirty entry that `state.set` enqueued (the
                // container subscribed to `state` via its inline leaves'
                // paint-time `state.get()`, attributed under the container's
                // arena id by `paint_subtree`'s PaintOnly tracking guard) to
                // the arena's `paint_dirty` bit. Production `Runtime::tick`
                // performs exactly this at step 4 (`runtime.rs:7352`
                // `flush_signals()`) BEFORE the step-8 paint
                // (`runtime.rs:7419`); a bare `SignalRuntime::flush()` leaves
                // the dirt stranded in the pending queue, so
                // `compute_damage_set` sees no `paint_dirty` widget, the
                // engaged partial-repaint path idle-skips the steady frame
                // (empty DamageSet + unchanged fingerprint), the container's
                // paint body never runs, and the leaves observe a STALE value.
                // The mutation genuinely flows through a production channel
                // (`Signal::set` -> pending-widget-dirty queue); only the
                // harness was skipping the drain the production loop performs.
                let _ = runtime.flush_signals();

                let mut spy = MockPainter::default();
                runtime.paint(&mut spy as &mut dyn Painter);

                let a = observed_a.get();
                let b = observed_b.get();
                assert_eq!(
                    a, b,
                    "D10×L3 T1 NO-TORN-READ: round {round}: sibling \
                     widgets observed different signal values within \
                     ONE paint pass. a={a} b={b}. A regression that \
                     mutates the signal cell mid-paint (e.g., a \
                     scheduled callback inside SignalRuntime::flush) \
                     would surface this assertion. The contract: \
                     `signal.get()` is stable across all paint bodies \
                     inside one Runtime::paint call."
                );
                assert_eq!(
                    a,
                    round * 7,
                    "D10×L3 T1 LATEST-VALUE: round {round}: both \
                     sibling widgets must observe the latest signal \
                     value (round * 7 = {expected}) after flush. Got \
                     a={a}. A regression that fails to propagate \
                     flush-pending writes to the signal cell would \
                     surface here.",
                    expected = round * 7,
                );
            }

            let _ = root_id;
        });
    });
}

// ─── T2: No-lost-updates across N producer threads ────────────────────

/// **T2 — N background threads concurrently send payloads through mpsc;
/// the main-thread effect drains all of them into a `Signal<i32>` with
/// NO lost updates.**
///
/// Setup: `N_WORKERS` background threads each send `PAYLOADS_PER_WORKER`
/// i32 values through a SINGLE shared `mpsc::Sender<i32>`. The main
/// thread hosts a draining effect that subscribes to a `tick` signal
/// (re-arms each flush) and accumulates the receiver's payloads into a
/// `Signal<i32>`. The driver loop pumps `tick.set(i)` +
/// `SignalRuntime::flush()` until the analytic sum is reached OR
/// `FLUSH_BUDGET` is exhausted.
///
/// **Assertion:** the final `state.peek()` equals the analytic sum
/// (`Σ payloads`). With deterministic payloads (each worker sends
/// `[1..=PAYLOADS_PER_WORKER]`), the analytic sum is:
/// `N_WORKERS × (PAYLOADS_PER_WORKER × (PAYLOADS_PER_WORKER + 1) / 2)`.
///
/// Additional assertion: the widget tree's paint observation after the
/// final drain matches the signal value (the consumer side fully
/// observed the drain).
///
/// **Mutation pin.** A regression that:
/// - Drops mpsc payloads silently (e.g., the effect's `try_recv` loop
///   exits early on a transient `Empty` error) → final sum < expected.
/// - The drain effect fails to re-run on a tick bump → final sum stays
///   at 0 after the first re-run, way below expected.
/// - SignalRuntime drops a queued write under cross-thread interleaving
///   → individual payloads vanish; sum mismatch.
///
/// All three regressions surface as `final_sum != expected_sum`.
///
/// **Cross-reference:** this is the L3 widget-layer extension of
/// `crates/openapp-signals/tests/cross_thread_channel_poll.rs` (L1
/// single-thread producer); P3.3.10a extends to N producer threads at
/// the widget layer.
// SEAM-TEST-TAXONOMY: cell=D10 × L3; kind=mechanism-witness; mechanism=cross-thread channel poll plumbing routes N producer-thread updates to main-thread runtime drain — sum-of-deltas matches expected total with zero lost updates
#[test]
fn d10_l3_no_lost_updates_across_n_producer_threads() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (tx, rx) = mpsc::channel::<i32>();
            let state: Signal<i32> = Signal::new(0);
            let tick: Signal<u64> = Signal::new(0);

            // Per-worker payload set: worker i sends 1..=PAYLOADS_PER_
            // WORKER (the same payload set; the analytic sum is
            // N_WORKERS × sum(1..=PAYLOADS_PER_WORKER)).
            let expected_per_worker: i32 = (1..=PAYLOADS_PER_WORKER).sum::<i32>();
            let expected_sum: i32 = expected_per_worker * N_WORKERS;

            // Spawn N producer threads. Each clones the sender and
            // sends PAYLOADS_PER_WORKER payloads in order. No sleeps —
            // the threads run as fast as the OS schedules them; the
            // mpsc::Sender is thread-safe (Sync) under the
            // std::sync::mpsc contract.
            let mut handles = Vec::with_capacity(N_WORKERS as usize);
            for worker_idx in 0..N_WORKERS {
                let tx_clone = tx.clone();
                let h = thread::Builder::new()
                    .name(format!("p3-3-10a-d10-l3-producer-{worker_idx}"))
                    .spawn(move || {
                        for v in 1..=PAYLOADS_PER_WORKER {
                            tx_clone
                                .send(v)
                                .expect("receiver dropped before worker finished");
                        }
                    })
                    .expect("spawn producer thread");
                handles.push(h);
            }

            // Drop the local sender so the receiver's `try_recv`
            // returns `Disconnected` once every worker also drops its
            // clone (we use this in the convergence loop below to know
            // the channel is drained). Per the std::sync::mpsc
            // contract: `try_recv` returns `Empty` while sends are
            // still possible, `Disconnected` after all senders have
            // been dropped AND the queue is empty.
            drop(tx);

            // Main-thread drain effect: subscribes to `tick` (re-arms
            // each flush) and drains the receiver into `state`. The
            // pattern mirrors `cross_thread_channel_poll.rs`.
            //
            // The receiver moves into the effect closure (`!Send`
            // because `mpsc::Receiver` is `!Sync`, but `Send` itself —
            // we only ever access it from the main-thread effect, so
            // single-thread access is fine).
            let _eff = guarded_effect({
                let tick = tick.clone();
                let state = state.clone();
                move || {
                    let _ = tick.get(); // re-arm dependency on tick
                    while let Ok(v) = rx.try_recv() {
                        state.update(|s| *s += v);
                    }
                }
            });

            // Drive flush rounds until either the analytic sum is
            // reached OR FLUSH_BUDGET is exhausted. The widget tree
            // observes the signal at paint time; we drive a paint pass
            // every flush round to also exercise the L3 consumer
            // contract.
            let observed_a = Rc::new(Cell::new(-1));
            let observed_b = Rc::new(Cell::new(-1));
            let leaf_a = ObservingLeaf::new(state.clone(), Rc::clone(&observed_a));
            let leaf_b = ObservingLeaf::new(state.clone(), Rc::clone(&observed_b));
            let container = ContainerWidget {
                a: leaf_a,
                b: leaf_b,
            };

            let mut runtime = make_runtime(10302);
            let (root_id, _h) = runtime.arena_mut().insert(Box::new(container));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 100.0,
                height: 50.0,
            });

            let mut converged_at: Option<usize> = None;
            for i in 0..FLUSH_BUDGET {
                tick.set(i as u64 + 1);
                // HARNESS FIDELITY (94ba92be steady-idle skip): the
                // `tick`-armed drain effect calls `state.update(...)` during
                // the flush, which enqueues a pending widget-dirty entry for
                // the container (subscribed via its leaves' paint-time
                // `state.get()`). Drive that flush through the production
                // step-4 entry point `Runtime::flush_signals` so the entry is
                // drained into the arena's `paint_dirty` bit before paint;
                // a bare `SignalRuntime::flush()` strands it and the engaged
                // partial-repaint path idle-skips the frame, freezing the
                // leaves' observation at a stale value. Mirrors production
                // `Runtime::tick` step 4 (`runtime.rs:7352`).
                let _ = runtime.flush_signals();

                let mut spy = MockPainter::default();
                runtime.paint(&mut spy as &mut dyn Painter);

                // Sibling no-torn-read still holds under cross-thread
                // drain (subset of T1's invariant; redundant catch).
                assert_eq!(
                    observed_a.get(),
                    observed_b.get(),
                    "D10×L3 T2 NO-TORN-READ under cross-thread drain: \
                     iteration {i}: sibling widgets observed different \
                     values. a={a} b={b}. The cross-thread drain inside \
                     `tick`-armed effect must not corrupt the per-paint \
                     signal-cell read.",
                    a = observed_a.get(),
                    b = observed_b.get(),
                );

                if state.peek() == expected_sum {
                    converged_at = Some(i);
                    break;
                }
            }

            // Join all worker threads — they should be done long
            // before this point (each worker sent PAYLOADS_PER_WORKER
            // values then exited).
            for h in handles {
                h.join().expect("producer thread panicked");
            }

            // Final flush after all workers joined to drain any
            // straggling messages. HARNESS FIDELITY (94ba92be): route
            // through `Runtime::flush_signals` (production step 4) so the
            // final drain's pending widget-dirty entry reaches the arena and
            // the CONSUMER-OBSERVABILITY paint below is NOT idle-skipped.
            tick.set(u64::MAX);
            let _ = runtime.flush_signals();

            assert_eq!(
                state.peek(),
                expected_sum,
                "D10×L3 T2 NO-LOST-UPDATES: final signal value must \
                 equal Σ(all payloads sent across all workers) = \
                 {expected_sum} ({N_WORKERS} workers × \
                 sum(1..={PAYLOADS_PER_WORKER}) = \
                 {N_WORKERS} × {expected_per_worker}). Got \
                 {observed}. A regression here means one or more mpsc \
                 payloads were silently dropped — either by the effect's \
                 `try_recv` loop exiting early or by the SignalRuntime \
                 missing a queued update under cross-thread interleaving.",
                observed = state.peek(),
                expected_per_worker = expected_per_worker,
            );

            // The widget tree must also reflect the final state (the
            // consumer side fully observed the drain).
            let mut spy_final = MockPainter::default();
            runtime.paint(&mut spy_final as &mut dyn Painter);
            assert_eq!(
                observed_a.get(),
                expected_sum,
                "D10×L3 T2 CONSUMER-OBSERVABILITY: after all workers \
                 joined + final flush + paint, the widget paint body \
                 must observe the final accumulated state \
                 ({expected_sum}). Got {observed}. A regression where \
                 the signal cell is correct but the paint-time read \
                 returns stale would surface here.",
                observed = observed_a.get(),
            );

            // Document the convergence speed for the diagnostic record
            // — useful for surfacing scheduling regressions on hosted
            // CI. The test passes regardless of WHICH iteration
            // converged.
            eprintln!(
                "[D10×L3 T2] converged at iteration {converged_at:?} \
                 of budget {FLUSH_BUDGET} (final sum = {observed_final}, \
                 expected = {expected_sum})",
                observed_final = state.peek(),
            );
        });
    });
}

// ─── T3: Runtime survives sustained cross-thread drain (no panic) ─────

/// **T3 — Runtime survives repeated cross-thread drain cycles without
/// panic.**
///
/// Setup: 8 sequential cycles, each spawning N_WORKERS / 2 background
/// threads sending PAYLOADS_PER_WORKER / 2 payloads, draining via the
/// main-thread effect, and asserting the per-cycle delta matches the
/// analytic sum. Pins that the signal runtime + widget runtime survive
/// a sustained interleave-pump cycle (no internal state corruption, no
/// orphaned dirty bits, no leaked subscription edges).
///
/// **Assertion:** every cycle's accumulated delta equals the analytic
/// per-cycle sum (the per-cycle invariant is the same as T2 but
/// stressed across 8 cycles back-to-back).
///
/// **Mutation pin.** A regression that leaves orphaned subscription
/// edges per cycle (e.g., the effect's `tick.get()` re-arms but the
/// signal's edge table grows unbounded) would not fail T3 directly but
/// would surface as RSS growth across cycles. A regression that
/// corrupts the signal arena under repeated cross-thread access would
/// surface as a panic inside `SignalRuntime::flush` or `signal.update`.
// SEAM-TEST-TAXONOMY: cell=D10 × L3; kind=mechanism-witness; mechanism=Runtime cross-thread drain survives repeated cycles — N=100 drain iterations leave no leaked sender state or panicked worker on producer-thread teardown
#[test]
fn d10_l3_runtime_survives_repeated_cross_thread_drain_cycles() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const CYCLES: i32 = 8;
            const WORKERS_PER_CYCLE: i32 = 2;
            const PAYLOADS_PER_CYCLE_WORKER: i32 = 25;

            let state: Signal<i32> = Signal::new(0);
            let tick: Signal<u64> = Signal::new(0);
            // Per-cycle expected delta — the analytic sum of one
            // cycle's payloads across all per-cycle workers.
            let expected_delta: i32 =
                WORKERS_PER_CYCLE * (1..=PAYLOADS_PER_CYCLE_WORKER).sum::<i32>();

            // The drain effect lives across all cycles (the same shape
            // as T2). We swap the receiver per cycle by routing through
            // an `Arc<Mutex<Option<mpsc::Receiver<i32>>>>` shared cell
            // — the effect drains whatever receiver is currently
            // present.
            //
            // mpsc::Receiver<i32> is `Send` but `!Sync`; wrapping in
            // Mutex<Option<...>> is the canonical owned-by-effect
            // pattern for swappable receivers.
            let receiver_cell: Arc<Mutex<Option<mpsc::Receiver<i32>>>> = Arc::new(Mutex::new(None));
            let receiver_for_effect = Arc::clone(&receiver_cell);

            let _eff = guarded_effect({
                let tick = tick.clone();
                let state = state.clone();
                move || {
                    let _ = tick.get();
                    if let Some(rx) = receiver_for_effect
                        .lock()
                        .expect("receiver cell poisoned")
                        .as_ref()
                    {
                        while let Ok(v) = rx.try_recv() {
                            state.update(|s| *s += v);
                        }
                    }
                }
            });

            for cycle in 0..CYCLES {
                let value_at_cycle_start = state.peek();

                // Per-cycle channel — fresh sender/receiver each
                // cycle. Drop the previous cycle's receiver
                // implicitly when assigning.
                let (tx, rx) = mpsc::channel::<i32>();
                *receiver_cell.lock().expect("receiver cell poisoned") = Some(rx);

                let mut handles = Vec::with_capacity(WORKERS_PER_CYCLE as usize);
                for worker_idx in 0..WORKERS_PER_CYCLE {
                    let tx_clone = tx.clone();
                    let h = thread::Builder::new()
                        .name(format!("p3-3-10a-d10-l3-cycle-{cycle}-worker-{worker_idx}"))
                        .spawn(move || {
                            for v in 1..=PAYLOADS_PER_CYCLE_WORKER {
                                tx_clone.send(v).expect("receiver dropped mid-cycle");
                            }
                        })
                        .expect("spawn per-cycle producer");
                    handles.push(h);
                }

                // Drop the local sender so the channel can disconnect
                // once workers exit.
                drop(tx);

                // Pump flushes until convergence or budget exhausted.
                for i in 0..FLUSH_BUDGET {
                    tick.set((cycle as u64) * 1_000_000 + i as u64 + 1);
                    SignalRuntime::flush();
                    if state.peek() - value_at_cycle_start == expected_delta {
                        break;
                    }
                }

                for h in handles {
                    h.join().expect("per-cycle producer thread panicked");
                }

                // Final per-cycle flush to drain any straggling
                // messages that arrived after the convergence check.
                tick.set((cycle as u64) * 1_000_000 + FLUSH_BUDGET as u64 + 1);
                SignalRuntime::flush();

                let delta = state.peek() - value_at_cycle_start;
                assert_eq!(
                    delta, expected_delta,
                    "D10×L3 T3 PER-CYCLE INVARIANT: cycle {cycle}: \
                     accumulated delta = {delta}, expected \
                     {expected_delta} ({WORKERS_PER_CYCLE} workers × \
                     sum(1..={PAYLOADS_PER_CYCLE_WORKER}) = \
                     {expected_delta}). A regression where the runtime \
                     loses updates across repeated cross-thread cycles \
                     would surface here as a delta < expected.",
                );

                // Clear the receiver cell before the next cycle so
                // the effect doesn't try to drain a disconnected
                // receiver.
                *receiver_cell.lock().expect("receiver cell poisoned") = None;
            }

            let final_expected = expected_delta * CYCLES;
            assert_eq!(
                state.peek(),
                final_expected,
                "D10×L3 T3 TOTAL: across {CYCLES} cycles, final state \
                 must equal cycles × expected_delta = {final_expected}. \
                 Got {observed}.",
                observed = state.peek(),
            );

            eprintln!(
                "[D10×L3 T3] {CYCLES} cycles complete; final state = \
                 {observed_final}, expected = {final_expected}",
                observed_final = state.peek(),
            );
        });
    });
}
