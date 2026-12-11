//! VERIFIER probe for the wave-4 "weak-refs-and-drain-windows" audit.
//!
//! This file belongs to the SKEPTICAL VERIFIER, not to the auditor. Every test
//! here asserts a fact I measured while trying to REFUTE
//! `adv_break_v2_wave4_weak_drain.rs`'s three `w*` findings, so the whole file
//! is expected to be GREEN — a failure here means my model of the runtime is
//! wrong, not that the crate is.
//!
//! Probes:
//!
//!   * `v1a` — reproduce W1's uncapped drain independently.
//!   * `v1b` — REFUTE-attempt on W1's generalisation: a payload `Drop` that
//!     mints one NON-self-renewing cell (the "analytics ping / farewell
//!     animation / scratch-cell rebuild" examples the witness message names)
//!     terminates in two rounds. The hang needs a self-RENEWING payload.
//!   * `v1c` — REFUTE-attempt on W1's CONTROL: the flush side is ALSO uncapped
//!     against the structurally identical runaway (unbounded NEW dirty work).
//!     `FLUSH_ITER_CAP` is a per-node *cycle* meter (`iter_count` is zeroed per
//!     flush, graph.rs:657, and bumped per node, graph.rs:804), not a runaway
//!     budget, so "the crate already applies a cap to this hazard class" is not
//!     accurate.
//!   * `v2a` — reproduce W2, and bound it: the retention does not GROW while
//!     parked and one `flush()` clears the lot.
//!   * `v3a` — reproduce W3.
//!   * `v3b` — REFUTE-attempt on W3's reachability: a payload `Drop` that
//!     re-enters the GRAPH the way `dispose_computation`'s rustdoc describes
//!     (dropping a `SignalScope` that owns an effect) does NOT trigger it.
//!     The half-dead recompute only runs if the payload pumps a `flush()`.
//!   * `v3c` — corroborate the finding's uncorroborated side claim (no witness
//!     backs it): a PANICKING payload `Drop` leaves the recompute alive across
//!     the whole next `flush()`.

#![forbid(unsafe_code)]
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

use openapp_signals::{derived, effect, ReadSignal, Signal, SignalRuntime, SignalScope};

// =========================================================================
// House `on_main` worker + helpers.
// =========================================================================

use openapp_test_worker::on_main;

/// (signal cells, computation cells) AFTER a graveyard drain.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f` with the panic hook muted; return its panic message if it panicked.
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
                .unwrap_or_else(|| "<non-string panic>".into()),
        ),
    }
}

// =========================================================================
// V1a — independent reproduction of W1 (uncapped drain).
// =========================================================================

thread_local! {
    static V1_BUDGET: Cell<usize> = const { Cell::new(0) };
    static V1_ROUNDS: Cell<usize> = const { Cell::new(0) };
}

struct Renewing;

impl Drop for Renewing {
    fn drop(&mut self) {
        let left = V1_BUDGET.with(Cell::get);
        if left > 0 {
            V1_BUDGET.with(|c| c.set(left - 1));
            V1_ROUNDS.with(|c| c.set(c.get() + 1));
            drop(Signal::new(Renewing));
        }
    }
}

