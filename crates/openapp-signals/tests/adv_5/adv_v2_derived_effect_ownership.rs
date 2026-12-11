//! ADVERSARIAL V2-ownership suite — **derived / effect ownership interplay**.
//!
//! `tests/v2_ownership_witnesses.rs` pins the token model's five headline
//! properties on BARE cells. This file attacks the seam those witnesses do not
//! cover: the interplay between the ownership model (handles own cells) and the
//! computation model (scopes own computations, effects co-own their captured
//! deps). Every test here is an attempt to BREAK v2, not to confirm it:
//!
//! * a derived is owned by its handle as a UNIT — output cell AND recompute
//!   computation. Dropping the last handle, even while the computation is
//!   DIRTY, retires both at the drain: the owed recompute never runs again
//!   (the closure is pure, so an unreachable output makes the computation
//!   garbage by definition), nothing panics, and no slot is resurrected. The
//!   scope registration remains only as a backstop sweep — whichever fires
//!   first, the other is a versioned-key no-op;
//! * a computation CLOSURE is a real co-owner — an effect/derived that captured
//!   a handle keeps that cell alive exactly as long as the computation lives,
//!   and its teardown (`dispose_computation`'s post-borrow stash, graph.rs:1046;
//!   `SignalScope::drop`'s stash, scope.rs:139) is where the last handle is
//!   released, cascading into the graveyard;
//! * last-handle drops can happen at the WORST moments — inside a computation
//!   run mid-flush, inside a sibling-disposing effect, inside a nested
//!   `flush()` re-entry — and the TLS-push token `Drop` must make all of them
//!   inert until the drain.
//!
//! Counting discipline: every assertion is a delta against a per-test
//! `settled()` baseline (drain FIRST so sibling-test residue never skews it),
//! and both the cell count (`signal_count`) and the computation count
//! (`computation_count`) are pinned so a "fix" that trades a leaked cell for a
//! leaked computation cannot pass. Reclaim TIMING is asserted explicitly:
//! pre-drain (the graveyard window) vs post-drain.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_signals::{
    derived, effect, guarded_effect, guarded_root_effect, Signal, SignalRuntime, SignalScope,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread. Copied
// verbatim from `tests/v2_ownership_witnesses.rs` (the house idiom): libtest
// runs test fns on a thread pool and the runtime pins to first touch.
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain, so a delta is
/// never skewed by residue from a sibling test sharing this worker thread.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

// =========================================================================
// A1 — the output cell dies while the computation is DIRTY.
// =========================================================================

/// Attack: dirty a derived, then drop its last handle BEFORE the flush that
/// would recompute it. The handle owns the derived as a UNIT — output cell AND
/// recompute computation — so the drain retires both, the owed recompute never
/// runs (a derived is pure: with no owning handle no reader can exist, so the
/// computation is garbage by definition), and neither count may move
/// afterwards. Then scale it: 64 more deriveds orphaned before they ever
/// flush, each retired whole at its drain.
#[test]
fn a1_derived_outputs_orphaned_while_dirty_retire_whole_and_never_run_again() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let scope = SignalScope::new();
        let d = scope.run(|| {
            let src = src.clone();
            let runs = Rc::clone(&runs);
            derived(move || {
                runs.set(runs.get() + 1);
                src.get() * 2
            })
        });
        SignalRuntime::flush();
        assert_eq!(d.peek(), 2);
        assert_eq!(
            settled(),
            (sig0 + 2, comp0 + 1),
            "source + derived output cells, one derived computation"
        );

        // Dirty the computation, THEN drop the derived's last handle pre-flush.
        src.set(2);
        assert!(
            SignalRuntime::has_pending(),
            "the write left the derived queued for recompute"
        );
        drop(d);
        SignalRuntime::drain_graveyard();
        let runs_at_reclaim = runs.get();
        assert_eq!(
            SignalRuntime::signal_count(),
            sig0 + 1,
            "the output cell is reclaimed the moment its sole handle dies — \
             the still-dirty computation does NOT keep it alive"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0,
            "the handle owned the derived as a UNIT: the same drain disposed \
             the recompute computation, dirty or not — an unreachable output \
             makes it garbage (the closure is pure, no reader can exist)"
        );

        // The owed recompute died WITH the computation — it is not skipped, it
        // no longer exists.
        SignalRuntime::flush();
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "the flush found nothing to run: no resurrection, no growth"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "the retired computation left no dirty residue behind"
        );

        // …and stays inert across further source writes.
        for v in 3..8 {
            src.set(v);
            SignalRuntime::flush();
        }
        assert_eq!(settled(), (sig0 + 1, comp0));
        assert_eq!(
            runs.get(),
            runs_at_reclaim,
            "a retired derived executes no user code on later source writes"
        );
        assert_eq!(src.peek(), 7, "the source itself is unharmed");

        // Volume arm: orphan 64 more deriveds BEFORE they ever flush.
        scope.run(|| {
            for i in 0..64 {
                let d2 = derived({
                    let src = src.clone();
                    move || src.get() * 3
                });
                drop(d2); // orphaned before ANY flush observed it
                SignalRuntime::drain_graveyard();
                assert_eq!(
                    SignalRuntime::signal_count(),
                    sig0 + 1,
                    "iteration {i}: no derived output cell survives its handle"
                );
                assert_eq!(
                    SignalRuntime::computation_count(),
                    comp0,
                    "iteration {i}: no derived computation survives its handle \
                     either — the pair retires whole"
                );
            }
        });
        for v in 8..12 {
            src.set(v);
            SignalRuntime::flush();
        }
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "65 retired deriveds later there are NO headless recomputes left \
             to run: no panic, no growth of either count"
        );

        drop(scope);
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "the scope's backstop sweep over already-retired computations is a \
             clean no-op"
        );
        drop(src);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A2 — a→b→c with the MIDDLE cell reclaimed under a live consumer.
