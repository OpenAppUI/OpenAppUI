//! **RC-1 regression pins — the effect phase's derived re-settle, and the
//! guarded no-op a `derived` body's `flush()` became.**
//!
//! These pin the two DESIGN decisions of the wave-4 re-entrancy/scheduling fix,
//! not just its findings. Each one is a property the fix could plausibly be
//! "simplified" away from, and each simplification is a real regression:
//!
//! * **`w1`** — the derived re-settle inside `flush_graph`'s effect phase is
//!   **needs-based**: it runs before an effect that CONSUMES a re-dirtied
//!   derived, and not before one that merely writes. Both halves are load
//!   bearing and they pull in opposite directions, which is the whole reason
//!   this file exists:
//!   - drop the re-settle entirely (the pre-fix two-phase round) and the
//!     consumer reads a torn aggregate — `adv_break_v2_wave4_scheduling.rs::w1`;
//!   - re-settle before EVERY effect (the obvious "just interleave the two
//!     phases" reading of that witness's suggested fix) and an ordinary
//!     acyclic fan false-trips `FLUSH_ITER_CAP`: N sibling effects each
//!     writing one row of a list, one derived summing the rows, and the sum
//!     re-runs once per writer. At N > 8 the runtime hard-panics "cycle
//!     detected" on a graph with no cycle in it.
//!   `w1` fails on BOTH, so neither shortcut can land silently.
//!
//! * **`w2`** — a `flush()` called from inside a `derived` body is a guarded
//!   no-op, AND the enclosing flush still converges everything the body wrote
//!   before returning to the caller. The second half is what makes the first
//!   half safe: "no-op" is only an acceptable answer because the in-flight
//!   flush is a coherent continuation. A future change that keeps the guard
//!   but loses the continuation (e.g. one that also skipped the outer loop's
//!   re-collection) would leave writes stranded with `has_pending()` true.
//!
//! * **`w3`** — the same call from inside an `effect` body is NOT suppressed.
//!   The guard is deliberately narrow: an effect runs against a fully-applied
//!   round, so its nested flush has a coherent graph to drain, and two shipped
//!   `spec_flush-cycles_nested_flush_*` witnesses depend on that. Widening the
//!   guard to "any computation body" would silently break them; this pin says
//!   so at the contract level instead of by transitive breakage.
//!
//! **Harness.** Singleton-worker `on_main` (house idiom) — the runtime is
//! thread-affine.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, EffectHandle, Signal, SignalRuntime};

use openapp_test_worker::on_main;

/// Run `f` with the panic hook muted; return the panic message if it panicked.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "<non-string panic>".to_string()),
        ),
    }
}

/// Comfortably above `FLUSH_ITER_CAP` (8) so a per-writer re-settle cannot
/// squeak under the cap, and small enough to stay a legible list.
const ROWS: usize = 20;

