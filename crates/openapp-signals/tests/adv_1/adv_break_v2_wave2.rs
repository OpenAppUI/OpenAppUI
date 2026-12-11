//! ADVERSARIAL BREAK-IT suite, WAVE 2 (branch `sv2-adversarial`).
//!
//! Wave 1 (`adv_break_v2.rs`) attacked the token model's OWNERSHIP claims and
//! found two regressions. Wave 2 moves to the surfaces wave 1 left alone:
//!
//!   * the **cycle cap** — the crate's only protection against a runaway
//!     reactive cycle (`FLUSH_ITER_CAP`, graph.rs:237);
//!   * the **write path on a `derived` output** — `derived()` handed back a
//!     plain `Signal<T>`, so every mutator was in scope on it (finding N2,
//!     since FIXED at the type level: `derived` returns `ReadSignal<T>`; that
//!     witness is re-baselined in place — see its banner);
//!   * the **leak sentinel** (the D5 fix) — what it can and cannot see;
//!   * **scope resolution during a flush** — which scope a computation created
//!     inside another computation's body actually lands in;
//!   * the **drain under slot reuse** and **deep cascades**;
//!   * the process-global **pending-paint owner** set.
//!
//! Same counting discipline as wave 1: deltas against a per-test `settled()`
//! baseline, both cell and computation counts pinned.

// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). This file's
// witnesses that read a `#[cfg(debug_assertions)]` diagnostic are gated to the
// debug profile (each with its reason at the site), and they take their
// helpers, fixture types and imports with them. Those are dead in RELEASE and
// only in RELEASE — the allow is cfg'd so the debug build, where the tests
// actually run, still reports an unused helper as the mistake it would be.
#![cfg_attr(not(debug_assertions), allow(dead_code, unused_imports))]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::leak_sentinel::{self, MintKind};
use openapp_signals::{derived, guarded_effect, EffectHandle, Signal, SignalRuntime, SignalScope};

/// Mirror of the crate-private `graph::FLUSH_ITER_CAP` (graph.rs:237). If the
/// production constant moves, the `n1` witness below needs the same edit.
const FLUSH_ITER_CAP: u32 = 8;

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

fn expect_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

// =========================================================================
// N1 — the cycle cap is DEFEATED by a nested `flush()`.
// =========================================================================
//
// `flush_graph`'s step (1) resets EVERY computation's `iter_count` to 0 at entry
// (graph.rs:899-905), and `flush()` is documented-reentrant (the house pins it:
// `spec_flush-cycles_nested_flush_from_effect_is_safe`). So a cyclic
// computation that calls `flush()` from its own body resets the very meter that
// is supposed to stop it — `iter_count` never climbs past 1, the
// `> FLUSH_ITER_CAP` trip at graph.rs:1052/1102 never fires, and the cycle report
// (the debug panic / release `log::error!`) never happens.
//
// Without the artificial `BOUND` guard in the body below, this is unbounded
// recursion — a hang or a stack-overflow abort — where the documented behavior
// is "cycle detected … exceeded iteration cap 8". The guard exists only so this
// test terminates and can MEASURE the defeat.
//
// **FIXED (card C).** The reset is now OUTERMOST-ONLY — `flush_graph` takes the
// reset branch under `if outermost` (graph.rs:899-905), so a nested flush
// inherits the enclosing flush's meter instead of zeroing it and the cap trips
// as documented. The dossier above describes the PRE-fix mechanism; the witness
// is unchanged and is now the regression pin. Doctrine: ARCH §4.3, "The meter
// spans reentrant flushes".
#[test]
fn n1_cycle_cap_must_not_be_defeated_by_a_nested_flush() {
    on_main(|| {
        let src = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));
        // Comfortably past the cap, small enough to bound the recursion.
        const BOUND: u32 = 40;

        let panicked = expect_panic({
            let src = src.clone();
            let runs = Rc::clone(&runs);
            move || {
                // Handle dropped at closure end ⇒ the effect is disposed, so
                // this test leaves no zombie behind for its siblings.
                let _h = guarded_effect(move || {
                    let n = src.get();
                    runs.set(runs.get() + 1);
                    if runs.get() < BOUND {
                        // (a) re-dirty our own dep — this IS the cycle.
                        src.set(n + 1);
                        // (b) re-enter the flush, resetting every iter_count.
                        SignalRuntime::flush();
                    }
                });
            }
        });

        assert!(
            panicked || runs.get() <= FLUSH_ITER_CAP + 2,
            "the cycle cap must still classify this runaway cycle: the body \
             re-dirtied its own dep {} times with NO cycle report (panicked={}). \
             `flush_graph` step (1) (graph.rs:899-905) zeroes every `iter_count` \
             on entry, and the body's own nested `flush()` therefore resets the \
             meter before it can ever reach FLUSH_ITER_CAP={}. Drop the \
             artificial bound in this body and the same shape is an unbounded \
             recursion instead of a reported cycle. Fix: carry the re-run meter \
             across nested flushes (e.g. only reset at the OUTERMOST flush, or \
             make reentrant flush a no-op).",
            runs.get(),
            panicked,
            FLUSH_ITER_CAP
        );
    });
}