// =========================================================================

/// Attack: the only user-reachable way to outlive a middle derived's cell is a
/// consumer that observes it through a `WeakSignal` (a co-owning clone would
/// keep it alive by construction). Retire the middle derived — its handle owns
/// the pair, so cell AND recompute go together — and pin the defined
/// downstream behavior: `c` FREEZES at its last value — it does not re-run
/// against the hole (which would surface the `-1` sentinel), does not panic,
/// and never updates again.
#[test]
fn a2_middle_derived_cell_reclaimed_downstream_freezes_at_last_value() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let a = Signal::new(1_i32);
        let scope = SignalScope::new();
        let (b, c) = scope.run(|| {
            let b = derived({
                let a = a.clone();
                move || a.get() * 10
            });
            let weak_b = b.downgrade();
            // `c` OBSERVES `b` without co-owning it. `-1` is the "I re-ran
            // after the upstream died" tell-tale.
            let c = derived(move || weak_b.upgrade().map(|s| s.get()).unwrap_or(-1));
            (b, c)
        });
        SignalRuntime::flush();
        assert_eq!((b.peek(), c.peek()), (10, 10));
        a.set(2);
        SignalRuntime::flush();
        assert_eq!((b.peek(), c.peek()), (20, 20), "the chain propagates");
        assert_eq!(settled(), (sig0 + 3, comp0 + 2));

        let weak_b = b.downgrade();
        drop(b);
        assert!(
            weak_b.upgrade().is_none(),
            "the middle cell dies with its sole owning handle, pre-drain"
        );
        SignalRuntime::drain_graveyard();
        assert_eq!(SignalRuntime::signal_count(), sig0 + 2);
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0 + 1,
            "the middle derived retired WHOLE — cell and recompute together; \
             the consumer's computation survives because its own handle lives"
        );

        a.set(3);
        SignalRuntime::flush();
        assert_eq!(
            c.peek(),
            20,
            "the consumer froze at its last value — the upstream computation \
             died with its cell, so nothing ever writes `b` again, `c` is \
             never re-dirtied, and the -1 sentinel is never observed"
        );
        assert_eq!(settled(), (sig0 + 2, comp0 + 1));

        // Repeated writes keep the frozen consumer frozen and quiet.
        for v in 4..9 {
            a.set(v);
            SignalRuntime::flush();
            assert_eq!(c.peek(), 20);
        }
        assert_eq!(settled(), (sig0 + 2, comp0 + 1));

        drop(scope);
        drop(a);
        drop(c);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A3 — an effect closure is the SOLE owner of a cell.
// =========================================================================

/// Attack: hand the only handle to an effect's closure. The cell must live
/// exactly as long as the effect — and `EffectHandle::drop` must release it
/// SYNCHRONOUSLY (the `dispose_computation` post-borrow stash), with the cell
/// reclaimed at the following drain.
#[test]
fn a3_effect_closure_sole_owner_cell_lives_exactly_as_long_as_the_effect() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let runs = Rc::new(Cell::new(0_u32));
        let seen = Rc::new(Cell::new(-1_i32));
        let s = Signal::new(0_i32);
        let weak = s.downgrade();

        let h = guarded_effect({
            let runs = Rc::clone(&runs);
            let seen = Rc::clone(&seen);
            // `s` MOVES here: the closure becomes the sole owner.
            move || {
                runs.set(runs.get() + 1);
                seen.set(s.get());
            }
        });
        assert_eq!((runs.get(), seen.get()), (1, 0), "registration run");
        assert_eq!(settled(), (sig0 + 1, comp0 + 1));
        assert!(
            weak.upgrade().is_some(),
            "a captured handle is a REAL owner — repeated drains cannot reclaim it"
        );

        // Drive the effect through a temporary upgrade: the temp handle must
        // neither leak the cell nor reclaim it when it drops.
        weak.upgrade().expect("owner alive").set(9);
        SignalRuntime::flush();
        assert_eq!((runs.get(), seen.get()), (2, 9));
        assert_eq!(
            settled(),
            (sig0 + 1, comp0 + 1),
            "the temporary upgrade left no residue"
        );

        drop(h);
        assert!(
            weak.upgrade().is_none(),
            "disposal dropped the closure — and with it the last handle — \
             synchronously, before any drain"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0,
            "the computation is gone immediately"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            sig0 + 1,
            "the cell is still in the pre-drain graveyard window"
        );
        assert_eq!(settled(), (sig0, comp0), "one drain reclaims both");
    });
}