// REWRITTEN (open-ledger card 7). This probe was authored as a REPRODUCTION and
// asserted the defect: `rounds == LIMIT`, i.e. "the drain never stopped on its
// own — it ran every one of the rounds the payload's own budget allowed".
// W4-WD-1's fix meters the loop, so that expectation is now the defect and not
// the record. Re-pointed at the FIXED contract, and stronger in two ways the
// reproduction could not be:
//
//   (a) The drain must STOP WELL SHORT of the payload's own budget — the
//       payload's budget is the harness's safety net, and the point of the fix
//       is that the runtime no longer needs it.
//   (b) The deferral must be NON-LOSSY, which a round cap that simply dropped
//       the tail would fail: the cells the bailed drain did not reach are still
//       queued, `has_pending()` still reports them, and a later drain (once the
//       payload stops renewing) retires every one. A fix that "terminated" by
//       discarding graves would trade the hang for a permanent leak, and this
//       arm is what forbids it.
#[test]
fn v1a_a_self_renewing_payload_stops_the_drain_without_losing_a_grave() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        const LIMIT: usize = 2_000;
        V1_BUDGET.with(|c| c.set(LIMIT));
        V1_ROUNDS.with(|c| c.set(0));
        drop(Signal::new(Renewing));
        SignalRuntime::drain_graveyard();
        let rounds = V1_ROUNDS.with(Cell::get);

        // (a) The runtime stopped itself; the harness budget was never reached.
        assert!(
            rounds < LIMIT,
            "FIXED CONTRACT (W4-WD-1): the metered drain must stop on its own \
             against a self-renewing payload. It ran {rounds} of the {LIMIT} \
             rounds the payload's budget allowed — reaching {LIMIT} means the \
             meter is gone and only the harness stopped it, which is exactly \
             the pre-fix state (an app has no such budget: `flush()` never \
             returns, the UI thread wedges mid-frame with no panic and no log)."
        );

        // (b) NON-LOSSY: the un-drained tail is still queued and still visible
        // on the pending-work channel.
        assert!(
            SignalRuntime::has_pending(),
            "the deferred graves must remain visible to the host — a bail that \
             left `has_pending()` false would park the app over an owed reclaim"
        );

        // Stop the renewal and let the deferred work finish. Every cell must be
        // retired: the bail deferred, it did not discard.
        V1_BUDGET.with(|c| c.set(0));
        SignalRuntime::drain_graveyard();
        assert_eq!(
            settled(),
            (0, 0),
            "NON-LOSSY: once the payload stops renewing, the graves the bailed \
             drain deferred are all reclaimed. A meter that terminated by \
             DROPPING the tail would leave residue here — a permanent leak \
             traded for the hang."
        );
    });
}

// =========================================================================
// V1b — REFUTE-attempt on W1's generalisation.
// =========================================================================
//
// W1's assertion message names "an analytics ping, a farewell animation, a
// teardown that rebuilds a scratch cell" as triggers. None of those RENEW: the
// cell they mint has an ordinary payload whose own `Drop` mints nothing. The
// drain converges after exactly two rounds. So the hang is not "any `Drop` that
// mints and releases a `Signal`" — it needs a payload chain that regenerates
// itself indefinitely.

thread_local! {
    static V1B_ROUNDS: Cell<usize> = const { Cell::new(0) };
}

struct MintsOncePlain;

impl Drop for MintsOncePlain {
    fn drop(&mut self) {
        V1B_ROUNDS.with(|c| c.set(c.get() + 1));
        // A plain `u8` payload: its own drop mints nothing.
        drop(Signal::new(0_u8));
    }
}

#[test]
fn v1b_a_non_renewing_mint_in_a_payload_drop_converges() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        V1B_ROUNDS.with(|c| c.set(0));
        for _ in 0..50 {
            drop(Signal::new(MintsOncePlain));
        }
        // Terminates — no budget needed anywhere.
        SignalRuntime::drain_graveyard();
        assert_eq!(
            V1B_ROUNDS.with(Cell::get),
            50,
            "each payload minted exactly once"
        );
        assert_eq!(
            settled(),
            (0, 0),
            "NARROWS W1: a mint-once payload drains to quiescence — the three \
             examples W1's message names would never hang. The defect needs a \
             SELF-RENEWING payload chain."
        );
    });
}

// =========================================================================
// V1c — REFUTE-attempt on W1's CONTROL claim.
// =========================================================================
//
// W1 says the runaway "one layer up" IS metered, and infers that the crate
// already decided a cap is the right answer for this hazard class. But
// `FLUSH_ITER_CAP` meters a SINGLE node's re-runs (`iter_count` zeroed at flush
// entry, graph.rs:657; bumped per node, graph.rs:804). The structurally
// identical flush-side runaway — each round produces a BRAND NEW dirty
// computation, so every node's `iter_count` is 1 — sails straight past it.
//
// Below, each derived recompute mints a fresh source + a fresh derived and
// dirties it, so the (2c) loop has work forever. The `first`-call trick keeps
// the child's registration read from being attributed to the running parent
// (`derived`'s step-2 run happens under the PARENT's tracking frame), which
// would otherwise make the parent a genuine repeat-runner and trip the real
// cycle cap — the point is to isolate NEW work from RE-run.