// =========================================================================
// w1 — the effect-phase re-settle is NEEDS-BASED: coherent for consumers,
//      free for writers.
// =========================================================================
//
// The graph is an ordinary list: `ROWS` row-height signals, one `total`
// derived summing them, `ROWS` "publish my height" effects (one per row), and
// finally ONE consumer effect that reads `total` alongside the rows. Every
// effect hangs off the same `tick`, so a single write puts all `ROWS + 1` of
// them in ONE dirty-effect snapshot, with the consumer LAST.
//
// Two things must hold at once, and the two shortcuts each break one:
//
//  * COHERENCE. The consumer must observe `total == sum(rows)`. Pinned via a
//    fire-once latch — the "record it the first time this fires" idiom — so a
//    later corrective round cannot launder a torn first observation. A
//    two-phase round (settle deriveds, THEN run every effect) hands the
//    consumer the pre-write `total` while the rows already read their new
//    values.
//  * NO FALSE CAP TRIP. `total` is re-dirtied by every one of the `ROWS`
//    writers. Re-settling after each of them re-runs `total` `ROWS` times in
//    one round and trips `FLUSH_ITER_CAP` at the 9th — a hard "cycle detected"
//    panic in debug, and in release a `CycleHit` that ABANDONS the rest of the
//    frame's dirty work. The graph is acyclic and the writes are ordinary.
//
// The needs-based rule satisfies both: `total` is settled exactly once, in the
// gap immediately before the consumer, because the consumer is the only entry
// left in the snapshot that reads it.
#[test]
fn w1_a_fan_of_writer_effects_must_settle_the_aggregate_once_for_its_consumer() {
    on_main(|| {
        let tick = Signal::new(0_i32);
        let rows: Vec<Signal<i32>> = (0..ROWS).map(|_| Signal::new(0_i32)).collect();
        let total = {
            let rows = rows.clone();
            derived(move || rows.iter().map(|r| r.get()).sum::<i32>())
        };

        // The writers, registered FIRST so they precede the consumer in the
        // dirty-effect snapshot.
        let mut writers: Vec<EffectHandle> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let tick = tick.clone();
            let row = row.clone();
            writers.push(guarded_effect(move || {
                let t = tick.get();
                row.set(t * (i as i32 + 1));
            }));
        }

        // The consumer, registered LAST. It records the (sum of rows, total)
        // pair it observes, and latches the FIRST pair it sees for the write
        // below — whatever it captures, it keeps.
        let observed: Rc<RefCell<Vec<(i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
        let latched: Rc<Cell<Option<(i32, i32)>>> = Rc::new(Cell::new(None));
        let consumer = {
            let tick = tick.clone();
            let rows = rows.clone();
            let total = total.clone();
            let observed = Rc::clone(&observed);
            let latched = Rc::clone(&latched);
            guarded_effect(move || {
                let t = tick.get();
                let pair = (rows.iter().map(|r| r.get()).sum::<i32>(), total.get());
                observed.borrow_mut().push(pair);
                if t == 1 && latched.get().is_none() {
                    latched.set(Some(pair));
                }
            })
        };

        SignalRuntime::flush();
        observed.borrow_mut().clear();
        latched.set(None);

        // ONE write; every effect above is dirtied by it.
        let panic_msg = catch_msg({
            let tick = tick.clone();
            move || {
                tick.set(1);
                SignalRuntime::flush();
            }
        });

        let rows_sum: i32 = rows.iter().map(|r| r.peek()).sum();
        let converged_total = total.peek();
        let seen: Vec<(i32, i32)> = observed.borrow().clone();
        let first = latched.get();
        let torn: Vec<(i32, i32)> = seen.iter().copied().filter(|(s, d)| s != d).collect();
        let quiescent = !SignalRuntime::has_pending();

        assert_eq!(
            panic_msg, None,
            "RC-1: an ORDINARY ACYCLIC graph — {ROWS} sibling effects each \
             writing one row signal, plus one derived summing the rows — \
             reported a CYCLE. Panic: {panic_msg:?}.\n\
             \n\
             MECHANISM. `flush_graph`'s effect phase re-settles the derived \
             subgraph so a later effect never reads a stale derived \
             (`adv_break_v2_wave4_scheduling.rs::w1`). If that re-settle runs \
             before EVERY effect instead of only before the effects that \
             CONSUME a re-dirtied derived, the summing derived re-runs once \
             per writer — {ROWS} times in a single round — and \
             `FLUSH_ITER_CAP` (8) trips on the 9th. Debug hard-panics; \
             release returns `CycleHit` from mid-round and silently abandons \
             the rest of the frame's dirty work.\n\
             \n\
             The needs-based rule (`consumers_of_dirty_deriveds`) is what \
             keeps this graph inside the budget: the sum is settled ONCE, in \
             the gap immediately before the one effect that actually reads it."
        );

        assert!(
            quiescent,
            "RC-1 precondition: the flush must have converged (has_pending \
             is still true). Observed rows: {seen:?}"
        );

        assert_eq!(
            first,
            Some((rows_sum, converged_total)),
            "RC-1: the consumer effect LATCHED a torn aggregate. It captured \
             {first:?} on its first fire, while the converged truth is \
             ({rows_sum}, {converged_total}); across the whole flush it \
             observed {seen:?} of which {torn:?} are torn (sum != total).\n\
             \n\
             MECHANISM. Every effect here is dirtied by ONE `tick` write, so \
             all {ROWS} writers and the consumer land in the SAME \
             dirty-effect snapshot with the consumer last. Under a strict \
             two-phase round (settle all deriveds, THEN run all effects) the \
             writers' `row.set(..)` re-dirties `total` after the derived \
             phase has closed, and the consumer reads the PRE-write sum \
             beside the POST-write rows. Effects are the framework's \
             side-effect boundary, so the corrective round that follows \
             cannot take that reading back — the latch pins the permanent \
             form. The fix re-settles the derived subgraph in the gap before \
             any effect that consumes it."
        );

        assert!(
            torn.is_empty(),
            "RC-1: the consumer observed torn (sum, total) pairs {torn:?} \
             across {seen:?} — inside a single converged flush no effect may \
             see the aggregate at a different generation than its inputs."
        );

        drop((writers, consumer, total, rows, tick));
    });
}