// =========================================================================
// N2 — a `derived` output must not accept and retain a direct write.
//      [RE-BASELINED 2026-07-27 — the finding was fixed at the TYPE level]
// =========================================================================
//
// ORIGINAL FINDING (as first written here). `derived()` returned a plain
// `Signal<T>` — the crate shipped no read-only handle — so `set` / `update`
// were in scope on a cell only the recompute may write:
//
//     let d = derived(move || src.get() * 2);
//     d.set(999);                // compiled
//     SignalRuntime::flush();    // …and STUCK
//
// The write was NOT transient: the recompute only runs when a DEP is dirty, so
// the injected value survived every flush until the source happened to change,
// and downstream subscribers observed and propagated it as if it had been
// derived. No panic, no diagnostic, no self-healing.
//
// BLESSED FIX (owner-decided, TYPE-LEVEL). `derived` returns `ReadSignal<T>`:
// the same owning token, the same subscription behavior, `get`/`peek`/`id`/
// `downgrade`/`clone` — and NO write surface. `d.set(999)` is now a COMPILE
// error, so the runtime attack this witness was built around is unwritable.
// `Signal::read_only()` gives a source the same read-only view, so the write
// privilege stays with whoever owns the writable handle.
//
// HOW THE RE-BASELINED PIN WORKS, AND WHY IT IS BAND-AID-IMMUNE. The contract
// is now two-sided and both sides are pinned:
//
//   (a) COMPILE-TIME shape — pinned by SOURCE PRESENCE (the house AP#15 idiom;
//       this workspace does not use trybuild) in
//       `tests/spec_spec-surface_derived_returns_read_signal_no_memo.rs`
//       ::read_only_handle_has_no_write_route, which asserts every route back
//       to a writable handle is absent: `derived`/`derived_with_eq` return
//       `ReadSignal<T>`; `read_signal.rs` defines no `set`/`update`/
//       `set_write`; the ONLY `-> Signal<` in it is the private `as_signal`
//       helper; there is no `From<ReadSignal<T>> for Signal<T>`; and
//       `WeakReadSignal::upgrade` yields a `ReadSignal`, not a `Signal`.
//       A band-aid that repairs the *behavior* while leaving a writable handle
//       reachable cannot pass that test.
//   (b) RUNTIME invariant — pinned HERE, and it is the finding's real
//       observable, stated positively: a derived's value is ALWAYS the value
//       its closure computes from its deps, and every value a downstream
//       subscriber ever sees comes from that pure sequence. The body below
//       drives the source through a value sequence — including a repeat and a
//       return to an earlier value, so a stale/frozen cell cannot pass by
//       coincidence — and compares BOTH the derived's own readings and the
//       whole downstream observation log against the independently computed
//       pure reference. Anything that ever injected a foreign value into that
//       cell (a re-introduced mutator, a raw-key write path, a
//       `write_derived_memoized` misroute) shows up as a value that is not
//       `2 * src`.
#[test]
fn n2_derived_output_must_not_accept_and_retain_a_direct_write() {
    on_main(|| {
        let src = Signal::new(1_i32);
        let d = {
            let src = src.clone();
            derived(move || src.get() * 2)
        };
        let observed = Rc::new(RefCell::new(Vec::<i32>::new()));
        let _watch = {
            let d = d.clone();
            let observed = Rc::clone(&observed);
            guarded_effect(move || observed.borrow_mut().push(d.get()))
        };
        SignalRuntime::flush();
        assert_eq!(d.peek(), 2, "honest derived value");

        // The API abuse this witness was born for — `d.set(999)` — is now a
        // compile error and cannot be written. What remains observable at
        // runtime is the invariant it violated: RE-CONVERGENCE.
        //
        // A repeat (3, 3) and a return to an earlier value (2 again) are in the
        // sequence deliberately: a frozen cell that happened to hold the right
        // number once cannot ride the whole sequence out.
        let sequence = [7_i32, 3, 3, 2, -5, 0, 2];
        let mut readings: Vec<i32> = vec![d.peek()];
        for v in sequence {
            src.set(v);
            SignalRuntime::flush();
            // Idle flushes: no dep is dirty, so nothing may move the value.
            for _ in 0..3 {
                SignalRuntime::flush();
            }
            readings.push(d.peek());
        }

        let expected: Vec<i32> = std::iter::once(1).chain(sequence).map(|v| v * 2).collect();
        assert_eq!(
            readings, expected,
            "N2: a `derived` is a pure function of its deps — its cell must \
             carry exactly `2 * src` at every settled point, and idle flushes \
             must not move it. Observed {readings:?} against the pure \
             reference {expected:?}."
        );

        let log = observed.borrow().clone();
        assert!(
            log.iter().all(|v| v % 2 == 0 && expected.contains(v)),
            "N2: every value the downstream subscriber ever observed must come \
             from the derived's own pure sequence. A foreign value reaching the \
             output cell (a re-introduced mutator, a raw-key write path) would \
             propagate downstream as if it had been derived — that was the \
             finding. Observed log {log:?} against the pure sequence \
             {expected:?}."
        );
        assert!(
            log.len() >= 2,
            "sanity: the subscriber must actually have re-fired (log {log:?})"
        );
    });
}