// =========================================================================
// A4 — dep-swap: the ABANDONED branch held the last handle.
// =========================================================================

/// Attack: an effect with conditional reads abandons branch A mid-flush,
/// dropping the LAST handle to that branch's signal from INSIDE a computation
/// run. The token drop must be inert (TLS push only), the flush's own drain
/// must reclaim it, and the swapped dep set must stay live.
#[test]
fn a4_dep_swap_effect_drops_the_abandoned_branch_last_handle_mid_flush() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let flag = Signal::new(true);
        let b = Signal::new(100_i32);
        let a = Signal::new(1_i32);
        let weak_a = a.downgrade();
        // After this move, the slot holds the LAST handle to `a`.
        let slot: Rc<RefCell<Option<Signal<i32>>>> = Rc::new(RefCell::new(Some(a)));
        let seen = Rc::new(Cell::new(0_i32));

        let h = guarded_effect({
            let flag = flag.clone();
            let b = b.clone();
            let slot = Rc::clone(&slot);
            let seen = Rc::clone(&seen);
            move || {
                if flag.get() {
                    let guard = slot.borrow();
                    seen.set(guard.as_ref().expect("branch A live").get());
                } else {
                    // Abandon branch A: releases the LAST handle to `a`
                    // INSIDE a computation run, mid-flush.
                    let abandoned = slot.borrow_mut().take();
                    drop(abandoned);
                    seen.set(b.get());
                }
            }
        });
        assert_eq!(seen.get(), 1);
        assert_eq!(settled(), (sig0 + 3, comp0 + 1));

        flag.set(false);
        SignalRuntime::flush();
        assert_eq!(seen.get(), 100, "the swap happened");
        assert!(weak_a.upgrade().is_none(), "branch A's cell is orphaned");
        assert_eq!(
            SignalRuntime::signal_count(),
            sig0 + 2,
            "flush's own end-of-frame drain reclaimed the abandoned branch — \
             no explicit drain needed"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "the abandoned dep left no dirty residue behind"
        );

        // The NEW dep set is live and the dead one leaves no ghost edge.
        b.set(101);
        SignalRuntime::flush();
        assert_eq!(seen.get(), 101);
        flag.set(false);
        SignalRuntime::flush();
        assert_eq!(
            seen.get(),
            101,
            "re-running the abandoning branch is idempotent"
        );
        assert_eq!(settled(), (sig0 + 2, comp0 + 1));

        drop(h);
        drop(flag);
        drop(b);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A5 — scope drop sweeps an effect whose deps die WITH it.
// =========================================================================

/// Attack: park the only handles to a source cell AND a derived's output cell
/// inside computation closures owned by one scope, then drop the scope. The
/// teardown stash (`SignalScope::drop`, scope.rs:139/246) is the site where the
/// last handles are released — one drain must reclaim the entire cascade.
#[test]
fn a5_scope_drop_sweeps_effect_and_cascades_its_captured_deps() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let ticks = Rc::new(Cell::new(0_i32));
        let scope = SignalScope::new();
        let (weak_s, weak_d) = scope.run(|| {
            let s = Signal::new(2_i32);
            let d = derived({
                let s = s.clone();
                move || s.get() * 3
            });
            let weak_s = s.downgrade();
            let weak_d = d.downgrade();
            // `persist()` hands sole ownership to the scope: once this closure
            // returns, the ONLY handles live inside the two computations.
            effect({
                let ticks = Rc::clone(&ticks);
                move || ticks.set(ticks.get() + d.get() + s.get())
            });
            (weak_s, weak_d)
        });
        assert_eq!(ticks.get(), 8, "6 (derived) + 2 (source)");
        assert_eq!(settled(), (sig0 + 2, comp0 + 2));
        assert!(
            weak_s.upgrade().is_some() && weak_d.upgrade().is_some(),
            "closure-parked handles survive arbitrary drains"
        );

        drop(scope);
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0 + 1,
            "the scope sweeps the EFFECT it owns (scope-owned by default); the \
             DERIVED is unit-owned (F-B, card B) and is retired by the drain \
             below instead — the effect's teardown released the last handle to \
             its output cell, so the pair goes together one step later. The \
             asymmetry is doctrine (ARCH §4.3, Lifetimes)."
        );
        assert!(
            weak_d.upgrade().is_none(),
            "the teardown stash released the effect closure's captured handles \
             synchronously — the derived's output cell has no owner left"
        );
        assert!(
            weak_s.upgrade().is_some(),
            "…but the SOURCE still has one: the surviving derived's recompute \
             closure holds its own `s` clone. That is precisely what keeps a \
             scope-outliving derived WORKING (F-B) — and it makes the reclaim a \
             genuine two-link CASCADE for the drain below to unwind."
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            sig0 + 2,
            "graveyard window: the cells outlive their handles until the drain"
        );
        assert_eq!(
            settled(),
            (sig0, comp0),
            "ONE drain reclaims the whole teardown cascade: burying the \
             derived's output cell disposes its recompute, whose closure drop \
             releases the last `s` handle, whose grave the same drain loop picks \
             up — cells AND computations back to baseline"
        );

        SignalRuntime::flush();
        assert_eq!(
            settled(),
            (sig0, comp0),
            "a flush over the wreckage is clean"
        );
    });
}