// =========================================================================
// w2 — a `flush()` from a `derived` body publishes nothing, and the
//      enclosing flush still converges what the body wrote.
// =========================================================================
//
// The guard is only defensible because it leaves a COHERENT CONTINUATION: the
// enclosing `flush_graph` re-collects the dirty derived set after every ranked
// pass and re-opens a round after the effect phase, so a write the derived
// body made is converged by the flush already in flight, before control
// returns to the caller of the OUTER `flush()`.
//
// Both halves are observed:
//   * `seen_during` — what a downstream derived held at the instant the
//     nested flush returned. A published round would show the new value; the
//     no-op shows the old one.
//   * the post-flush state — the graph quiescent and every value converged on
//     the write the body performed, i.e. the continuation actually happened.
#[test]
fn w2_a_flush_from_a_derived_body_is_a_no_op_with_a_converging_continuation() {
    on_main(|| {
        let src = Signal::new(1_i32);
        // Written from inside `pump`'s body; `mirror` is its only consumer.
        let side = Signal::new(0_i32);
        let mirror = {
            let side = side.clone();
            derived(move || side.get() * 10)
        };

        let seen_during: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let armed = Rc::new(Cell::new(false));
        let pump = {
            let src = src.clone();
            let side = side.clone();
            let mirror = mirror.clone();
            let seen_during = Rc::clone(&seen_during);
            let armed = Rc::clone(&armed);
            derived(move || {
                let v = src.get();
                if armed.get() {
                    armed.set(false);
                    side.set(7);
                    // Reentrant flush from inside a DERIVED body — a guarded
                    // no-op. It must publish nothing.
                    SignalRuntime::flush();
                    // Subscribing would wire `pump` to `mirror`, which `pump` itself feeds
                    // via the `side.set(7)` above — a pump->side->mirror->pump cycle that
                    // rewrites the very graph whose convergence is being measured.
                    // `mirror`'s liveness is held by the separate `watcher` effect below,
                    // deliberately outside the measured body.
                    // PEEK-IN-SCOPE-OK: this read is the instrument sampling `mirror` at nested-flush return.
                    seen_during.borrow_mut().push(mirror.peek());
                }
                v
            })
        };

        // Keep both deriveds subscribed so neither is reclaimed mid-test.
        let watcher = {
            let (pump, mirror) = (pump.clone(), mirror.clone());
            guarded_effect(move || {
                let _ = (pump.get(), mirror.get());
            })
        };

        SignalRuntime::flush();
        seen_during.borrow_mut().clear();
        armed.set(true);
        src.set(2);
        SignalRuntime::flush();

        let during = seen_during.borrow().clone();
        let quiescent = !SignalRuntime::has_pending();

        assert_eq!(
            during,
            vec![0],
            "RC-1: a `flush()` called from inside a `derived` body must \
             publish NOTHING — the round it sits in is half-applied (the \
             pumping derived's own output is not written until its closure \
             returns), so anything the nested call published would be a torn \
             generation. `mirror` read {during:?} at the instant the nested \
             flush returned; it must still hold its pre-round value [0]."
        );
        assert!(
            quiescent,
            "RC-1: the guarded no-op must leave a COHERENT CONTINUATION — the \
             enclosing flush converges what the derived body wrote before it \
             returns. has_pending() is still true after the outer flush, so \
             the write was stranded instead."
        );
        assert_eq!(
            (mirror.peek(), pump.peek()),
            (70, 2),
            "RC-1: after the outer flush every value must be converged on the \
             write the derived body performed (`side = 7` ⇒ `mirror = 70`) \
             and on the source (`src = 2` ⇒ `pump = 2`). A no-op nested flush \
             is only acceptable because the in-flight flush finishes the job."
        );

        drop((watcher, pump, mirror, side, src));
    });
}