// =========================================================================
// N3 — the leak sentinel is BLIND to `derived` output cells.
// =========================================================================
//
// `Signal::new` / `new_shared_payload` call `record_signal_mint`
// (signal.rs:457, :493), but `derived()` allocates its output through
// `allocate_signal_cell` (signal.rs:1437), which calls NOTHING — and
// `note_signal_reclaimed`'s own rustdoc confirms it: "No-op for a `key` this
// sentinel never recorded (a scoped mint, **a `derived` output cell**, …)".
//
// So the by-site leak diagnostic — the thing that names the guilty source line
// in the DevTools signals pane — cannot see a leaked derived cell at all. Every
// wave-1 finding that strands a derived output (r1/r2/r4's panic leak, g2's
// closure cycle) is invisible to it. `signal_count()` moves; the site table
// does not, so the leak is real but unattributable.
//
// **FIXED (card A).** `allocate_signal_cell` now records the mint itself
// (signal.rs:1452-1456, after the graph borrow releases), attributed via
// `#[track_caller]` to the user's `derived(..)` call site rather than the
// crate's internals, and `SignalToken::drop` decrements it through the same
// key — so a derived output is LIVE-counted exactly like a `Signal::new` cell.
// The dossier above describes the PRE-fix mechanism; the witness is unchanged
// and is now the regression pin. Doctrine: ARCH §4.7, leak-sentinel bullet.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). DEBUG-ONLY BY
// DESIGN: every observable below is a `leak_sentinel` row, and the sentinel is
// `#[cfg(debug_assertions)]` end to end — in a release build `site_table()` is
// a documented inert stub returning an empty `Vec` and the `record_*` hooks do
// not exist at all (`leak_sentinel.rs`, "Zero release cost — the
// `debug_assertions` gate"). Un-gated, this test asserted a debug diagnostic
// against a build that deliberately does not carry it. The RELEASE side of the
// same contract — the table is empty, and nothing warns — is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[cfg(debug_assertions)]
#[test]
fn n3_leak_sentinel_must_account_for_derived_output_cells() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        let live_default_scope_cells = || -> usize {
            leak_sentinel::site_table()
                .iter()
                .filter(|r| matches!(r.kind, MintKind::Signal))
                .map(|r| r.live_count)
                .sum()
        };

        let (sig0, _) = settled();
        assert_eq!(live_default_scope_cells(), 0, "sentinel starts clean");

        // One plain default-scope signal — the sentinel DOES see this.
        let src = Signal::new(1_i32);
        assert_eq!(
            live_default_scope_cells(),
            1,
            "`Signal::new` is recorded, so the sentinel is working"
        );

        // Now 10 default-scope deriveds. Each allocates a real, live cell.
        let mut kept = Vec::new();
        for i in 0..10_i32 {
            let src = src.clone();
            kept.push(derived(move || src.get() + i));
        }
        let cells_now = SignalRuntime::signal_count();
        assert_eq!(
            cells_now,
            sig0 + 11,
            "11 real cells exist (src + 10 derived outputs)"
        );

        assert_eq!(
            live_default_scope_cells(),
            11,
            "N3: the graph holds 11 default-scope cells but the leak sentinel \
             accounts for only {}. `derived()`'s output cell never calls \
             `record_signal_mint` (it goes through `allocate_signal_cell`, \
             signal.rs:1437), so the by-site diagnostic that is supposed to \
             attribute leak-by-losing-track is structurally blind to every \
             leaked derived — including wave 1's r1/r2/r4 and g2.",
            live_default_scope_cells()
        );
        drop(kept);
        drop(src);
    });
}