// =========================================================================
// A6 — root_effect co-ownership across many scope generations.
// =========================================================================

/// Attack: mint a cell inside a per-generation scope, park its only handle in a
/// `root_effect` (homed in the never-disposed default scope), then kill the
/// mint scope. In v1 this was the dangling class; in v2 the cell must survive
/// its mint scope, stay reactive, and be reclaimed exactly when the effect
/// handle drops — over many generations, with FLAT counts.
#[test]
fn a6_root_effect_co_ownership_survives_many_scope_generations() {
    on_main(|| {
        let (sig0, comp0) = settled();

        for generation in 0..6_i32 {
            let hits = Rc::new(Cell::new(0_i32));
            let scope = SignalScope::new();
            let (h, weak) = scope.run(|| {
                let s = Signal::new(generation);
                let weak = s.downgrade();
                let hits = Rc::clone(&hits);
                (
                    guarded_root_effect(move || hits.set(hits.get() + s.get())),
                    weak,
                )
            });
            assert_eq!(hits.get(), generation, "gen {generation}: registration run");

            drop(scope);
            assert_eq!(
                SignalRuntime::computation_count(),
                comp0 + 1,
                "gen {generation}: a root effect is NOT swept by a droppable scope"
            );
            SignalRuntime::drain_graveyard();
            assert_eq!(
                SignalRuntime::signal_count(),
                sig0 + 1,
                "gen {generation}: the closure's handle keeps the cell alive past its mint scope"
            );

            // Still fully reactive after its mint scope died.
            let live = weak
                .upgrade()
                .expect("gen: cell alive via the effect closure");
            live.set(generation + 100);
            drop(live);
            SignalRuntime::flush();
            assert_eq!(
                hits.get(),
                generation + generation + 100,
                "gen {generation}: effect re-ran"
            );

            drop(h);
            assert_eq!(
                settled(),
                (sig0, comp0),
                "gen {generation}: handle drop reclaims the computation AND cascades to its cell"
            );
        }
    });
}

// =========================================================================
// A7 — a derived's CLOSURE owns the upstream derived's output cell.
// =========================================================================

/// Attack: consumer `c` co-owns producer `b`'s output cell through its closure.
/// Drop `c` and demand the WHOLE chain cascades in one drain: `c`'s pair
/// retires (the handle owns cell AND computation), the dying closure releases
/// the last `b` handle, and the same drain then retires `b`'s pair too. The
/// scope's later backstop sweep must be a clean no-op.
#[test]
fn a7_derived_closure_owning_upstream_output_cascades_at_handle_drop() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let a = Signal::new(1_i32);
        let scope = SignalScope::new();
        let (c, weak_b) = scope.run(|| {
            let b = derived({
                let a = a.clone();
                move || a.get() * 2
            });
            let weak_b = b.downgrade();
            // `b` MOVES into `c`'s closure: the consumer now OWNS the
            // producer's output cell.
            let c = derived(move || b.get() + 1);
            (c, weak_b)
        });
        SignalRuntime::flush();
        assert_eq!(c.peek(), 3);
        assert!(
            weak_b.upgrade().is_some(),
            "the consumer closure is a real owner of the producer's output cell"
        );
        assert_eq!(settled(), (sig0 + 3, comp0 + 2));

        a.set(5);
        SignalRuntime::flush();
        assert_eq!(c.peek(), 11);

        // Drop the consumer: ONE drain retires the entire chain — c's pair
        // first, then (via c's dying closure releasing the last `b` handle,
        // which lands in the drain's next batch) b's pair.
        drop(c);
        SignalRuntime::drain_graveyard();
        assert!(
            weak_b.upgrade().is_none(),
            "disposing the consumer's computation dropped its closure — and \
             with it the producer's last handle"
        );
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "the cascade reclaimed both cells and both computations; only `a` \
             survives"
        );

        // The retired chain is inert: a write to `a` reaches nobody.
        a.set(7);
        SignalRuntime::flush();
        assert_eq!(settled(), (sig0 + 1, comp0));
        assert_eq!(a.peek(), 7, "the source itself is unharmed");

        drop(scope);
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "the scope's backstop sweep over the already-retired chain is a \
             clean no-op"
        );
        drop(a);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A8 — a derived minted PER EFFECT RUN.
// =========================================================================