thread_local! {
    static V1C_BUDGET: Cell<usize> = const { Cell::new(0) };
    static V1C_ROUNDS: Cell<usize> = const { Cell::new(0) };
    static V1C_STASH: RefCell<Vec<ReadSignal<i32>>> = const { RefCell::new(Vec::new()) };
}

fn spawn_fresh_dirty_derived() {
    let src = Signal::new(0_i32);
    let first = Rc::new(Cell::new(true));
    let d = {
        let s = src.clone();
        let first = Rc::clone(&first);
        derived(move || {
            if first.get() {
                // The untracked registration run, executed under the PARENT's
                // tracking frame — read nothing, so the parent gains no dep.
                first.set(false);
                return 0;
            }
            let v = s.get();
            if v == 1 {
                let left = V1C_BUDGET.with(Cell::get);
                if left > 0 {
                    V1C_BUDGET.with(|c| c.set(left - 1));
                    V1C_ROUNDS.with(|c| c.set(c.get() + 1));
                    spawn_fresh_dirty_derived();
                }
            }
            v
        })
    };
    src.set(1);
    V1C_STASH.with(|s| {
        let mut s = s.borrow_mut();
        // The stash is homogeneous now that `derived` yields a `ReadSignal`;
        // the source joins it through its own read-only view (same cell, same
        // ownership — `read_only` clones the token).
        s.push(src.read_only());
        s.push(d);
    });
}

/// REWRITTEN 2026-07-28 (open-ledger card 3). This probe originally
/// characterised the DEFECT — it asserted the flush ran every one of 300
/// self-replicating generations with `panic == None`, i.e. that the crate had
/// no general runaway budget anywhere. It was the wave-4 evidence for RC-3,
/// and it is the **effect-free** arm of that finding: not one `effect` is
/// involved, the runaway lives entirely inside the derived settle loop, and
/// each newborn's `iter_count` reaches exactly 1 so `FLUSH_ITER_CAP` is
/// structurally blind to it.
///
/// RC-3 is now fixed at the root by a per-flush ROUND budget
/// (`FLUSH_ROUND_CAP`, charged by BOTH the settle pass and the outer loop), so
/// the probe is rewritten to pin the new contract at full strength on the very
/// same fixture: the identical generation-spawning derived, the identical
/// artificial `LIMIT` (kept so the test still terminates if the budget is ever
/// removed), now asserting that the flush is STOPPED long before the test's own
/// budget runs out and says so legibly.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by
// its verifier). Exactly ONE assertion here is debug-only: the `panic`
// arm, which reads the ARCH §4.3 cap/round-budget PANIC (a `panic!` in debug, a
// bare `log::error!` + return in release, so `catch_msg(flush)` is `None` there
// by construction). It is gated per-ASSERTION.
//
// The first commit of this classification gated the WHOLE test, which was
// self-contradicting: the assertion immediately after says the report is "the
// RELEASE build's only channel … because the debug panic is compiled out
// there" — and gating retired it from exactly that build.
// `SignalRuntime::last_flush_report()` and `FlushReport` carry no cfg.
// Everything except the panic-message arm now runs in both profiles.
#[test]
fn v1c_the_flush_side_is_capped_against_unbounded_new_work() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        const LIMIT: usize = 300;
        V1C_BUDGET.with(|c| c.set(LIMIT));
        V1C_ROUNDS.with(|c| c.set(0));
        spawn_fresh_dirty_derived();

        let panic = catch_msg(SignalRuntime::flush);
        let rounds = V1C_ROUNDS.with(Cell::get);
        let report = SignalRuntime::last_flush_report();

        V1C_BUDGET.with(|c| c.set(0));
        V1C_STASH.with(|s| s.borrow_mut().clear());
        assert_eq!(settled(), (0, 0), "no residue");

        assert!(
            rounds < LIMIT,
            "an EFFECT-FREE flush whose every round mints a fresh source + a \
             fresh derived over it must be STOPPED by the per-flush round \
             budget. It ran {rounds} generations out of the test's own \
             artificial {LIMIT} — i.e. nothing but the test's budget stopped \
             it, which is a hung frame thread in any real app (a recursive \
             model walker, a paginator minting a signal per page). \
             `FLUSH_ITER_CAP` cannot see this: every newborn's re-run counter \
             reaches exactly 1."
        );
        // DEBUG-ONLY: reads the cap PANIC, absent in release by construction.
        #[cfg(not(debug_assertions))]
        let _ = &panic;
        #[cfg(debug_assertions)]
        assert!(
            panic
                .as_deref()
                .is_some_and(|m| m.contains("RUNAWAY FLUSH") && m.contains("round")),
            "…and it must SAY so. The debug build must report the runaway with \
             the house-style round-budget diagnostic; got {panic:?}."
        );
        assert!(
            report.round_budget_exhausted && report.is_runaway(),
            "…and the RELEASE build's only channel — the public \
             `SignalRuntime::last_flush_report()` — must carry it too, because \
             the debug panic is compiled out there and `log::error!` is a no-op \
             without a sink. Got {report:?}."
        );
        assert!(
            !SignalRuntime::has_pending(),
            "…and the abandoned flush must still leave the graph quiescent, or \
             the host's NextWake gate busy-spins on work no flush will drain."
        );
    });
}