// =========================================================================
// N4 — scope resolution differs between a REGISTRATION run and a FLUSH run.
// =========================================================================
//
// `effect()` / `derived()` / `Signal::new()` resolve their owning scope through
// `current_or_default_scope_key()`, which reads the graph's `scope_stack`. That
// stack is pushed only by `SignalScope::run`. A computation's REGISTRATION run
// happens inside the caller's `scope.run(..)`, so a nested registration sees
// that scope. Its later FLUSH-DRIVEN runs happen from `flush_graph`, where the
// stack is EMPTY — so the identical line of code homes the nested computation in
// the never-disposed DEFAULT scope instead.
//
// Same source line, two different owners, decided by which run executed it. The
// flush-run copy escapes its logical owner's teardown permanently — the BUG #06
// leak class the `effect` rustdoc warns about, reached implicitly rather than by
// choosing `root_effect`.
//
// **FIXED (card B).** The owning scope is pinned ON the computation cell at
// registration (`ComputationCell::scope`, graph.rs:149-179) and `run_computation`
// pushes it onto the scope stack for the duration of EVERY run
// (graph.rs:1185) — so ownership is a property of the source site, not of which
// run happened to execute it. An explicit `SignalScope::run` entered inside the
// body still takes precedence. The dossier above describes the PRE-fix
// mechanism; the witness is unchanged and is now the regression pin. Doctrine:
// ARCH §4.3, Lifetimes (the inherited-registration-scope bullet) + the
// `current_scope()` boundary paragraph.
#[test]
fn n4_nested_registration_must_not_change_owning_scope_between_runs() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(0_i32);
        // Hold the nested handles so THEY never dispose their effects — the only
        // thing that may retire one is a scope sweep, which is what we measure.
        let nested: Rc<RefCell<Vec<EffectHandle>>> = Rc::new(RefCell::new(Vec::new()));

        {
            let scope = SignalScope::new();
            let outer = {
                let src = src.clone();
                let nested = Rc::clone(&nested);
                scope.run(|| {
                    guarded_effect(move || {
                        let _ = src.get();
                        // Registered from the registration run the first time,
                        // from inside `flush_graph` every time after.
                        nested.borrow_mut().push(guarded_effect(|| {}));
                    })
                })
            };

            // Drive exactly one flush-run of the outer effect.
            src.set(1);
            SignalRuntime::flush();
            assert_eq!(
                nested.borrow().len(),
                2,
                "one registration run + one flush run"
            );

            drop(outer);
        } // scope dropped ⇒ sweeps every computation it owns

        // outer is gone. If both nested effects had inherited `scope`, both are
        // swept and only `src` remains.
        let (sig_now, comp_now) = settled();
        assert_eq!(
            (sig_now, comp_now),
            (sig0 + 1, comp0),
            "N4: after the owning scope was torn down, {} nested computation(s) \
             survive. The nested `effect()` created during the REGISTRATION run \
             inherited the active scope and was swept; the one created during a \
             FLUSH run silently landed in the never-disposed default scope \
             (`scope_stack` is empty inside `flush_graph`) and escaped teardown. \
             Fix: a computation created inside another computation's body should \
             inherit that computation's owning scope.",
            comp_now - comp0
        );

        drop(nested);
        drop(src);
    });
}