// =========================================================================
// w3 — the guard is NARROW: a `flush()` from an EFFECT body still drains.
// =========================================================================
//
// An effect runs against a fully-applied round, so a nested flush from one has
// a coherent graph in front of it and the crate ships two
// `spec_flush-cycles_nested_flush_*` witnesses that depend on it draining.
// Widening the W4-2 guard from "inside a derived recompute" to "inside any
// computation body" would break them; this pin states the boundary directly,
// so the narrowing is a contract rather than an accident of which tests exist.
#[test]
fn w3_a_flush_from_an_effect_body_still_drains_the_graph() {
    on_main(|| {
        let trigger = Signal::new(0_i32);
        let target = Signal::new(0_i32);

        // The pump is registered FIRST, so `downstream` sits LATER in the same
        // dirty-effect snapshot: both read `trigger`, so one write puts both
        // in it. That ordering is what makes the second assertion below bite —
        // the nested flush runs `downstream`, and a stale-snapshot replay by
        // the outer loop would run it a second time.
        let drained: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let pump = {
            let trigger = trigger.clone();
            let target = target.clone();
            let drained = Rc::clone(&drained);
            guarded_effect(move || {
                if trigger.get() == 0 {
                    return;
                }
                target.set(42);
                SignalRuntime::flush();
                drained.set(Some(!SignalRuntime::has_pending()));
            })
        };

        let downstream_runs = Rc::new(Cell::new(0_u32));
        let downstream = {
            let trigger = trigger.clone();
            let target = target.clone();
            let downstream_runs = Rc::clone(&downstream_runs);
            guarded_effect(move || {
                let _ = (trigger.get(), target.get());
                downstream_runs.set(downstream_runs.get() + 1);
            })
        };

        SignalRuntime::flush();
        downstream_runs.set(0);
        trigger.set(1);
        SignalRuntime::flush();

        assert_eq!(
            drained.get(),
            Some(true),
            "RC-1: a `flush()` from an EFFECT body must still DRAIN. The \
             effect wrote `target` and pumped the runtime; `has_pending()` \
             must be false at the instant that nested flush returned. \
             Observed {:?}. The W4-2 guard is scoped to a `derived` \
             recompute — where the round is half-applied — and must not be \
             widened to effect bodies: \
             `spec_flush-cycles_nested_flush_from_effect_is_safe` and \
             `spec_flush-cycles_nested_flush_inner_drains_outer_sees_quiescent` \
             both pin the draining behavior.",
            drained.get()
        );
        assert_eq!(
            downstream_runs.get(),
            1,
            "RC-1: and it must drain EXACTLY ONCE — the nested flush ran the \
             still-dirty sibling, and the outer effect loop's re-validation \
             against the live `dirty` bit must then skip it rather than \
             replay its stale snapshot entry (wave-4 W4-1). Observed {} runs.",
            downstream_runs.get()
        );

        drop((pump, downstream, target, trigger));
    });
}

// =========================================================================
// w4 — the needs-based re-settle predicate may not be answered from a CACHE
//      keyed on anything weaker than "user code ran".
// =========================================================================
//
// `w1` above pins that the re-settle is needs-based. It says nothing about
// HOW the "does this entry consume a dirty derived?" question is answered,
// and the first implementation answered it from a memoised consumer set that
// was invalidated only when `dirty_signals.len()` changed across an effect
// body. That key is unsound: `Graph::enqueue_write` pushes a signal onto the
// queue only on the clean->dirty transition, and three public routes REMOVE
// entries from it (the single-cell graveyard scrub, `SignalScope::drop`, and
// the orphan-dirty drain). An effect body that removes one queued signal and
// then writes another leaves the length identical, the memo is kept, and a
// derived that the body just re-dirtied is invisible to it — so a LATER entry
// in the same snapshot skips the re-settle and reads a torn `(source,
// derived)` pair inside one converged flush. That is `adv_break_v2_wave4_
// scheduling::w1` re-opened through a narrow route, at the side-effect
// boundary where the corrective round cannot take the reading back.
//
// This is NOT the documented residual. The residual is S4-G2's
// as-of-round-start qualifier — an edge GROWN mid-run, which the recorded
// edges cannot predict. Here every edge is recorded and the walk would find
// the consumer; the cache simply is not asked.
//
// The two arms MUST be separate `#[test]` fns: nextest gives each test its
// own process, and sharing one process recycles slotmap slots, which reorders
// the dirty-effect snapshot and hides the defect.

