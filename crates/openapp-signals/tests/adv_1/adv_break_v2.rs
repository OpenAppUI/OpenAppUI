//! ADVERSARIAL BREAK-IT suite for Signals V2 (branch `sv2-adversarial`).
//!
//! Goal: falsify the V2 token model's headline claims through PUBLIC API ONLY —
//! no `mem::forget`, no `persist`, no crate internals, no `unsafe`. The claims
//! under attack, as they stood at hunt time (the `Signal` rustdoc's "Ownership"
//! bullets — signal.rs:114-147 today — plus ARCH §4.3/§4.7):
//!
//!   C1 "No leak-by-losing-track. A cell nobody holds a handle to is reclaimed
//!       on the next flush. There is no immortal default."
//!   C2 "[`Signal::new_shared_payload`] [is] the one greppable spelling that can
//!       construct a cycle-capable cell."
//!       — SCOPED SINCE (card F, finding g2): the claim now reads "…that can
//!       construct a PAYLOAD-carried cycle", and the closure-carried shape `g2`
//!       exhibits is documented beside it. See `g2`'s dossier.
//!   C3 "No read-after-reclaim. Holding a handle IS proof the cell is alive."
//!   C4 "Scopes own COMPUTATIONS, not cells."  ⇒ a `derived` is a PAIR whose two
//!       halves now have two DIFFERENT owners. What happens when they tear?
//!       — RETIRED SINCE (card B, finding F-B): "Scopes own EFFECTS, not cells
//!       and not deriveds"; the pair is indivisible and handle-owned. See `r5`.
//!
//! Two defect families survived the hunt; the `r*` tests are RED witnesses for
//! them (each asserts the CORRECT behavior, so a real fix turns it green):
//!
//!   **F-A — registration is not panic-safe.** `derived()` allocated its output
//!   cell but minted the owning `SignalToken` only at the very end, running
//!   USER CODE (the tracked registration run) in between. `effect()` had the
//!   same shape — the `EffectHandle` was built after the registration run. A
//!   panic in that window stranded the half-built object with NO owner and NO
//!   handle — permanently, and linearly per occurrence.
//!
//!   **FIXED (card A, owner-first ordering).** Both constructors now mint the
//!   owner BEFORE the run that executes user code, so a registration panic
//!   unwinds through a live owner and the ordinary reclaim path retires
//!   everything. `r1`-`r4` were RED for this and are now the regression pins;
//!   `r2`/`r3`'s liveness arms were INVERTED (they used to be positive proof
//!   the zombie was live) and each gained a reclaim-point arm — see their
//!   per-test dossiers. `g1` is unchanged and still scopes the window from the
//!   other side.
//!
//!   **F-B — split ownership tears silently.** Drop a `derived`'s owning scope
//!   while holding its handle and the recompute dies while the cell lives. Reads
//!   keep succeeding and keep returning a frozen value: no panic, no diagnostic,
//!   `has_pending()` false.
//!
//!   **FIXED (card B, the unit is indivisible).** `SignalScope::drop` skips a
//!   derived whose output cell is still present; the pair retires together on
//!   the last handle's drop. `r5`/`r6` were RED for this and are now the
//!   regression pins; `g3`'s ABA precondition went with it and that witness was
//!   rewritten around the new contract — see its dossier.
//!
//!   **r7 — a DOC defect, not a behavioral one** (`Signal::update`'s panic
//!   guarantee). Re-baselined by card F onto the true contract rather than
//!   "fixed": the write-back is the transaction, and it is the only thing an
//!   unwind discards. Its four arms and the rustdoc/ARCH §4.2 text moved
//!   together — see its dossier.
//!
//! The `g*` tests are attacks that FAILED — they pass, and are kept as
//! regression pins for the parts of the model that held up. `g2` is the one
//! exception: its attack SUCCEEDED, and it is green because it asserts the
//! leak. Card F corrected the doctrine it falsified rather than the code.
//!
//! Counting discipline (house `adv_v2_*` idiom): every assertion is a delta
//! against a per-test `settled()` baseline (drain FIRST so sibling residue never
//! skews it), and BOTH the cell count and the computation count are pinned so a
//! fix cannot trade one leak for the other.

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::sync::mpsc;