// =========================================================================
// N5 — process-global pending-paint owners are cleared by ANY window's flush.
// =========================================================================
//
// **Original finding.** `SignalRuntime::flush` cleared `PENDING_PAINT_OWNERS`
// and the broadcast bit wholesale, and `flush_graph` cleared the global
// `pending_paint`. Under multi-window every per-window runtime flushes, so the
// FIRST window's flush dropped the owed-paint attribution for EVERY other
// window. The in-source comment conceded this was safe "ONLY because" winit
// completes all `window_needs_redraw` queries for a wake before any
// `RedrawRequested` → draw → flush — a cross-module temporal invariant with no
// enforcement at this layer.
//
// **Blessed fix (per-owner clearing).** A flush now names the window it is
// serving: `SignalRuntime::flush_for(owner)` is the per-window frame drain
// (`openapp_widget::Runtime::flush_signals` calls it with its own window id)
// and discharges ONLY that owner's attribution. The window-agnostic
// `SignalRuntime::flush()` — which names no window, and which single-window
// hosts / tests use — keeps the wholesale clear; that arm stays pinned by
// `seam_pending_paint_owner_lockstep.rs`.
//
// This witness is rewritten against the post-fix API and pins the finding at
// FULL strength, in four arms that a band-aid cannot satisfy together:
//
//   1. window B's flush must NOT discharge window A's owed paint;
//   2. and must not skew the global gate the other way either — a surviving
//      mark keeps `has_pending()` true, so the wake that fans A out still
//      gets scheduled (otherwise the frame is merely deferred instead of
//      lost, which is not a fix);
//   3. window A's OWN flush MUST discharge it, and leave the graph quiescent
//      (this is what forbids the trivial band-aid "never clear anything");
//   4. B's flush must not invent a paint for B, and the teardown scrub must
//      drop a destroyed window's mark (the pre-condition that keeps arm 3's
//      "only the owner clears it" rule from stranding an entry forever).
#[test]
fn n5_one_windows_flush_discards_another_windows_owed_paint() {
    on_main(|| {
        const WINDOW_A: u64 = 0xA;
        const WINDOW_B: u64 = 0xB;

        // Quiesce whatever the sibling tests left on this worker thread.
        SignalRuntime::flush();

        SignalRuntime::mark_pending_paint_for(WINDOW_A);
        assert!(
            SignalRuntime::owner_has_pending_paint(WINDOW_A),
            "window A owes a paint"
        );

        // (1) Window B's runtime ticks first and flushes ITS frame.
        SignalRuntime::flush_for(WINDOW_B);

        assert!(
            SignalRuntime::owner_has_pending_paint(WINDOW_A),
            "N5: window A's owed paint was discarded by window B's flush — the \
             attribution set is process-global and was cleared wholesale, as \
             was `Graph::pending_paint`, so nothing was left to make A draw. \
             Correctness rested entirely on an unenforced winit ordering \
             assumption; `flush_for(owner)` must clear ONLY the attribution it \
             is actually serving."
        );

        // (2) …and the global NextWake gate must still report the outstanding
        // work, or the surviving attribution is never fanned out.
        assert!(
            SignalRuntime::has_pending(),
            "N5: window A's mark survived B's flush but `has_pending()` is \
             false — the loop parks at `Idle` while A still owes a frame, so \
             the paint is deferred to the next unrelated wake instead of \
             scheduled. `flush_for` must re-raise the global `pending_paint` \
             flag whenever a mark owed to another window survives."
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(WINDOW_B),
            "N5: B's own flush must not leave B owing a paint — the surviving \
             mark belongs to A alone, not to every window"
        );

        // (3) Window A's OWN flush discharges it — and only then does the
        // graph go quiescent. Without this arm the fix could be band-aided by
        // never clearing the set at all.
        SignalRuntime::flush_for(WINDOW_A);
        assert!(
            !SignalRuntime::owner_has_pending_paint(WINDOW_A),
            "N5: the OWNING window's own flush MUST discharge its owed paint — \
             otherwise the mark is immortal and A is redrawn on every wake \
             forever"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "N5 (no busy-spin): once the last attributed mark is discharged, \
             the global `pending_paint` flag must be down too — \
             `pending_paint == true` over an empty owner set keeps NextWake \
             scheduling `Soon` while no window reports owing a paint"
        );

        // (4) A window destroyed before it ever draws must not strand its
        // mark: the host scrubs it at teardown.
        SignalRuntime::mark_pending_paint_for(WINDOW_A);
        assert!(SignalRuntime::owner_has_pending_paint(WINDOW_A));
        SignalRuntime::forget_owner(WINDOW_A);
        assert!(
            !SignalRuntime::owner_has_pending_paint(WINDOW_A),
            "N5: `forget_owner` must drop a destroyed window's \
             owed paint — with per-owner clearing only that window's own flush \
             would otherwise discharge it, and a dead window never flushes"
        );
        SignalRuntime::flush();
    });
}