/// Attack: an effect body mints a fresh `derived` on every run and drops its
/// output handle immediately. BOTH sides must stay perfectly flat: the handle
/// owns the derived as a unit, so each throwaway's output cell AND recompute
/// computation are retired together at the flush's own drain — no zombie
/// residue accumulates, however many runs the effect makes.
#[test]
fn a8_derived_minted_per_effect_run_reclaims_its_cell_every_flush() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(0_i32);
        let last = Rc::new(Cell::new(-1_i32));
        let scope = SignalScope::new();
        let h = scope.run(|| {
            let src = src.clone();
            let last = Rc::clone(&last);
            guarded_effect(move || {
                // The effect's OWN dep.
                let base = src.get();
                // A derived minted inside a computation run: its output handle
                // dies the instant this body returns — and the handle owns the
                // PAIR, so the next drain retires the computation with the
                // cell. Nothing is left behind to recompute into a hole.
                let d = derived({
                    let src = src.clone();
                    move || src.get() + 1
                });
                // Subscribing would leave the surviving effect holding a dep edge onto a
                // unit retired at the very next drain — the zombie residue the ZERO-growth
                // assertions below exist to forbid.
                // PEEK-IN-SCOPE-OK: `d` is a per-run throwaway whose handle dies when this body returns.
                last.set(d.peek() + base - base);
            })
        });
        assert_eq!(last.get(), 1);
        assert_eq!(
            settled(),
            (sig0 + 1, comp0 + 1),
            "the throwaway derived is already retired WHOLE — cell and \
             computation; only `src` and the effect remain"
        );

        for i in 1..=5_i32 {
            src.set(i);
            // Flush INSIDE the scope so the per-run deriveds' backstop
            // registration lands in a disposable scope — under unit ownership
            // their reclaim no longer depends on it (the handle drop retires
            // them at the flush's own drain either way).
            scope.run(SignalRuntime::flush);
            assert_eq!(last.get(), i + 1, "iteration {i}: the effect still works");
            assert_eq!(
                SignalRuntime::signal_count(),
                sig0 + 1,
                "iteration {i}: ZERO output-cell growth"
            );
            assert_eq!(
                SignalRuntime::computation_count(),
                comp0 + 1,
                "iteration {i}: ZERO computation growth — each per-run derived \
                 retired whole at the flush's drain"
            );
        }
        assert_eq!(
            settled(),
            (sig0 + 1, comp0 + 1),
            "five effect runs later both counts are flat — no zombie residue"
        );

        drop(h);
        drop(scope);
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "the effect's disposal leaves nothing for the scope's backstop"
        );
        drop(src);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A9 — an effect disposes a SIBLING effect mid-flush.
// =========================================================================

/// Attack: dispose one dirty effect from inside another effect's run, while the
/// victim is already collected into the flush's dirty-effect list. That must
/// (a) not panic (the loop's `get_mut(comp) → continue` arm), (b) release the
/// victim closure's last handle so its dep cell is reclaimed at the same
/// flush's drain, and (c) leave the victim permanently inert.
#[test]
fn a9_effect_disposing_a_sibling_midflush_releases_the_siblings_deps() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let flag = Signal::new(false);
        let victim_runs = Rc::new(Cell::new(0_u32));
        let slot: Rc<RefCell<Option<openapp_signals::EffectHandle>>> = Rc::new(RefCell::new(None));

        // The killer is registered FIRST so the victim can be handed to it.
        let killer = guarded_effect({
            let flag = flag.clone();
            let slot = Rc::clone(&slot);
            move || {
                if flag.get() {
                    // Dispose a sibling effect from inside a computation run.
                    drop(slot.borrow_mut().take());
                }
            }
        });

        let victim_input = Signal::new(7_i32);
        let weak_victim_input = victim_input.downgrade();
        let victim = guarded_effect({
            let flag = flag.clone();
            let victim_runs = Rc::clone(&victim_runs);
            // `victim_input` MOVES here — the victim closure is its sole owner.
            move || {
                let _ = flag.get();
                victim_runs.set(victim_runs.get() + victim_input.get() as u32);
            }
        });
        *slot.borrow_mut() = Some(victim);
        assert_eq!(victim_runs.get(), 7);
        assert_eq!(settled(), (sig0 + 2, comp0 + 2));

        flag.set(true);
        SignalRuntime::flush();

        assert!(
            slot.borrow().is_none(),
            "the killer took the victim's handle"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0 + 1,
            "the victim computation was removed mid-flush; the killer survives"
        );
        assert!(
            weak_victim_input.upgrade().is_none(),
            "disposing the victim released its closure's sole handle"
        );
        assert_eq!(
            SignalRuntime::signal_count(),
            sig0 + 1,
            "the flush's own drain reclaimed the victim's dep cell"
        );
        assert!(!SignalRuntime::has_pending());

        // The victim is permanently inert; the killer stays reactive.
        // (Whether the victim got one final run before disposal is slot-order
        // dependent and deliberately NOT asserted — what IS pinned is that no
        // further write can ever move it again.)
        let frozen = victim_runs.get();
        for _ in 0..3 {
            flag.set(false);
            SignalRuntime::flush();
            flag.set(true);
            SignalRuntime::flush();
        }
        assert_eq!(
            victim_runs.get(),
            frozen,
            "a disposed effect never runs again, however many flushes follow"
        );
        assert_eq!(settled(), (sig0 + 1, comp0 + 1));

        drop(killer);
        drop(flag);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A10 — orphan a dep, then RE-ENTER the runtime in the same run.
// =========================================================================