/// Shared body for the two `w4` arms. `shrink_then_grow == false` is the
/// CONTROL — a plain writer effect, whose write GROWS the pending queue.
/// `true` is the ATTACK — the same writer first removes an already-queued
/// dirty signal, so the queue length across the body is unchanged.
///
/// Returns the consumer effect's observations as `(src, scaled)` pairs;
/// `scaled == src * 10` is the coherence invariant.
fn w4_run_case(shrink_then_grow: bool) -> Vec<(i32, i32)> {
    let tick = Signal::new(0_i32);
    let src = Signal::new(1_i32);
    let scaled = {
        let src = src.clone();
        derived(move || src.get() * 10)
    };

    // Exists only to be QUEUED dirty and then removed from the queue
    // mid-effect-phase. Nothing derives from it, so removing it changes no
    // value anyone reads — only the length of `dirty_signals`.
    let doomed: Rc<RefCell<Option<Signal<i32>>>> = Rc::new(RefCell::new(Some(Signal::new(0_i32))));
    // `effect()` runs its body eagerly at registration, so the shrink is armed
    // only for the measured round.
    let armed = Rc::new(Cell::new(false));

    // e1 — queues `doomed` onto `dirty_signals`.
    let e1 = {
        let tick = tick.clone();
        let doomed = Rc::clone(&doomed);
        guarded_effect(move || {
            let _ = tick.get();
            if let Some(s) = doomed.borrow().as_ref() {
                // A subscribing read would make e1 a subscriber of the signal it writes on
                // the very next line, so every run would re-dirty e1 — a self-perpetuating
                // effect loop. e1's only trigger must remain `tick`.
                // PEEK-IN-SCOPE-OK: read-modify-write of `doomed`; subscribing would self-dirty e1.
                let v = s.peek();
                s.set(v + 1);
            }
        })
    };

    // e2 — the writer: shrink by one (drop the last handle to `doomed` and
    // drain the graveyard, whose single-cell scrub retains it out of the dirty
    // queue), then grow by one (`src.set`). Net length delta: zero.
    let e2 = {
        let tick = tick.clone();
        let src = src.clone();
        let doomed = Rc::clone(&doomed);
        let armed = Rc::clone(&armed);
        guarded_effect(move || {
            let n = tick.get();
            if shrink_then_grow && armed.get() {
                *doomed.borrow_mut() = None;
                SignalRuntime::drain_graveyard();
            }
            src.set(n + 1);
        })
    };

    // e3 — the consumer, LAST in the snapshot: reads the source and the
    // derived together.
    let log: Rc<RefCell<Vec<(i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
    let e3 = {
        let tick = tick.clone();
        let src = src.clone();
        let scaled = scaled.clone();
        let log = Rc::clone(&log);
        guarded_effect(move || {
            let _ = tick.get();
            log.borrow_mut().push((src.get(), scaled.get()));
        })
    };

    SignalRuntime::flush();
    log.borrow_mut().clear();
    armed.set(true);
    tick.set(5);
    SignalRuntime::flush();
    assert!(
        !SignalRuntime::has_pending(),
        "RC-1 w4: the measured round must converge"
    );
    let rows = log.borrow().clone();
    drop((e1, e2, e3, scaled, src, tick));
    rows
}

/// CONTROL: the writer only writes, so the queue grows and any length-based
/// key fires. The consumer must see a coherent pair — this arm is GREEN both
/// before and after the fix, and its job is to prove the attack arm differs
/// ONLY by the queue shrink.
#[test]
fn w4_control_a_plain_writer_effect_leaves_the_consumer_coherent() {
    let rows = on_main(|| w4_run_case(false));
    let torn: Vec<_> = rows
        .iter()
        .copied()
        .filter(|(s, d)| *d != *s * 10)
        .collect();
    assert!(
        torn.is_empty(),
        "RC-1 w4 control: the consumer read a torn (src, scaled) pair {torn:?} \
         out of {rows:?} with no queue shrink in play — the control arm is \
         supposed to be the coherent baseline."
    );
}

/// ATTACK: same graph, same writes, plus a net-zero shrink-then-grow of the
/// pending-write queue inside the writer effect. The consumer must STILL see a
/// coherent pair. RED while the re-settle predicate is answered from a memo
/// keyed on `dirty_signals.len()`.
#[test]
fn w4_a_queue_shrink_then_grow_must_not_hide_a_re_dirtied_derived() {
    let rows = on_main(|| w4_run_case(true));
    let torn: Vec<_> = rows
        .iter()
        .copied()
        .filter(|(s, d)| *d != *s * 10)
        .collect();
    assert!(
        torn.is_empty(),
        "RC-1 w4: the consumer effect read a torn (src, scaled) pair {torn:?} \
         out of {rows:?} inside ONE converged flush. An earlier effect in the \
         same snapshot shrank and re-grew `dirty_signals` around its write, so \
         a re-settle predicate cached against the queue LENGTH stayed stale and \
         the needs-based settle was skipped. The identical graph without the \
         shrink (w4_control) is coherent, so this is the cache key, not the \
         documented as-of-round-start residual: every edge here is recorded."
    );
}