// #########################################################################
// GREEN — wave-2 attacks that FAILED. Kept as regression pins.
// #########################################################################

// =========================================================================
// G8 — a deep payload-owns-next-handle chain must reclaim iteratively, not
//      recursively. (Attack failed — the TLS-push token `Drop` is the reason.)
// =========================================================================
//
// A 20 000-link chain where every cell's payload owns the handle to the next.
// If `SignalToken::drop` reclaimed EAGERLY this would recurse 20 000 frames deep
// through `dispose_signal_cell`; because the drop is a bare TLS push and the
// drain re-takes a fresh batch each round, the cascade flattens into a loop.
#[test]
fn g8_deep_payload_handle_chain_reclaims_iteratively_without_stack_overflow() {
    on_main(|| {
        let (sig0, comp0) = settled();
        const LINKS: usize = 20_000;

        // `Signal<Chain>` inside `Chain` is fine: the handle is a pointer +
        // key, so `Chain`'s size does not depend on itself. The field is never
        // READ by design — owning the next handle (and releasing it on drop) is
        // its entire job, which is what builds the cascade.
        #[allow(dead_code)]
        struct Chain(Option<Signal<Chain>>);

        let mut head = Signal::new_shared_payload(Chain(None));
        for _ in 0..LINKS {
            head = Signal::new_shared_payload(Chain(Some(head)));
        }
        assert_eq!(
            SignalRuntime::signal_count(),
            sig0 + LINKS + 1,
            "the whole chain is resident"
        );

        drop(head);
        SignalRuntime::drain_graveyard();

        assert_eq!(
            settled(),
            (sig0, comp0),
            "every link retired — the cascade is iterative via the graveyard"
        );
    });
}

// =========================================================================
// G9 — slot reuse DURING a re-queued drain batch must not destroy the new
//      occupant. (Attack failed — slotmap key versioning holds.)
// =========================================================================
//
// The nastiest ABA the drain can face: a payload `Drop` (a) mints a fresh signal,
// which may take the slot of a cell removed EARLIER in this same batch, and then
// (b) panics, so `BatchGuard` re-queues the tail — including the already-removed
// key whose slot the newcomer now occupies. A version-blind `remove` would
// silently delete the newcomer.
#[test]
fn g9_slot_reuse_inside_a_requeued_drain_batch_spares_the_new_occupant() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let survivors: Rc<RefCell<Vec<Signal<i32>>>> = Rc::new(RefCell::new(Vec::new()));

        struct MintingBomb(#[allow(dead_code)] Rc<RefCell<Vec<Signal<i32>>>>);
        impl Drop for MintingBomb {
            fn drop(&mut self) {
                // (a) allocate into a slot this very batch just freed …
                for v in 0..4_i32 {
                    self.0.borrow_mut().push(Signal::new(1000 + v));
                }
                // … (b) then abort the drain so the tail is re-queued.
                panic!("adv: minting payload Drop panics mid-drain");
            }
        }

        let a = Signal::new_shared_payload(MintingBomb(Rc::clone(&survivors)));
        let b = Signal::new(7_i32);
        let c = Signal::new(8_i32);
        drop(a);
        drop(b);
        drop(c);

        let mut drains = 0;
        while drains < 8 && SignalRuntime::signal_count() > sig0 + survivors.borrow().len() {
            let _ = expect_panic(SignalRuntime::drain_graveyard);
            drains += 1;
        }

        assert_eq!(survivors.borrow().len(), 4, "the newcomers were minted");
        for (i, s) in survivors.borrow().iter().enumerate() {
            assert!(
                s.is_alive(),
                "newcomer {i} was destroyed by a re-queued grave aliasing its slot"
            );
            assert_eq!(s.peek(), 1000 + i as i32, "newcomer {i} value intact");
        }

        drop(survivors);
        assert_eq!(settled(), (sig0, comp0), "and everything retires cleanly");
    });
}