/// Attack: inside one effect run, release the last handle to a signal this very
/// computation's dep set names, then call `flush()` re-entrantly — so the
/// NESTED drain disposes the cell while the OUTER flush is mid-iteration and
/// this computation sits on the tracking stack. Nothing may panic; the outer
/// flush must still converge; the effect must stay reactive afterwards.
#[test]
fn a10_orphan_a_dep_then_nested_flush_inside_the_same_effect_run() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let trigger = Signal::new(0_i32);
        let doomed = Signal::new(5_i32);
        let weak_doomed = doomed.downgrade();
        let slot: Rc<RefCell<Option<Signal<i32>>>> = Rc::new(RefCell::new(Some(doomed)));
        let observed = Rc::new(Cell::new(-1_i32));

        let h = guarded_effect({
            let trigger = trigger.clone();
            let slot = Rc::clone(&slot);
            let observed = Rc::clone(&observed);
            move || {
                let t = trigger.get();
                {
                    // Subscribe to the doomed cell on THIS run…
                    let guard = slot.borrow();
                    if let Some(d) = guard.as_ref() {
                        observed.set(d.get());
                    }
                }
                if t == 1 {
                    // …then orphan it and immediately re-enter the runtime.
                    drop(slot.borrow_mut().take());
                    SignalRuntime::flush();
                }
            }
        });
        assert_eq!(observed.get(), 5);
        assert_eq!(settled(), (sig0 + 2, comp0 + 1));

        trigger.set(1);
        SignalRuntime::flush();
        assert!(weak_doomed.upgrade().is_none());
        assert_eq!(
            settled(),
            (sig0 + 1, comp0 + 1),
            "the nested drain reclaimed the orphan; the outer flush completed cleanly"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "the re-entrant flush left the graph quiescent"
        );

        trigger.set(2);
        SignalRuntime::flush();
        assert_eq!(
            observed.get(),
            5,
            "the branch that read the dead cell is gone; the last observation stands"
        );
        assert_eq!(settled(), (sig0 + 1, comp0 + 1));

        drop(h);
        drop(trigger);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A11 — ABA: the reclaimed output slot is refilled by a FOREIGN type.
// =========================================================================

/// Attack: retire a derived (its `i32` output cell AND its computation go at
/// the drain — unit ownership), refill the freed slotmap slot(s) with `String`
/// cells, then hammer the old source. The FIRST wall is retirement itself:
/// nothing is left to run, so nothing can hold the stale output key. This test
/// pins the SECOND wall too — if retirement ever regressed and something stale
/// did write through a version-blind key, `write_derived_memoized` would put an
/// `i32` into a `String` cell (debug type-mismatch trip, silent corruption in
/// release). The squatters must come out byte-identical.
#[test]
fn a11_reclaimed_derived_output_slot_reused_by_a_foreign_type_is_never_clobbered() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let scope = SignalScope::new();
        let d = scope.run(|| {
            let src = src.clone();
            derived(move || src.get() * 2)
        });
        SignalRuntime::flush();
        assert_eq!(d.peek(), 2);
        drop(d);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "the derived retired whole at the drain — cell and computation"
        );

        // Refill the freed slot(s) with a DIFFERENT payload type.
        let squatters: Vec<Signal<String>> = (0..8)
            .map(|i| Signal::new(format!("squatter-{i}")))
            .collect();
        assert_eq!(settled(), (sig0 + 9, comp0));

        for v in 2..10 {
            src.set(v);
            SignalRuntime::flush();
        }

        for (i, s) in squatters.iter().enumerate() {
            assert_eq!(
                s.peek(),
                format!("squatter-{i}"),
                "squatter {i} untouched — the orphaned derived's stale output key \
                 is version-distinct from the reused slot"
            );
        }
        assert_eq!(settled(), (sig0 + 9, comp0));

        drop(squatters);
        drop(scope);
        drop(src);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A12 / A13 — the running computation is DISPOSED mid-run, then reads again.