// =========================================================================
// V2a — REWRITTEN (open-ledger card 7). W2's contract, from the host's vantage.
// =========================================================================
//
// This probe was authored as a REPRODUCTION and asserted the defect:
// `!has_pending()` over a 500-cell reclaim backlog — "the pending-work channel
// says there is nothing to do". W4-WD-2's fix makes a non-empty graveyard one
// of `has_pending()`'s terms, so that expectation is now the defect.
//
// Re-pointed at the FIXED contract, keeping BOTH narrowing arms the original
// added (they are what make the fix's cost auditable rather than assumed), and
// adding the one property a "just OR it in" fix could get wrong:
//
//   (a) The owed reclaim is VISIBLE — the host is told to schedule a frame.
//   (b) It CONVERGES in exactly one flush, and `has_pending()` then goes false.
//       This is the anti-busy-spin arm: a term that stayed true after the drain
//       would pin the NextWake gate `true` forever and burn a core, which is a
//       strictly worse bug than the one being fixed.
//   (c) Parking does not GROW the backlog (the original's narrowing arm).
#[test]
fn v2a_a_queued_reclaim_is_visible_to_has_pending_and_converges_in_one_flush() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        assert!(!SignalRuntime::has_pending(), "quiescent baseline");

        const N: usize = 500;
        for _ in 0..N {
            drop(Signal::new(0_u8));
        }
        assert_eq!(SignalRuntime::signal_count(), N, "all N cells resident");
        SignalRuntime::drain_orphan_signals();

        // (a) VISIBLE.
        assert!(
            SignalRuntime::has_pending(),
            "FIXED CONTRACT (W4-WD-2): {N} cells are queued for reclaim, so the \
             framework's pending-work channel must say so. Pre-fix it said \
             `false` and the host parked at Idle with all {N} cells — payloads, \
             and any derived recompute computations riding their graves — still \
             alive, with nothing left in the world to schedule the frame that \
             would reclaim them."
        );

        // (c) Parked, the backlog is FLAT — the wake is owed once, not
        // accumulating.
        for _ in 0..3 {
            SignalRuntime::drain_orphan_signals();
        }
        assert_eq!(
            SignalRuntime::signal_count(),
            N,
            "parked, the backlog is flat — nothing accumulates"
        );

        // (b) CONVERGES, and the gate comes back down. This is the arm that
        // forbids the busy-spin a naive OR would introduce.
        SignalRuntime::flush();
        assert_eq!(
            SignalRuntime::signal_count(),
            0,
            "a single ordinary flush reclaims the entire backlog"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "…and the new term goes FALSE once the queue is empty. A term that \
             stayed true would pin the host's NextWake gate `true` forever — a \
             full core, silently — which is worse than the retention it fixes."
        );
        assert_eq!(settled(), (0, 0), "clean");
    });
}

// =========================================================================
// V3a — W3's contract, pinned from the payload's own vantage point.
// =========================================================================
//
// REWRITTEN at the W4-WD-3 fix (`graph::dispose_derived_pair`): this probe was
// authored as a reproduction of the defect and asserted the buggy observables
// (`extra == 1`, app state moved 100 -> 200). The blessed fix changes the
// contract — a derived's two halves now leave the slotmaps under ONE graph
// borrow, so no user code can ever see the pair half-retired — so the probe is
// re-pinned to the NEW contract, at full strength and then some: instead of
// only re-asserting W3's consequence (which W3 itself owns), it pins the
// MECHANISM directly, from inside the re-entrant payload `Drop`, by recording
// the computation count the payload observes. Atomic disposal means the
// recompute is ALREADY gone at that instant; the pre-fix code showed it still
// registered. A band-aid that merely suppressed the extra run (e.g. skipping
// dirty computations whose output cell is missing) would leave that count high
// and still fail here.