use openapp_signals::{derived, guarded_effect, ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_trace::{clear_subscriber, set_subscriber, FieldValue, Subscriber, Trace};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f`, swallowing an expected panic, with the default hook muted so the
/// adversarial panics don't spam the test log. Returns `true` if `f` panicked.
fn expect_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

/// Records the `signal` field of every `signal::set` trace event dispatched
/// while `body` runs, then restores the previous subscriber.
///
/// The subscriber slot is process-global, but every body in this binary runs
/// on the singleton `on_main` worker, so install → act → clear is serialized
/// against its neighbours. `Subscriber` demands `Send`; an `mpsc::Sender` is
/// the `unsafe`-free way to hand the captured keys back (the house idiom from
/// `spec_p4_14_3_signal_unsubscribe_emit.rs`).
fn with_signal_set_recorder<F: FnOnce()>(body: F) -> Vec<u64> {
    struct Recorder {
        tx: mpsc::Sender<u64>,
    }
    impl Subscriber for Recorder {
        fn on_trace(&mut self, trace: Trace<'_>) {
            if let Trace::Event { name, fields, .. } = trace {
                if name == "signal::set" {
                    for (k, v) in fields {
                        if let ("signal", FieldValue::U64(n)) = (*k, v) {
                            let _ = self.tx.send(*n);
                        }
                    }
                }
            }
        }
    }

    let (tx, rx) = mpsc::channel::<u64>();
    let _prev = set_subscriber(Box::new(Recorder { tx }));
    body();
    let _ = clear_subscriber();
    let mut out = Vec::new();
    while let Ok(k) = rx.try_recv() {
        out.push(k);
    }
    out
}

// #########################################################################
// F-A — registration is not panic-safe
// #########################################################################

// =========================================================================
// R1 — a panic in `derived()`'s TRACKED registration run must not leak the
//      output cell.
// =========================================================================
//
// `derived()` allocated the output cell (step 2) and minted its owning
// `SignalToken` only at the very end (`signal_from_raw`). In between, the
// tracked registration run executed the user closure. A panic there unwound out
// of `derived()` before any token existed — and the ONLY reclaim path in V2 is
// last-handle-drop, so no handle ever existing meant no drop ever happening.
// The cell was immortal.
//
// Registering inside an explicit scope isolates the finding to the CELL: the
// comp half WAS registered against the scope (step 4) and is swept at scope
// drop, so anything left over here is the cell alone.
//
// CONTRACT PINNED (post-fix): the owning handle is minted BEFORE the tracked
// run, so the unwind buries the cell exactly as a last-handle drop would.
#[test]
fn r1_derived_registration_panic_must_not_leak_the_output_cell() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let calls = Rc::new(Cell::new(0_u32));

        {
            let scope = SignalScope::new();
            let panicked = expect_panic(|| {
                let src = src.clone();
                let calls = Rc::clone(&calls);
                scope.run(|| {
                    let _d = derived(move || {
                        let v = src.get();
                        calls.set(calls.get() + 1);
                        // Run 1 = the UNTRACKED initial-value run (`derived`
                        // step 2, before any allocation). Run 2 = the TRACKED
                        // dep-capture run (step 6) — the one that happens after
                        // the cell already exists.
                        assert!(calls.get() < 2, "adv: derived body panics on tracked run");
                        v * 2
                    });
                });
            });
            assert!(panicked, "the tracked registration run must have panicked");
            assert_eq!(calls.get(), 2, "both registration runs were entered");
        } // scope drops ⇒ the computation half is swept

        // `src` is still held, so +1 cell is legitimate. Anything ABOVE that is
        // the stranded derived output cell.
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "F-A / C1: a `derived()` whose TRACKED registration run panicked \
             must strand no output cell. Regression shape: the cell allocated \
             at step 2 but the owning token minted only AFTER the tracked run, \
             so the cell exists with NO owner in the world and last-handle-drop \
             can never fire for it."
        );

        drop(src);
        assert_eq!(
            settled(),
            (sig0, comp0),
            "and dropping every user handle must return to baseline"
        );
    });
}

// =========================================================================
// R2 — the same panic in the DEFAULT scope must not strand BOTH halves as
//      an immortal zombie that keeps running user code.
// =========================================================================
//
// Outside an explicit `SignalScope`, `derived()` homes its comp in the
// never-disposed thread-local default scope. Under the ORIGINAL (defective)
// ordering a registration panic therefore stranded the cell (no token — see R1)
// AND the computation (no scope will ever sweep it, and `derived` returns no
// disposal handle). The comp kept the dep edge it had recorded before dying, so
// every later write to that dep re-ran the user's closure: a live zombie
// computation — precisely the class the D3 producer back-link was added to
// retire, reached through the registration window instead of through a lost
// handle.
//
// **CONTRACT PINNED (post-fix, owner-first ordering).** `derived()` now mints
// the owning token BEFORE the tracked registration run, so the panic unwinds
// through a live owner: `SignalToken::drop` queues the PAIR (output cell +
// producer computation) on the graveyard exactly as an ordinary last-handle
// drop does, and V2's single reclaim point — the drain — retires both. The two
// arms below pin that end to end: the drain reclaims both halves, and the
// computation is inert afterwards (writing the dep it recorded before dying
// reaches nothing). The panic itself still propagates, which `expect_panic`
// asserts.
//
// NOTE for future readers: this test's two middle arms used to assert the
// OPPOSITE — they were POSITIVE proof that the stranded computation was live,
// pinning the defect. They were inverted (not weakened) when the fix landed,
// and the reclaim assertion added here is strictly stronger than the trailing
// baseline check that was the original witness's only fix-facing arm.
#[test]
fn r2_default_scope_registration_panic_must_not_leak_an_immortal_zombie() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let calls = Rc::new(Cell::new(0_u32));

        let panicked = expect_panic(|| {
            let src = src.clone();
            let calls = Rc::clone(&calls);
            // NO explicit scope ⇒ default (never-disposed) scope.
            let _d = derived(move || {
                let v = src.get();
                calls.set(calls.get() + 1);
                // Panic on the tracked run ONLY, then stay benign. A body that
                // panicked unconditionally would wedge every later flush on this
                // shared worker thread — a real consequence of this defect (see
                // the module banner), but not one to inflict on sibling tests.
                assert!(calls.get() != 2, "adv: derived body panics on tracked run");
                v * 2
            });
        });
        assert!(panicked);
        assert_eq!(calls.get(), 2);

        // ARM 1 — the panic unwound through a LIVE owner, so BOTH halves are on
        // the graveyard and the very next drain retires them. `src` is still
        // held, hence `sig0 + 1`; anything above that is a stranded cell, and
        // any computation above `comp0` is a stranded recompute. No scope drop,
        // no handle drop, nothing else happens in between — this is the panic
        // path and nothing but the panic path.
        SignalRuntime::drain_graveyard();
        assert_eq!(
            (
                SignalRuntime::signal_count(),
                SignalRuntime::computation_count()
            ),
            (sig0 + 1, comp0),
            "F-A / C1: a default-scope `derived()` whose TRACKED registration \
             run panicked must leave nothing behind. The owning token is minted \
             before that run, so the unwind drops it and queues the pair (cell \
             + producer computation) for reclaim; the drain is V2's single \
             reclaim point. Regression shape: the token minted AFTER the run \
             ⇒ no owner ever exists ⇒ neither half is ever reclaimable."
        );

        // ARM 2 — and the computation is INERT, not merely uncounted: writing
        // the dep it recorded before it died must reach no user code.
        let before = calls.get();
        src.set(2);
        SignalRuntime::flush();
        assert_eq!(
            calls.get(),
            before,
            "the reclaimed computation must not re-run the panicking closure \
             (calls {before} -> {}) — a stranded default-scope comp keeps its \
             recorded dep edge and would fire on every later write, forever",
            calls.get()
        );

        drop(src);
        assert_eq!(
            settled(),
            (sig0, comp0),
            "and dropping every user handle must return to baseline"
        );
    });
}

// =========================================================================
// R3 — `effect()` must not leak its computation when the registration run
//      panics.
// =========================================================================
//
// `register_effect_in_scope` used to insert the comp, push it onto the scope,
// run it once, and only THEN build the `EffectHandle`. A panic in that first
// run unwound before the handle existed, so the caller had no way to dispose
// the effect early — and in the default scope nothing else ever would.
//
// **CONTRACT PINNED (post-fix, owner-first ordering).** The `EffectHandle` is
// now constructed BEFORE the registration run, so it is a live local across it
// and the unwind runs `EffectHandle::drop` → `dispose_computation`. Unlike the
// `derived` cell (which rides the deferred graveyard), this reclaim is EAGER —
// the arm below deliberately measures `computation_count()` with NO drain in
// between, so it fails if the fix ever degrades into "reclaimed later by some
// sweep" instead of "disposed on the unwind path".
//
// NOTE for future readers: the middle arm used to assert the OPPOSITE (positive
// proof the stranded effect was still firing), pinning the defect. It was
// inverted — not weakened — when the fix landed.
#[test]
fn r3_effect_registration_panic_must_not_leak_the_computation() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let calls = Rc::new(Cell::new(0_u32));

        let panicked = expect_panic(|| {
            let src = src.clone();
            let calls = Rc::clone(&calls);
            let _h = guarded_effect(move || {
                let _ = src.get();
                calls.set(calls.get() + 1);
                assert!(calls.get() != 1, "adv: effect body panics on its first run");
            });
        });
        assert!(panicked);
        assert_eq!(calls.get(), 1, "the registration run was entered");

        // ARM 1 — EAGERLY disposed on the unwind path. No drain, no flush, no
        // scope teardown between the panic and this read: the only thing that
        // can have retired the computation is the handle's own `Drop`.
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0,
            "F-A: an `effect()` whose registration run panicked must leave no \
             computation behind. The `EffectHandle` is constructed BEFORE that \
             run, so the unwind drops it and `dispose_computation` removes the \
             effect and unsubscribes its deps. Regression shape: the handle \
             built AFTER the run ⇒ nothing owns the comp ⇒ in the \
             never-disposed default scope it is immortal."
        );

        // ARM 2 — and it is INERT: the dep it read before panicking must reach
        // no user code.
        let before = calls.get();
        src.set(2);
        SignalRuntime::flush();
        assert_eq!(
            calls.get(),
            before,
            "the disposed effect must not fire again (calls {before} -> {})",
            calls.get()
        );

        drop(src);
        assert_eq!(
            settled(),
            (sig0, comp0),
            "and dropping every user handle must return to baseline"
        );
    });
}

// =========================================================================
// R4 — the leak is LINEAR: N panicking registrations strand N cells.
// =========================================================================
//
// Severity probe for F-A. A derived body that panics on some inputs, inside a
// view/build closure a host re-runs per frame (and whose panics a host catches),
// grows the arena without bound.
#[test]
fn r4_repeated_registration_panics_must_not_leak_linearly() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(1_i32);
        const REBUILDS: usize = 50;

        for _ in 0..REBUILDS {
            let scope = SignalScope::new();
            let calls = Rc::new(Cell::new(0_u32));
            let panicked = expect_panic(|| {
                let src = src.clone();
                let calls = Rc::clone(&calls);
                scope.run(|| {
                    let _d = derived(move || {
                        let v = src.get();
                        calls.set(calls.get() + 1);
                        assert!(calls.get() < 2, "adv: rebuild N panics");
                        v * 2
                    });
                });
            });
            assert!(panicked);
        }

        let (sig_now, comp_now) = settled();
        assert_eq!(
            (sig_now, comp_now),
            (sig0 + 1, comp0),
            "F-A severity: {REBUILDS} panicking registrations stranded \
             {} cells — the leak is LINEAR in occurrences, i.e. unbounded for a \
             per-frame rebuild whose derived body can panic",
            sig_now.saturating_sub(sig0 + 1)
        );
        drop(src);
    });
}

// #########################################################################
// F-B — split ownership tears silently
// #########################################################################

// =========================================================================
// R5 — a `derived` outliving its scope becomes a SILENTLY STALE signal.
// =========================================================================
//
// C4 said "scopes own COMPUTATIONS, not cells" — so a `derived`'s two halves
// had two different owners. Dropping the scope while holding the handle tore
// the pair: the cell stayed alive (C3 holds — the handle proves it), but the
// recompute was gone, so the value froze at whatever it last held.
// `peek`/`get` kept succeeding. No panic, no diagnostic, no trace event, and
// `has_pending()` was false, so no host wake would ever repair it.
//
// The crate's own scope.rs comment ("DEAD IN V2: no code path ever pushes into
// `ScopeCell::signals` any more") says V1 removed the cell WITH the scope — i.e.
// V1 answered this shape with `dropped_signal_panic`'s loud, actionable message.
// V2 answered it with silently wrong data, which for a UI framework is the worse
// failure mode: the widget reads the frozen value and paints it.
//
// **FIXED (card B, complete unit ownership).** A `derived` is a UNIT and its
// `Signal<T>` handle owns BOTH halves (`SignalToken::producer`). The scope sweep
// now SKIPS a `Derived` whose output cell is still present, so a derived lives
// exactly as long as its last handle and is retired — both halves at once — by
// the graveyard drain. Its captured dep handles keep it working after its
// registering scope is gone. Effects stay scope-owned; the asymmetry is doctrine
// (ARCH §4.3, Lifetimes).
//
// TWO ARMS OF THIS WITNESS WERE INVERTED by that blessing, because they pinned
// the tear itself as the expected state: the post-teardown `settled()` count
// (which asserted the computation was GONE) and the `runs` tally (which asserted
// the recompute NEVER RAN AGAIN). Both now pin the opposite — the unit survives
// whole and tracks every source step — which is strictly stronger than the
// closing `peek() == 60` on its own: a fix that merely made the frozen read
// panic would satisfy neither.
#[test]
fn r5_derived_orphaned_by_scope_teardown_must_not_read_silently_stale() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let runs = Rc::new(Cell::new(0_u32));

        let d = {
            let scope = SignalScope::new();
            let src = src.clone();
            let runs = Rc::clone(&runs);
            scope.run(|| {
                derived(move || {
                    runs.set(runs.get() + 1);
                    src.get() * 10
                })
            })
            // `scope` drops HERE — `SignalScope::drop` must leave the derived's
            // recompute computation alone: `d` owns the whole unit.
        };

        SignalRuntime::flush();
        assert_eq!(d.peek(), 10, "value from the registration run");
        assert!(
            d.is_alive(),
            "C3 holds — the handle keeps the cell alive across scope teardown"
        );
        assert_eq!(
            settled(),
            (sig0 + 2, comp0 + 1),
            "the unit survives WHOLE: the handle owns the output cell AND its \
             recompute, so scope teardown swept neither (F-B). A count of \
             `comp0` here is the tear."
        );

        let runs_at_registration = runs.get();

        // Drive the source hard. A live derived tracks every step.
        for v in 2..=6_i32 {
            src.set(v);
            SignalRuntime::flush();
        }

        assert_eq!(
            runs.get(),
            runs_at_registration + 5,
            "the recompute ran once per source write — it was NOT swept with \
             its scope, and its captured `src` handle keeps it working"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "the runtime is quiescent after the last flush"
        );
        assert_eq!(
            d.peek(),
            60,
            "F-B: `derived()` must not hand back a handle that reads 10 forever \
             while its source says 6. Reads succeed, so nothing would surface \
             the breakage — the handle co-owns the recompute, so scope teardown \
             cannot sweep a still-held derived."
        );

        // …and the unit is still jointly reclaimable: dropping the last handle
        // retires BOTH halves at the next drain, so the fix trades no leak for
        // the freeze it removed.
        drop(d);
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "last-handle drop retires the output cell AND its recompute; only \
             `src` survives"
        );
        drop(src);
    });
}

// =========================================================================
// R6 — the tear accumulates: N rebuilds leave N frozen deriveds.
// =========================================================================
//
// Severity probe for F-B, in the shape it actually reaches an app: a per-row /
// per-build scope mints a `derived`, the handle is stored in longer-lived state,
// the scope is torn down on the next diff. Every survivor is a live-looking,
// permanently-frozen signal.
#[test]
fn r6_scope_churn_must_not_accumulate_frozen_deriveds() {
    on_main(|| {
        let src = Signal::new(1_i32);
        const ROWS: usize = 20;

        let mut kept: Vec<ReadSignal<i32>> = Vec::new();
        for _ in 0..ROWS {
            let scope = SignalScope::new();
            let src2 = src.clone();
            kept.push(scope.run(|| derived(move || src2.get() * 10)));
            // scope dropped each iteration
        }
        SignalRuntime::flush();

        src.set(7);
        SignalRuntime::flush();

        let frozen = kept.iter().filter(|d| d.peek() != 70).count();
        assert_eq!(
            frozen, 0,
            "F-B severity: {frozen}/{ROWS} surviving deriveds read a stale value \
             after their per-build scope was torn down. Each is readable, alive \
             per `is_alive()`, and permanently wrong."
        );
    });
}

// =========================================================================
// R7 — `Signal::update`'s panic guarantee, RE-BASELINED onto the true one.
// =========================================================================
//
// ORIGINAL SHAPE (wave 1). The rustdoc said, flatly: "If the user closure
// panics, the write-back step never runs and the cell preserves the pre-update
// value." The witness asserted exactly that sentence — `s = 1`, a closure that
// self-`set`s 7 and then panics, `s.peek() == 1` — and it was RED at 7. True of
// the write-back; false as stated, because the closure runs OUTSIDE the graph
// borrow (P3.5.13's whole point), so the `set` it performed had already
// committed, dirty mark and all, before the unwind reached `update`.
//
// ADJUDICATION (card F): the DOC was wrong, not the semantics. Rolling a
// nested `set` back would mean `update` silently reverting another, complete
// transaction — and the same shadowing rule already holds on the success path,
// where the write-back overwrites the nested `set` ("last write wins on
// `update` return"). An unwind simply removes the shadowing write. So the
// contract is re-stated as: **the write-back IS the transaction, and it is the
// only thing an unwind discards.** signal.rs's "Panic safety" block was
// rewritten to say that, and this witness re-baselined to pin it at full
// strength — witness and doc move in lockstep, which is the whole point of a
// witness that asserts a doc.
//
// FOUR ARMS, each falsifiable independently:
//
//   A — a self-write inside the closure SURVIVES the unwind, as a complete
//       transaction: value AND dirty mark (a subscriber sees 7 on the next
//       flush). The `&mut T` local's 99 is nowhere.
//   B — with NO self-write, the pre-update value is intact. This is the half
//       the old doc got right, and it is what makes arm A a statement about
//       committed writes rather than about unwinding in general.
//   C — the update's OWN dirty enqueue is discarded too: after arm B's
//       panicking update, a subscriber does NOT re-run. (An implementation
//       that moved `enqueue_write` ahead of `f(&mut local)` would keep arm B's
//       value assertion green and flip this one RED.)
//   D — the ONE thing that does escape by design: `signal::set` is emitted
//       BEFORE the closure runs (§15.3's "set fired → value changed"
//       chronology), so a panicking update leaves an event in the trace stream
//       with no value change behind it. Pinned so the doc sentence saying so
//       is load-bearing rather than another unchecked claim.
#[test]
fn r7_update_panic_discards_only_its_own_write_back_not_the_closures_committed_writes() {
    on_main(|| {
        // ---- Arm A — the closure's self-`set` is its own committed txn ----
        let s = Signal::new(1_i32);
        let seen = Rc::new(Cell::new(0_i32));
        let _watch = {
            let s = s.clone();
            let seen = Rc::clone(&seen);
            guarded_effect(move || seen.set(s.get()))
        };
        SignalRuntime::flush();
        assert_eq!(
            seen.get(),
            1,
            "baseline: the watcher observes the initial 1"
        );

        let panicked = expect_panic({
            let s = s.clone();
            move || {
                s.update(|v| {
                    *v = 99; // discarded — the write-back never happens
                    s.set(7); // NOT discarded: `f` runs outside the graph borrow
                    panic!("adv: update closure panics after a self-write");
                });
            }
        });
        assert!(panicked, "arm A: the panic must propagate out of `update`");

        assert_eq!(
            s.peek(),
            7,
            "arm A: the write-back is the only transaction an unwind discards. \
             The closure's `s.set(7)` ran outside the graph borrow and had \
             already committed; 99 lived only in the `&mut T` local and never \
             reached the cell. Observed {}: 99 means the write-back fired on \
             the unwind path, 1 means `update` rolled back a completed \
             transaction it does not own — both contradict signal.rs's \
             \"Panic safety\" block.",
            s.peek()
        );

        SignalRuntime::flush();
        assert_eq!(
            seen.get(),
            7,
            "arm A: the surviving write is COMPLETE, not just a value — the \
             nested `set` carried its own dirty enqueue, so the subscriber \
             re-ran against 7 on the next flush"
        );

        // ---- Arm B — no self-write ⇒ the pre-update value is intact ----
        let t = Signal::new(1_i32);
        let t_runs = Rc::new(Cell::new(0_u32));
        let _t_watch = {
            let t = t.clone();
            let t_runs = Rc::clone(&t_runs);
            guarded_effect(move || {
                let _ = t.get();
                t_runs.set(t_runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        let runs_before = t_runs.get();

        let panicked = expect_panic({
            let t = t.clone();
            move || {
                t.update(|v| {
                    *v = 99;
                    panic!("adv: update closure panics with NO self-write");
                });
            }
        });
        assert!(panicked, "arm B: the panic must propagate out of `update`");
        assert_eq!(
            t.peek(),
            1,
            "arm B: a closure that committed nothing leaves the pre-update \
             value standing — the write-back never ran, so 99 is nowhere. \
             Observed {}",
            t.peek()
        );

        // ---- Arm C — the update's OWN dirty enqueue is discarded too ----
        SignalRuntime::flush();
        assert_eq!(
            t_runs.get(),
            runs_before,
            "arm C: `enqueue_write` lives in the write-back step, so an \
             `update` that unwinds notifies nobody. The subscriber re-ran \
             ({} -> {}) — an implementation that enqueued the dirty mark \
             before running the user closure would pass arm B's value check \
             and fail here",
            runs_before,
            t_runs.get()
        );

        // Liveness: the runtime is undamaged by two caught unwinds.
        t.set(5);
        SignalRuntime::flush();
        assert_eq!((t.peek(), t_runs.get()), (5, runs_before + 1));

        // ---- Arm D — the trace event escapes the unwind, by design ----
        let u = Signal::new(1_i32);
        let key = u.id().as_u64();
        let events = with_signal_set_recorder(|| {
            let panicked = expect_panic({
                let u = u.clone();
                move || {
                    u.update(|v| {
                        *v = 42;
                        panic!("adv: update closure panics under a trace subscriber");
                    });
                }
            });
            assert!(panicked, "arm D: the panic must propagate out of `update`");
        });
        assert_eq!(
            u.peek(),
            1,
            "arm D: the cell is untouched (same shape as arm B)"
        );
        assert_eq!(
            events.iter().filter(|k| **k == key).count(),
            1,
            "arm D: `signal::set` is emitted BEFORE the user closure runs \
             (§15.3 chronology), so the panicking `update` leaves exactly one \
             event in the stream for this cell with no value change behind it. \
             signal.rs's \"Panic safety\" block documents this escape; recorded \
             keys were {events:?}, this cell is {key}"
        );
    });
}

// #########################################################################
// GREEN — attacks that FAILED. Kept as regression pins.
// #########################################################################

// =========================================================================
// G1 — a panic in the UNTRACKED initial run leaks nothing (scopes F-A).
// =========================================================================
//
// Companion to R1: `derived()`'s first `f()` (step 2) runs BEFORE the
// cell is allocated, so a panic there is clean. This scoped the F-A defect
// window to exactly "cell allocation → owner mint" —
// `derived.rs::derived_core` :214 (`allocate_signal_cell`) through :305
// (`read_signal_from_raw`). Card A moved the mint to the TOP of that window,
// so what remains inside it is an `Rc::new`, a slotmap insert and a
// `Vec::push`: no user code, nothing to panic.
#[test]
fn g1_panic_in_the_untracked_initial_run_leaks_nothing() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(1_i32);

        let panicked = expect_panic(|| {
            let src = src.clone();
            let _d = derived(move || {
                let _v = src.get();
                panic!("adv: derived body panics on the very first (untracked) run");
                #[allow(unreachable_code)]
                {
                    _v * 2
                }
            });
        });
        assert!(panicked);
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "nothing was allocated yet — the window opens only at the step-2 \
             cell allocation"
        );
        drop(src);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// G2 — a derived closure that co-owns its OWN output handle is an immortal
//      cycle, buildable with NO escape hatch. (Attack SUCCEEDS as a leak;
//      pinned here as the observed behavior + a falsification of C2's scope.)
// =========================================================================
//
// C2 names `new_shared_payload` as the one spelling that can build a cycle. That
// is true of PAYLOADS, but a computation CLOSURE is an owner too, and
// `derived`/`effect` take `impl Fn() + 'static` with NO `Send` bound. So a plain
// `Rc<RefCell<..>>` captured by the closure, holding the derived's own handle,
// closes the loop:
//
//     comp closure ──owns──> Rc ──owns──> ReadSignal handle ──owns──> output cell
//            ^                                                            │
//            └──────────── (comp is the cell's producer) ─────────────────┘
//
// The token's strong count never reaches zero, so the graveyard never sees it,
// so the D3 producer back-link never fires, and the comp lives in the
// never-disposed default scope. Nothing user-reachable points at any of it.
//
// This is a genuine `Rc`-cycle, i.e. the same class every `Rc` graph can build —
// out of scope for the crate to PREVENT (a bound that forbade it would forbid
// capturing shared state in a reactive body at all), but not out of scope to
// state honestly.
//
// DOCTRINE CORRECTED (card F). C2 is now scoped to PAYLOAD-carried cycles
// everywhere it is stated, and this closure-carried shape is enumerated
// alongside it as the second, unguarded owner:
//   * `Signal`'s rustdoc — new "Reference cycles — the two shapes, and why
//     neither is prevented" section (signal.rs), which this test is named in;
//   * `Signal::new_shared_payload`'s rustdoc — a "Scope of the claim (do not
//     read it wider)" block;
//   * `derived`'s rustdoc — the discipline stated where the closure is written
//     ("the closure must not co-own the handle"; use a `WeakReadSignal`);
//   * ARCH §4.7 — "Reference cycles — the two shapes, and the limits of the
//     escape hatch", replacing the single-shape "escape hatch and the residual
//     leak class" paragraph, plus the §4.2 API-comment scoping.
// So this test now pins BOTH halves of a live contract: the observed leak, and
// the honesty of the doctrine that describes it. It stays GREEN by asserting
// the leak — if a future change ever DID prevent the closure cycle, this test
// goes RED and the four doc sites above are what must move with it.
#[test]
fn g2_derived_closure_owning_its_own_handle_is_an_immortal_cycle() {
    on_main(|| {
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let holder: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));

        let d = {
            let src = src.clone();
            let runs = Rc::clone(&runs);
            let holder_in_closure = Rc::clone(&holder);
            derived(move || {
                let _self_ref = holder_in_closure.borrow().is_some();
                runs.set(runs.get() + 1);
                src.get() * 2
            })
        };
        SignalRuntime::flush();
        assert_eq!(d.peek(), 2);

        // Close the loop, then drop EVERYTHING the user can reach.
        *holder.borrow_mut() = Some(d.clone());
        drop(d);
        drop(holder);

        assert_eq!(
            settled(),
            (sig0 + 2, comp0 + 1),
            "OBSERVED: src + an unreachable-but-immortal derived output cell and \
             its immortal computation. No `new_shared_payload`, no `mem::forget`, \
             no `persist` — just an `Rc` the closure captured. C2's \
             'one greppable spelling' claim does not cover closure capture."
        );

        let before = runs.get();
        src.set(9);
        SignalRuntime::flush();
        assert!(
            runs.get() > before,
            "and the immortal derived is still recomputing (runs {before} -> {})",
            runs.get()
        );

        drop(src);
        assert_eq!(
            settled(),
            (sig0 + 2, comp0 + 1),
            "unreclaimable: no handle exists to drop, no scope will sweep it"
        );
    });
}