//
//   *** BOTH TESTS ARE RED — THIS IS A FINDING, NOT A TEST BUG. ***
//
// `Graph::record_read` (graph.rs:292-301) direct-INDEXES the tracking-stack
// top:
//
//     let cell = &mut self.computations[comp];        // graph.rs:295
//
// Every OTHER site on this path is tolerant of a mid-run disposal:
//   * `Graph::enqueue_write`            → `self.computations.get_mut(c)`   (graph.rs:312)
//   * the flush's derived + effect loops → `get_mut(comp)` → `continue`    (graph.rs:756, 806)
//   * `run_computation` after `f()`      → never re-indexes the cell (it cloned the `Rc`)
//   * `dispose_computation` / `SignalScope::drop` are documented as composing
//     IDEMPOTENTLY ("whichever happens first disposes the effect, and the
//     other becomes a clean no-op" — effect.rs:43-45, scope.rs:225-230)
// and the SIGNAL-side analogue of exactly this hazard has a dedicated legible
// diagnostic (`Graph::guard_signal_alive`, used by `Signal::get`/`set`/`peek`
// precisely so a dead cell never reaches slotmap's opaque index panic).
// `record_read` is the one intolerant site, and it is reachable from ordinary
// public-API code that misuses NO handle:
//
//   A12 — a self-cancelling effect drops its own `EffectHandle` mid-run;
//   A13 — an effect tears down the `SignalScope` that owns it (subtree
//         teardown: "close the document, then read app-global state").
//
// In both, the very next `signal.get()` in the same body panics with slotmap's
// opaque `invalid SlotMap key used` at graph.rs:295.
//
// The correct behavior is the same tolerance the neighbours already have: a
// disposed computation has no dep set to maintain, so the record is a no-op —
// and it MUST be, because the else-branch of that `if` pushes `comp` into
// `signals[sig].subscribers`, resurrecting a dangling subscriber. That is the
// exact hazard `run_computation`'s own `PopOnDrop` rustdoc names ("a later
// bare `Signal::get` mis-subscribes a fresh signal to the dead comp …
// re-running it next flush", graph.rs:884-887) — guarded there only for the
// panic-unwind route, not for the dispose-while-running route.
//
// Suspected defect site: crates/openapp-signals/src/graph.rs:295.
// Suspected fix shape: `let Some(cell) = self.computations.get_mut(comp) else
// { return; };` — matching `enqueue_write` one function below it.
// =========================================================================

/// RED FINDING (see the block comment above): a self-cancelling effect that
/// reads a signal AFTER dropping its own handle must simply not record the
/// dep — the read still returns the live value, the effect stays disposed, and
/// the graph stays quiescent. It currently panics at graph.rs:295.
#[test]
fn a12_effect_dropping_its_own_handle_midrun_may_still_read() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let trigger = Signal::new(0_i32);
        let other = Signal::new(42_i32);
        let observed = Rc::new(Cell::new(-1_i32));
        let slot: Rc<RefCell<Option<openapp_signals::EffectHandle>>> = Rc::new(RefCell::new(None));

        let h = guarded_effect({
            let trigger = trigger.clone();
            let other = other.clone();
            let observed = Rc::clone(&observed);
            let slot = Rc::clone(&slot);
            move || {
                let t = trigger.get();
                if t == 1 {
                    // Self-cancel: removes THIS running computation from the
                    // graph while it is still on the tracking stack.
                    drop(slot.borrow_mut().take());
                    // …and then keep reading. A disposed computation has no
                    // dep set to maintain, so this must be a plain read.
                    observed.set(other.get());
                }
            }
        });
        *slot.borrow_mut() = Some(h);
        assert_eq!(settled(), (sig0 + 2, comp0 + 1));

        trigger.set(1);
        SignalRuntime::flush();

        assert_eq!(
            observed.get(),
            42,
            "the post-disposal read returns the live value"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0,
            "the effect stayed disposed"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "no dangling subscriber was resurrected onto `other`"
        );

        // A write to the signal the DEAD computation read must not revive it.
        other.set(43);
        SignalRuntime::flush();
        assert_eq!(observed.get(), 42, "the disposed effect never ran again");
        assert_eq!(settled(), (sig0 + 2, comp0));

        drop(trigger);
        drop(other);
        assert_eq!(settled(), (sig0, comp0));
    });
}

/// RED FINDING (see the block comment above A12): the same defect reached
/// through the *scope* teardown route — an effect that drops the `SignalScope`
/// owning it (a subtree teardown) and then reads app-global state.
#[test]
fn a13_effect_dropping_its_owning_scope_midrun_may_still_read() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let trigger = Signal::new(0_i32);
        let global = Signal::new(42_i32);
        let observed = Rc::new(Cell::new(-1_i32));
        let slot: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));

        let scope = SignalScope::new();
        scope.run(|| {
            let trigger = trigger.clone();
            let global = global.clone();
            let observed = Rc::clone(&observed);
            let slot = Rc::clone(&slot);
            effect(move || {
                let t = trigger.get();
                if t == 1 {
                    // Tear down the subtree this effect itself belongs to —
                    // `SignalScope::drop` sweeps THIS running computation.
                    drop(slot.borrow_mut().take());
                    // Then read app-global state that outlives the subtree.
                    observed.set(global.get());
                }
            })
        });
        *slot.borrow_mut() = Some(scope);
        assert_eq!(settled(), (sig0 + 2, comp0 + 1));

        trigger.set(1);
        SignalRuntime::flush();

        assert_eq!(
            observed.get(),
            42,
            "the post-teardown read returns the live global value"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0,
            "the scope swept the effect"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "no dangling subscriber was resurrected onto the global"
        );

        global.set(43);
        SignalRuntime::flush();
        assert_eq!(observed.get(), 42, "the swept effect never ran again");
        assert_eq!(settled(), (sig0 + 2, comp0));

        drop(trigger);
        drop(global);
        assert_eq!(settled(), (sig0, comp0));
    });
}