thread_local! {
    static V3_ARM: Cell<bool> = const { Cell::new(false) };
    static V3_STATE: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
    /// Computation count observed from INSIDE the reclaimed derived's own
    /// payload `Drop` — i.e. at the one instant the split disposal exposed.
    static V3_COMPS_SEEN_BY_PAYLOAD: Cell<usize> = const { Cell::new(usize::MAX) };
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct FlushOnDrop(i32);
impl openapp_signals::ReflexiveEq for FlushOnDrop {}

impl Drop for FlushOnDrop {
    fn drop(&mut self) {
        if V3_ARM.with(Cell::get) {
            V3_ARM.with(|c| c.set(false));
            V3_COMPS_SEEN_BY_PAYLOAD.with(|c| c.set(SignalRuntime::computation_count()));
            SignalRuntime::flush();
        }
    }
}

/// Build the shared W3 fixture: `(src, runs)` for a derived whose output
/// payload is `P` and whose body writes `v * 100` into `V3_STATE`.
fn w3_fixture<P, F>(make: F) -> (Signal<i32>, Rc<Cell<u32>>, ReadSignal<P>)
where
    P: Clone + openapp_signals::MemoEq + 'static,
    F: Fn(i32) -> P + 'static,
{
    let src = Signal::new(1_i32);
    let runs = Rc::new(Cell::new(0_u32));
    let d = {
        let src = src.clone();
        let runs = Rc::clone(&runs);
        derived(move || {
            runs.set(runs.get() + 1);
            let v = src.get();
            V3_STATE.with(|c| {
                if let Some(s) = c.borrow().as_ref() {
                    s.set(v * 100);
                }
            });
            make(v)
        })
    };
    (src, runs, d)
}

#[test]
fn v3a_the_reclaimed_pair_is_already_whole_when_the_payload_drop_runs() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        let state = Signal::new(0_i32);
        V3_STATE.with(|c| *c.borrow_mut() = Some(state.clone()));

        let (src, runs, d) = w3_fixture(FlushOnDrop);
        SignalRuntime::flush();
        let runs_settled = runs.get();
        let comps_settled = SignalRuntime::computation_count();
        assert_eq!(state.peek(), 100, "settled");
        assert_eq!(comps_settled, 1, "one recompute registered");

        src.set(2);
        drop(d); // last handle → cell + producer queued as ONE grave
        V3_ARM.with(|c| c.set(true));
        SignalRuntime::drain_graveyard();

        let extra = runs.get() - runs_settled;
        let state_after = state.peek();
        let comps_seen_by_payload = V3_COMPS_SEEN_BY_PAYLOAD.with(Cell::get);

        V3_ARM.with(|c| c.set(false));
        V3_STATE.with(|c| *c.borrow_mut() = None);
        drop(src);
        drop(state);
        assert_eq!(settled(), (0, 0), "no residue");

        assert_ne!(
            comps_seen_by_payload,
            usize::MAX,
            "harness: the armed payload `Drop` must have run"
        );
        assert_eq!(
            comps_seen_by_payload,
            comps_settled - 1,
            "MECHANISM (W4-WD-3, post-fix): the reclaimed derived's payload \
             `Drop` runs outside the graph borrow, so it is the one piece of \
             user code that can observe the disposal in progress. It must see \
             the pair ALREADY WHOLE — the recompute gone with the output cell \
             ({}, i.e. `comps_settled - 1`). Seeing {comps_seen_by_payload} \
             means the two halves are still being retired in separate borrows \
             (`dispose_signal_cell` then `dispose_computation`), which is the \
             state the `Grave` rustdoc says is unreachable: dead output cell, \
             live recompute, still subscribed, still dirty from a pending \
             write. `graph::dispose_derived_pair` removes both slotmap entries \
             under ONE `borrow_mut` before either stash is dropped.",
            comps_settled - 1
        );
        assert_eq!(
            (extra, state_after),
            (0, 100),
            "CONSEQUENCE: with the pair retired atomically, the re-entrant \
             `flush()` this payload pumps finds nothing to run — the destroyed \
             derived's closure does not execute during its own reclaim \
             ({extra} extra run(s)) and live app state is untouched \
             (100 -> {state_after}). Pre-fix this arm read (1, 200): a \
             projection the app had already dropped overwrote the state it was \
             derived from, half-applied, because its own write was swallowed \
             by `write_derived_memoized`'s missing-cell skip."
        );
    });
}