// =========================================================================
// G3 — an in-flight grave's `producer` back-link retires EXACTLY its own
//      computation, and nothing a live neighbour registered meanwhile.
//      (Attack failed.)
// =========================================================================
//
// ORIGINAL SHAPE (wave 1): a producer-key ABA. It manufactured the alias out of
// the F-B tear — dropping the scope freed the derived's COMP slot while the
// handle kept the output cell (and therefore the future `Grave`'s `producer`
// back-link) alive, so a newly-registered effect could land in that freed slot
// and be hit by the stale key. Card B's fix RETIRES THAT PRECONDITION: the sweep
// no longer touches a `Derived` whose output cell is live, so a derived's
// producer slot cannot be freed while any handle can still queue a grave for it.
// The ABA window is closed structurally, not defended against.
//
// REWRITTEN TO PIN THE NEW CONTRACT AT FULL STRENGTH, in two arms:
//
//   Arm 1 — the closure itself: scope teardown leaves the producer slot
//   OCCUPIED. This is the load-bearing half; if it ever regresses, the wave-1
//   ABA becomes reachable again (and `r5`/`r6` go silently wrong).
//
//   Arm 2 — the surviving reachable route: bury the derived and register a NEW
//   computation while the grave is still IN FLIGHT (queued, not yet drained),
//   then drain. The drain must dispose exactly the derived's own pair and leave
//   the neighbour registered and firing.
#[test]
fn g3_recycled_computation_slot_is_not_mistaken_for_a_buried_producer() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(1_i32);

        // Derived in a scope; drop the scope while holding the handle.
        let d = {
            let scope = SignalScope::new();
            let src = src.clone();
            scope.run(|| derived(move || src.get() * 2))
        };
        // ARM 1 — the ABA precondition is unreachable: the sweep did NOT free
        // the producer slot, because the handle still owns the whole unit.
        assert_eq!(
            settled(),
            (sig0 + 2, comp0 + 1),
            "scope teardown must NOT free a live derived's COMP slot — that \
             freed slot was exactly what made the wave-1 producer-key ABA \
             reachable (and is the F-B tear `r5` pins)"
        );

        // ARM 2 — bury the derived WITHOUT draining, so its grave (carrying the
        // `producer` back-link) is in flight, then register a new computation.
        let hits = Rc::new(Cell::new(0_u32));
        drop(d);
        let keep = {
            let src = src.clone();
            let hits = Rc::clone(&hits);
            guarded_effect(move || {
                hits.set(hits.get() + 1);
                let _ = src.get();
            })
        };
        let comps_with_grave_in_flight = SignalRuntime::computation_count();
        assert_eq!(
            comps_with_grave_in_flight,
            comp0 + 2,
            "the buried derived's recompute is still registered until the drain \
             — the grave is genuinely in flight over a live neighbour"
        );

        SignalRuntime::drain_graveyard();

        let before = hits.get();
        src.set(7);
        SignalRuntime::flush();
        assert!(
            hits.get() > before,
            "the effect registered while the grave was in flight still fires"
        );
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0 + 1,
            "the drain disposed EXACTLY the buried derived's own recompute — \
             the neighbour is untouched, no collateral dispose"
        );
        drop(keep);
        drop(src);
    });
}