#[test]
fn retained_effect_pending_run_is_local_clean_and_scope_owned() {
    on_main(|| {
        let source = Signal::new(0_u32);
        let watched = source.clone();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let observations = seen.clone();
        let scope = SignalScope::new();
        let expected = scope.run(openapp_signals::current_scope);
        let handle = scope.run(|| {
            guarded_effect(move || {
                observations
                    .borrow_mut()
                    .push((watched.get(), openapp_signals::current_scope()));
            })
        });
        let other_source = Signal::new(0_u32);
        let other_input = other_source.clone();
        let other_calls = Rc::new(Cell::new(0));
        let count = other_calls.clone();
        let _other = guarded_root_effect(move || {
            let _ = other_input.get();
            count.set(count.get() + 1);
        });
        source.set(1);
        other_source.set(1);
        let caller = SignalScope::new();
        caller.run(|| {
            let prior = openapp_signals::current_scope();
            assert!(handle.run_pending());
            assert_eq!(
                openapp_signals::current_scope(),
                prior,
                "callee restores caller scope"
            );
        });
        assert_eq!(&*seen.borrow(), &[(0, expected), (1, expected)]);
        assert_eq!(
            other_calls.get(),
            1,
            "unrelated dirty application effect did not run"
        );
        assert!(!handle.run_pending(), "clean handle does no work");
        source.set(2);
        drop(scope);
        assert!(
            !handle.run_pending(),
            "scope disposal retires a pending handle"
        );
        SignalRuntime::flush();
        assert_eq!(
            other_calls.get(),
            2,
            "ordinary flush still serves unrelated work"
        );
        assert_eq!(seen.borrow().len(), 2);
    });
}

#[test]
fn retained_effect_pending_run_preserves_same_source_reentrant_write() {
    on_main(|| {
        let source = Signal::new(0_u32);
        let input = source.clone();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let observations = seen.clone();
        let handle_slot = Rc::new(RefCell::new(None::<Rc<openapp_signals::EffectHandle>>));
        let during = handle_slot.clone();
        let handle = Rc::new(guarded_root_effect(move || {
            let value = input.get();
            observations.borrow_mut().push(value);
            if value == 1 {
                input.set(2);
                assert!(
                    !during.borrow().as_ref().unwrap().run_pending(),
                    "same handle cannot recursively execute"
                );
            }
        }));
        *handle_slot.borrow_mut() = Some(handle.clone());
        source.set(1);
        assert!(handle.run_pending());
        assert_eq!(&*seen.borrow(), &[0, 1]);
        assert!(
            handle.run_pending(),
            "write made during the earlier callback remains owed"
        );
        assert_eq!(&*seen.borrow(), &[0, 1, 2]);
        assert!(!handle.run_pending());
        handle_slot.borrow_mut().take();
        SignalRuntime::flush();
        assert_eq!(
            &*seen.borrow(),
            &[0, 1, 2],
            "normal flush does not repeat the already served computation"
        );
    });
}

#[test]
fn retained_effect_service_cannot_run_another_handle_inside_a_user_effect() {
    on_main(|| {
        let target_source = Signal::new(0_u32);
        let input = target_source.clone();
        let target_calls = Rc::new(Cell::new(0));
        let count = target_calls.clone();
        let target = Rc::new(guarded_root_effect(move || {
            let _ = input.get();
            count.set(count.get() + 1);
        }));
        let trigger = Signal::new(false);
        let trigger_input = trigger.clone();
        let calls = target_calls.clone();
        let inner_target = target.clone();
        let _driver = guarded_root_effect(move || {
            if trigger_input.get() {
                target_source.set(1);
                assert!(
                    !inner_target.run_pending(),
                    "another handle cannot bypass the active effect scheduler"
                );
                assert_eq!(
                    calls.get(),
                    1,
                    "refused target remains unexecuted in the driver"
                );
            }
        });
        trigger.set(true);
        SignalRuntime::flush();
        assert_eq!(
            target_calls.get(),
            2,
            "the normal metered scheduler still serves the refused work"
        );
        assert!(!target.run_pending());
    });
}

#[test]
fn retained_effect_service_refuses_derived_initialization_and_recomputation() {
    on_main(|| {
        let target_source = Signal::new(0_u32);
        let input = target_source.clone();
        let target_calls = Rc::new(Cell::new(0));
        let count = target_calls.clone();
        let target = Rc::new(guarded_root_effect(move || {
            let _ = input.get();
            count.set(count.get() + 1);
        }));
        let trigger = Signal::new(1_u32);
        let trigger_input = trigger.clone();
        let inner_target = target.clone();
        let output = derived(move || {
            let value = trigger_input.get();
            target_source.set(value);
            assert!(
                !inner_target.run_pending(),
                "even the initial untracked derived body is not a service boundary"
            );
            value
        });
        assert_eq!(output.get(), 1);
        assert_eq!(target_calls.get(), 1);
        assert!(
            target.run_pending(),
            "outer direct-input service remains available"
        );
        trigger.set(2);
        SignalRuntime::settle_derived();
        assert_eq!(output.get(), 2);
        assert_eq!(
            target_calls.get(),
            2,
            "derived-only settle does not run the effect through this API"
        );
        assert!(target.run_pending());
        assert_eq!(target_calls.get(), 3);
        SignalRuntime::flush();
        assert_eq!(target_calls.get(), 3);
    });
}