// =========================================================================
// V3b — REFUTE-attempt on W3's reachability claim.
// =========================================================================
//
// W3 argues the trigger is not exotic because `dispose_computation`'s rustdoc
// (graph.rs:1081-1086) names `SignalScope` / `EffectHandle` / `Animated` chains
// that re-enter on drop. But those RE-BORROW THE GRAPH; they do not PUMP A
// FLUSH, and only a flush runs a computation. Here the derived's output payload
// drops a `SignalScope` that owns a live effect — a real graph re-entry, proven
// by the computation count falling — and the half-dead recompute does NOT run.

thread_local! {
    static V3B_ARM: Cell<bool> = const { Cell::new(false) };
    static V3B_SCOPE: RefCell<Option<SignalScope>> = const { RefCell::new(None) };
    static V3B_COMPS_AT_DROP: Cell<usize> = const { Cell::new(usize::MAX) };
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct ScopeDropOnDrop(i32);
impl openapp_signals::ReflexiveEq for ScopeDropOnDrop {}

impl Drop for ScopeDropOnDrop {
    fn drop(&mut self) {
        if V3B_ARM.with(Cell::get) {
            V3B_ARM.with(|c| c.set(false));
            // Exactly the shape the rustdoc names: a graph-reaching chain
            // released from a payload `Drop`.
            V3B_SCOPE.with(|c| *c.borrow_mut() = None);
            V3B_COMPS_AT_DROP.with(|c| c.set(SignalRuntime::computation_count()));
        }
    }
}

#[test]
fn v3b_a_graph_reentrant_but_non_flushing_payload_does_not_trigger_w3() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        let state = Signal::new(0_i32);
        V3_STATE.with(|c| *c.borrow_mut() = Some(state.clone()));

        let (src, runs, d) = w3_fixture(ScopeDropOnDrop);

        // A scope owning one live effect, parked where the payload drop can
        // release it.
        let scope = SignalScope::new();
        {
            let src = src.clone();
            scope.run(|| {
                effect(move || {
                    let _ = src.get();
                })
            });
        }
        V3B_SCOPE.with(|c| *c.borrow_mut() = Some(scope));

        SignalRuntime::flush();
        let runs_settled = runs.get();
        let comps_before = SignalRuntime::computation_count();
        assert_eq!(state.peek(), 100, "settled");

        src.set(2);
        drop(d);
        V3B_ARM.with(|c| c.set(true));
        SignalRuntime::drain_graveyard();

        let extra = runs.get() - runs_settled;
        let state_after = state.peek();
        let comps_at_drop = V3B_COMPS_AT_DROP.with(Cell::get);

        V3B_ARM.with(|c| c.set(false));
        V3B_SCOPE.with(|c| *c.borrow_mut() = None);
        V3_STATE.with(|c| *c.borrow_mut() = None);
        drop(src);
        drop(state);
        assert_eq!(settled(), (0, 0), "no residue");

        assert!(
            comps_at_drop < comps_before,
            "precondition: the payload drop really did re-enter the graph and \
             dispose the scope's effect ({comps_before} -> {comps_at_drop} \
             computations)"
        );
        assert_eq!(
            (extra, state_after),
            (0, 100),
            "NARROWS W3: a payload that re-enters the GRAPH (the \
             SignalScope/EffectHandle/Animated shape the rustdoc names) does \
             NOT resurrect the half-dead recompute — only a payload that pumps \
             `SignalRuntime::flush()` does. The window is real but its trigger \
             is narrower than the finding's 'not exotic' framing."
        );
    });
}