// =========================================================================
// G4 — public `drain_graveyard()` re-entered from inside a computation body,
//      burying the very derived mid-recompute. (Attack failed.)
// =========================================================================
#[test]
fn g4_self_burial_via_public_drain_from_inside_the_running_recompute() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(1_i32);
        let runs = Rc::new(Cell::new(0_u32));

        let d = {
            let src = src.clone();
            let runs = Rc::clone(&runs);
            derived(move || {
                runs.set(runs.get() + 1);
                let v = src.get();
                // Re-enter the reclaim path from INSIDE the recompute: on the
                // flush below this disposes this very computation AND its output
                // cell while the closure is still on the stack.
                SignalRuntime::drain_graveyard();
                v * 2
            })
        };
        SignalRuntime::flush();

        // Dirty the derived, THEN drop its last handle without draining, so the
        // grave is queued while the computation is still dirty and scheduled.
        src.set(2);
        drop(d);
        SignalRuntime::flush();

        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "self-burial mid-recompute retires both halves and leaks nothing"
        );
        let before = runs.get();
        src.set(3);
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            before,
            "the buried computation must not run again"
        );
        drop(src);
    });
}

// =========================================================================
// G5 — a panicking payload `Drop` must not strand the batch, double-drop a
//      sibling, or wedge future flushes. (Attack failed — `BatchGuard` holds.)
// =========================================================================
#[test]
fn g5_panicking_payload_drop_retries_clean_and_does_not_wedge_flushes() {
    on_main(|| {
        let (sig0, comp0) = settled();

        struct Bomb(&'static str);
        impl Drop for Bomb {
            fn drop(&mut self) {
                panic!("adv: payload Drop panics — {}", self.0);
            }
        }
        struct Quiet(Rc<Cell<u32>>);
        impl Drop for Quiet {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }

        let quiet_drops = Rc::new(Cell::new(0_u32));

        // Two bombs bracketing a benign payload, so the re-queued tail is real.
        let a = Signal::new_shared_payload(Bomb("first"));
        let b = Signal::new_shared_payload(Quiet(Rc::clone(&quiet_drops)));
        let c = Signal::new_shared_payload(Bomb("second"));
        drop(a);
        drop(b);
        drop(c);

        // Each panicking payload aborts one drain; the guard re-queues the tail.
        let mut drains = 0;
        while drains < 8 && SignalRuntime::signal_count() > sig0 {
            let _ = expect_panic(SignalRuntime::drain_graveyard);
            drains += 1;
        }

        assert_eq!(
            quiet_drops.get(),
            1,
            "the benign payload behind the first bomb was dropped exactly once \
             — not stranded, not double-dropped"
        );
        assert_eq!(
            settled(),
            (sig0, comp0),
            "every cell retires despite the panicking Drops"
        );
        // No wedge: an ordinary flush is clean afterwards.
        let s = Signal::new(1_i32);
        s.set(2);
        SignalRuntime::flush();
        assert_eq!(s.peek(), 2);
    });
}

// =========================================================================
// G6 — nested `flush()` re-entered from a payload `Drop` inside the drain.
//      (Attack failed.)
// =========================================================================
#[test]
fn g6_nested_flush_from_a_payload_drop_inside_the_drain() {
    on_main(|| {
        let (sig0, comp0) = settled();

        struct Reentrant {
            inner: RefCell<Option<Signal<i32>>>,
            fired: Rc<Cell<u32>>,
        }
        impl Drop for Reentrant {
            fn drop(&mut self) {
                self.fired.set(self.fired.get() + 1);
                // Release a nested cell AND pump a whole flush (which itself
                // ends in a drain) from inside the OUTER drain.
                let inner = self.inner.borrow_mut().take();
                drop(inner);
                SignalRuntime::flush();
            }
        }

        let fired = Rc::new(Cell::new(0_u32));
        let inner = Signal::new(41_i32);
        let outer = Signal::new_shared_payload(Reentrant {
            inner: RefCell::new(Some(inner)),
            fired: Rc::clone(&fired),
        });

        drop(outer);
        SignalRuntime::drain_graveyard();

        assert_eq!(fired.get(), 1, "the re-entrant payload Drop ran once");
        assert_eq!(
            settled(),
            (sig0, comp0),
            "outer + inner cells both retire across the nested flush"
        );
    });
}

// =========================================================================
// G7 — churn soak: mint and orphan cells + computations from INSIDE a
//      computation body across many rounds. (Attack failed — stays flat.)
// =========================================================================
#[test]
fn g7_handle_churn_from_inside_a_computation_body_stays_flat() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let tick = Signal::new(0_i32);

        let churn = {
            let tick = tick.clone();
            guarded_effect(move || {
                let n = tick.get();
                // Mint a small graph inside the effect body and orphan all of it
                // before returning — every handle drop lands on the graveyard
                // from inside a live flush.
                for i in 0..8_i32 {
                    let local = Signal::new(n + i);
                    let d = {
                        let local = local.clone();
                        derived(move || local.get() * 3)
                    };
                    // A dep edge from the surviving churn effect onto the unit dropped
                    // two lines below is exactly the residue this soak counts as flat.
                    // PEEK-IN-SCOPE-OK: no subscription to a throwaway derived orphaned on the next line.
                    let _ = d.peek();
                    drop(d);
                    drop(local);
                }
            })
        };

        for n in 1..=40_i32 {
            tick.set(n);
            SignalRuntime::flush();
        }

        let (sig_now, comp_now) = settled();
        assert_eq!(
            (sig_now, comp_now),
            (sig0 + 1, comp0 + 1),
            "only `tick` and the churn effect should remain; observed \
             ({sig_now}, {comp_now})"
        );

        drop(churn);
        drop(tick);
        assert_eq!(
            settled(),
            (sig0, comp0),
            "full teardown returns to baseline"
        );
    });
}