// =========================================================================
// G10 — an effect that disposes siblings scheduled EARLIER and LATER in the
//       same flush round. (Attack failed — the `get_mut => continue` guards
//       in flush_graph (2d) hold.)
// =========================================================================
#[test]
fn g10_effect_disposing_siblings_mid_round_is_safe() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(0_i32);
        let early_runs = Rc::new(Cell::new(0_u32));
        let late_runs = Rc::new(Cell::new(0_u32));
        let slots: Rc<RefCell<Vec<Option<EffectHandle>>>> = Rc::new(RefCell::new(Vec::new()));

        // Registered first ⇒ collected first in the (2d) snapshot.
        let early = {
            let src = src.clone();
            let early_runs = Rc::clone(&early_runs);
            guarded_effect(move || {
                let _ = src.get();
                early_runs.set(early_runs.get() + 1);
            })
        };
        // The saboteur: disposes BOTH siblings from inside its own run.
        let saboteur = {
            let src = src.clone();
            let slots = Rc::clone(&slots);
            guarded_effect(move || {
                let _ = src.get();
                for slot in slots.borrow_mut().iter_mut() {
                    // Dropping the handle disposes the sibling immediately —
                    // one already ran this round, one has not yet.
                    let _ = slot.take();
                }
            })
        };
        let late = {
            let src = src.clone();
            let late_runs = Rc::clone(&late_runs);
            guarded_effect(move || {
                let _ = src.get();
                late_runs.set(late_runs.get() + 1);
            })
        };

        slots.borrow_mut().push(Some(early));
        slots.borrow_mut().push(Some(late));
        let late_before = late_runs.get();

        src.set(1);
        SignalRuntime::flush();

        assert_eq!(
            late_runs.get(),
            late_before,
            "the not-yet-run sibling was disposed before its turn and skipped"
        );
        assert!(!SignalRuntime::has_pending(), "the flush still converged");

        drop(saboteur);
        drop(slots);
        drop(src);
        assert_eq!(settled(), (sig0, comp0), "no residue");
    });
}

// =========================================================================
// G11 — mixed-operation churn soak (deterministic LCG): scopes, deriveds,
//       effects, weak upgrades, direct derived writes, handle churn.
//       (Attack failed — returns to baseline.)
// =========================================================================
#[test]
fn g11_mixed_operation_churn_soak_returns_to_baseline() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let root = Signal::new(1_i32);

        // Deterministic LCG — `Math.random`-free so a failure is replayable.
        let mut state: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as u32
        };

        for round in 0..200_u32 {
            let pick = next() % 6;
            match pick {
                0 => {
                    // Scoped derived, handle dropped inside the scope.
                    let scope = SignalScope::new();
                    let root = root.clone();
                    let d = scope.run(|| derived(move || root.get() * 2));
                    let _ = d.peek();
                }
                1 => {
                    // Scoped derived whose handle OUTLIVES the scope (the F-B
                    // tear) — the cell must still retire when the handle drops.
                    let d = {
                        let scope = SignalScope::new();
                        let root = root.clone();
                        scope.run(|| derived(move || root.get() + 1))
                    };
                    let _ = d.peek();
                }
                2 => {
                    // Effect whose handle drops immediately.
                    let root = root.clone();
                    let _h = guarded_effect(move || {
                        let _ = root.get();
                    });
                }
                3 => {
                    // Weak round-trip.
                    let s = Signal::new(round as i32);
                    let w = s.downgrade();
                    assert!(w.upgrade().is_some());
                    drop(s);
                    assert!(w.upgrade().is_none(), "weak must not resurrect");
                }
                4 => {
                    // A derived output is a `ReadSignal<T>` (a write into it
                    // does not compile), so this arm exercises a derived
                    // carrying an extra co-owning read-only clone plus a weak
                    // observer; the reclaim accounting this soak measures is
                    // what the arm is here for.
                    let root = root.clone();
                    let d = derived(move || root.get() * 3);
                    let twin = d.clone();
                    let weak = d.downgrade();
                    assert!(weak.upgrade().is_some(), "owners alive");
                    let _ = twin.peek();
                }
                _ => {
                    root.set(round as i32);
                }
            }
            if round % 7 == 0 {
                SignalRuntime::flush();
            }
        }
        SignalRuntime::flush();

        let (sig_now, comp_now) = settled();
        assert_eq!(
            (sig_now, comp_now),
            (sig0 + 1, comp0),
            "only `root` should remain after 200 mixed rounds; observed \
             ({sig_now}, {comp_now})"
        );
        drop(root);
        assert_eq!(settled(), (sig0, comp0));
    });
}