// =========================================================================
// V3c — the panicking-payload route to the same window, now closed.
// =========================================================================
//
// W4-WD-3's `consequence` prose claimed (with no test behind it) that a
// PANICKING payload `Drop` leaves the recompute alive across the whole next
// `flush()`. Pre-fix it did: `dispose_signal_cell` had already removed the cell,
// the unwind escaped `drain_graveyard` before `dispose_computation` ran, and
// `BatchGuard` re-queued the grave — so the next flush ran the orphaned
// recompute in phase (2c) and only its END-of-flush drain retired the
// computation.
//
// REWRITTEN at the fix, for the same reason as v3a: the probe pinned the
// defect's observables. `graph::dispose_derived_pair` removes BOTH slotmap
// entries before either stash is dropped, so the panic — which can only come
// from a stash `Drop`, i.e. after both removals — cannot leave a live recompute
// behind. This arm is the sharpest one for that claim, because it is the route
// that does NOT depend on the payload cooperating: an arbitrary panic at the
// worst instant still cannot tear the pair. Re-pinned to the new contract, with
// the unwind-safety properties the old arm established (the grave is re-queued;
// the second, no-op dispose is clean) kept as explicit assertions.

thread_local! {
    static V3C_ARM: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct PanicOnDrop(i32);
impl openapp_signals::ReflexiveEq for PanicOnDrop {}

impl Drop for PanicOnDrop {
    fn drop(&mut self) {
        if V3C_ARM.with(Cell::get) {
            V3C_ARM.with(|c| c.set(false));
            panic!("v3c: payload drop panics");
        }
    }
}

#[test]
fn v3c_a_panicking_payload_drop_cannot_leave_the_recompute_behind() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        let state = Signal::new(0_i32);
        V3_STATE.with(|c| *c.borrow_mut() = Some(state.clone()));

        let (src, runs, d) = w3_fixture(PanicOnDrop);
        SignalRuntime::flush();
        let runs_settled = runs.get();
        let comps_settled = SignalRuntime::computation_count();
        assert_eq!(state.peek(), 100, "settled");
        assert_eq!(comps_settled, 1, "one recompute registered");

        src.set(2);
        drop(d);
        V3C_ARM.with(|c| c.set(true));
        let panic = catch_msg(SignalRuntime::drain_graveyard);
        assert!(panic.is_some(), "the payload drop panicked as designed");

        // Both halves must already be gone — the panic came from a STASH drop,
        // which happens only after both slotmap removals.
        let cells_mid = SignalRuntime::signal_count();
        let comps_mid = SignalRuntime::computation_count();

        // The next ordinary frame must find nothing to run.
        SignalRuntime::flush();
        let extra = runs.get() - runs_settled;
        let comps_after = SignalRuntime::computation_count();
        let state_after = state.peek();

        V3_STATE.with(|c| *c.borrow_mut() = None);
        drop(src);
        drop(state);
        assert_eq!(settled(), (0, 0), "no residue");

        assert_eq!(
            (cells_mid, comps_mid),
            (2, comps_settled - 1),
            "W4-WD-3, panic route: a payload `Drop` that PANICS unwinds out of \
             `drain_graveyard` at the worst possible instant, without \
             cooperating in any way. Because `graph::dispose_derived_pair` \
             removes the output cell AND the recompute under one `borrow_mut` \
             before either stash is dropped, the panic can only fire after both \
             removals — so the recompute must already be gone here \
             ({comps_mid}, want {}). Pre-fix this read `comps_settled`: the \
             unwind escaped between `dispose_signal_cell` and \
             `dispose_computation`, leaving a live recompute pointing at a dead \
             output cell for the whole next frame. (`cells_mid` = the two \
             surviving app cells, `src` + `state`.)",
            comps_settled - 1
        );
        assert_eq!(
            (extra, comps_after, state_after),
            (0, comps_settled - 1, 100),
            "W4-WD-3, panic route (consequence + unwind safety): the next \
             ordinary flush must find nothing to run — {extra} extra \
             recompute(s), live app state 100 -> {state_after} — and the \
             re-queued grave (BatchGuard re-queues the in-flight entry on \
             unwind) must dispose IDEMPOTENTLY: the second pass is a clean \
             no-op remove, so the count stays at {} rather than double-counting \
             or panicking. Pre-fix this arm read (1, comps_settled - 1, 200).",
            comps_settled - 1
        );
    });
}
