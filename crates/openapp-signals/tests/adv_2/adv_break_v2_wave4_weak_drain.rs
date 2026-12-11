//! ADVERSARIAL BREAK-IT suite, WAVE 4 (branch `sv2-adversarial`).
//!
//! **Surface: [`WeakSignal`], the graveyard, and every interleaving window
//! around reclamation.**
//!
//! The headline V2 safety claim under attack is C3 (`signal.rs:124`):
//!
//! > **No read-after-reclaim.** Holding a handle IS proof the cell is alive;
//! > v1's dropped-scope panic class is unrepresentable through this API.
//!
//! and its companion, the `SignalToken` rustdoc (`signal.rs:228-234`):
//!
//! > Between that push and the next drain the cell is still present in the
//! > slotmap — a window NO user code can observe (reading requires a handle,
//! > and the last one just dropped) […]
//!
//! and the `Grave` rustdoc (`signal.rs:210-221`), which promises the two
//! halves of a `derived` retire together:
//!
//! > A derived is a PAIR (output cell + recompute computation) […] Carrying the
//! > key here lets the drain dispose BOTH halves at the same well-defined point.
//!
//! # What held (the `g*` pins)
//!
//! **C3 itself is airtight and I could not falsify it.** The resurrection
//! window does not exist: `WeakSignal` is an `Rc::Weak<SignalToken>` and
//! `SignalToken::drop` runs exactly at strong-count zero, so
//! [`WeakSignal::upgrade`] (`signal.rs:1091`) flips to `None` at the same
//! instant the grave is pushed — there is no interval in which a weak hands out
//! an owner to a queued cell. An owner taken BEFORE the last sibling drops is a
//! genuine co-owner that defers the whole reclaim across `flush()` AND
//! `drain_graveyard()`. `is_alive()` (`signal.rs:598`) never disagreed with a
//! subsequent read in ANY window I could build. Batch destruction is FIFO. A
//! derived that disposes itself from inside its own recompute is clean. Those
//! are `g1`..`g7`.
//!
//! # What broke (the `w*` witnesses)
//!
//! Every defect found is on the **drain** side, not the weak side:
//!
//!   * `w1` — [`SignalRuntime::drain_graveyard`] has **no iteration cap**. Its
//!     `loop` (`signal.rs:286`) re-drains until quiescent, and a payload `Drop`
//!     that mints one cell wedges the frame thread forever with no diagnostic —
//!     while the structurally identical runaway on the flush side is capped at
//!     `FLUSH_ITER_CAP` (`graph.rs:162`) and reported by name.
//!   * `w2` — a queued reclaim is **invisible to the framework's own
//!     pending-work channel**. [`SignalRuntime::has_pending`]
//!     (`runtime.rs:274`) never consults the graveyard, so a teardown turn that
//!     writes no signal parks the host with every dropped cell still resident.
//!   * `w3` — the derived PAIR is **not disposed atomically**. The drain runs
//!     `dispose_signal_cell` (`signal.rs:305`) — which executes the user's
//!     payload `Drop` — BEFORE `dispose_computation` (`signal.rs:324`), so a
//!     payload that re-enters the runtime finds a live recompute with a deleted
//!     output cell, and a derived the app already destroyed runs user code and
//!     mutates live app state during its own reclamation.
//!
//! Attacks deliberately NOT re-reported here (waves 1-3 own them): the
//! orphaned-derived stale read, the `derived`/`effect` registration leak, the
//! nested-flush cycle-cap defeat, the writable derived output, the leak
//! sentinel's blindness to derived cells, `ScopeCell::computations` growth.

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

use openapp_signals::{
    derived, guarded_effect, ReadSignal, Signal, SignalRuntime, SignalScope, WeakSignal,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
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

// =========================================================================
// W1 — the graveyard drain is an UNCAPPED loop.
// =========================================================================
//
// `drain_graveyard` (signal.rs:282) is:
//
//     loop {
//         let batch = mem::take(GRAVEYARD);          // signal.rs:287
//         if batch.is_empty() { return; }
//         …dispose every grave, running user payload `Drop` code…
//     }
//
// Disposing a cell runs its payload's `Drop` OUTSIDE the graph borrow
// (graph.rs:1226-1229) — that is the whole point of the deferred-reclaim
// design. But that `Drop` is arbitrary user code, and anything it mints and
// releases lands on the SAME `GRAVEYARD` the loop is about to re-take. One
// mint-and-drop per destroyed payload is a fixed point the loop never leaves.
//
// There is no `iter_count`, no budget, no `log::error!`, no panic. The frame
// thread simply never returns from `SignalRuntime::flush()` — the UI freezes
// with no diagnostic naming the payload responsible.
//
// The CONTROL arm is the same hazard one layer up: two effects that write each
// other are a runaway of identical shape on the FLUSH side, and there the
// runtime meters every computation against `FLUSH_ITER_CAP` (graph.rs:162,
// checked at graph.rs:805) and reports the offending node by key
// (runtime.rs:214-224). So the crate already knows this hazard class exists,
// already decided a cap plus a named diagnostic is the right answer for it, and
// simply did not apply that answer to the reclaim loop.
//
// `Regrow` bounds itself at `LIMIT` mints purely so this witness terminates.
// With the budget removed the drain never returns at all — the assertion below
// is deliberately fix-agnostic: ANY finite cap under 20 000 rounds greens it.

thread_local! {
    /// How many more times `Regrow::drop` may re-arm itself. Bounds this
    /// witness; a real runaway payload has no such counter.
    static MINT_BUDGET: Cell<usize> = const { Cell::new(0) };
    /// Reclaim rounds the drain actually performed.
    static DRAIN_ROUNDS: Cell<usize> = const { Cell::new(0) };
}

/// A payload whose `Drop` mints-and-drops one fresh cell — i.e. queues exactly
/// one NEW grave from inside the drain that is destroying it.
struct Regrow;

impl Drop for Regrow {
    fn drop(&mut self) {
        let left = MINT_BUDGET.with(Cell::get);
        if left > 0 {
            MINT_BUDGET.with(|c| c.set(left - 1));
            DRAIN_ROUNDS.with(|c| c.set(c.get() + 1));
            drop(Signal::new(Regrow));
        }
    }
}

// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by
// its verifier). Exactly ONE assertion here is debug-only: the CONTROL
// precondition, which reads the ARCH §4.3 cap REPORT (a `panic!` in debug, a
// bare `log::error!` + return in release, so `catch_msg(flush)` is `None` there
// by construction). It is gated per-ASSERTION.
//
// The first commit of this classification gated the WHOLE test with the written
// reason "the observable below is the ARCH §4.3 cap/round-budget REPORT". That
// misdescribed the test: the REPORT is read only by the control
// (`control_capped`); the FINDING — `rounds < LIMIT`, i.e. `drain_graveyard`
// terminates against a self-renewing payload `Drop` instead of wedging the UI
// thread mid-frame — is measured by this file's own `DRAIN_ROUNDS` counter and
// has no profile dependence whatever. Gating it out cost the release profile
// its ONLY unbounded-self-renewing-Drop-vs-drain coverage: `MINT_BUDGET` /
// `Regrow` is the corpus's one such fixture (`grep -rl MINT_BUDGET tests/`
// returns this file alone), and `wave6_release::w2b` drives a deliberately
// FINITE `Regrow` budget to pin the DEFERRAL, not termination. The attack runs
// in both profiles; only the control is gated. The RELEASE side of the cap
// report is pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn w1_graveyard_drain_must_terminate_within_a_bounded_number_of_reclaim_rounds() {
    on_main(|| {
        let base = settled();
        assert_eq!(base, (0, 0), "clean baseline");

        // CONTROL: the flush loop caps the structurally identical runaway and
        // names the node it capped.
        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);
        let e1 = {
            let (a, b) = (a.clone(), b.clone());
            guarded_effect(move || b.set(a.get() + 1))
        };
        let e2 = {
            let (a, b) = (a.clone(), b.clone());
            guarded_effect(move || a.set(b.get() + 1))
        };
        a.set(1);
        let control_msg = catch_msg(SignalRuntime::flush);
        drop(e1);
        drop(e2);
        drop(a);
        drop(b);
        let control_capped = control_msg
            .as_deref()
            .is_some_and(|m| m.contains("iteration cap"));
        #[cfg(not(debug_assertions))]
        let _ = control_capped;
        // DEBUG-ONLY: reads the cap REPORT, which is a `panic!` only in debug.
        #[cfg(debug_assertions)]
        assert!(
            control_capped,
            "control precondition: the FLUSH side is supposed to cap a runaway \
             and say so. Got {control_msg:?}"
        );

        // ATTACK: the same runaway shape, one layer down, in the reclaim loop.
        const LIMIT: usize = 20_000;
        MINT_BUDGET.with(|c| c.set(LIMIT));
        DRAIN_ROUNDS.with(|c| c.set(0));
        drop(Signal::new(Regrow));
        SignalRuntime::drain_graveyard();
        let rounds = DRAIN_ROUNDS.with(Cell::get);

        // Leave the runtime clean whichever way the assertion below lands.
        MINT_BUDGET.with(|c| c.set(0));
        let after = settled();
        assert_eq!(after, (0, 0), "no residue either way");

        assert!(
            rounds < LIMIT,
            "W1: `drain_graveyard` performed {rounds} reclaim rounds against a \
             {LIMIT}-deep self-renewing payload and never stopped on its own — \
             it has NO iteration cap, while the CONTROL runaway one layer up \
             was capped at FLUSH_ITER_CAP (in a DEBUG build it also panics with \
             the report; in RELEASE the cap reports through `log::error!` and \
             the captured message is `None` by construction — captured here: \
             {control_msg:?}).\n\
             \n\
             Mechanism: `drain_graveyard` (signal.rs:282) is an unmetered \
             `loop` (signal.rs:286) that re-takes GRAVEYARD until it is empty, \
             and each iteration runs arbitrary user payload `Drop` code outside \
             the graph borrow (graph.rs:1226-1229). Any `Drop` that mints and \
             releases a `Signal` — an analytics ping, a farewell animation, a \
             teardown that rebuilds a scratch cell — re-fills the queue as fast \
             as the loop empties it. Nothing in `flush_graph`'s cycle metering \
             covers this: the graveyard has no `iter_count` and no \
             `log::error!`.\n\
             \n\
             Consequence for an app: `SignalRuntime::flush()` never returns. \
             The UI thread is wedged mid-frame — no repaint, no input, no \
             `log::error!`, no panic message naming the payload — where the \
             very same mistake made from a derived/effect body produces \
             \"cycle detected at computation …\" and keeps the app alive.\n\
             \n\
             Fix: meter the drain the way the flush is metered. Give the outer \
             loop a round budget (generously above the deepest legitimate \
             ownership cascade — `adv_v2_graveyard_droporder.rs` g04 pins 200), \
             and on exhaustion break out, leave the tail queued, and \
             `log::error!` (debug-panic) naming the count and, ideally, the \
             mint site the leak sentinel already records for the regenerating \
             cells."
        );
    });
}

// =========================================================================
// W2 — a queued reclaim is invisible to `has_pending()`.
// =========================================================================
//
// Reclamation in V2 is deferred: `SignalToken::drop` (signal.rs:243) pushes a
// `Grave` onto a thread-local queue and the cells are removed later, "at the
// end of the next flush" (signal.rs:71-73). So between the last handle drop and
// the next `flush()` the runtime owes work: N cells, their payloads, and (for
// deriveds) their recompute computations are all still resident.
//
// `SignalRuntime::has_pending()` (runtime.rs:274) is the framework's ONE
// pending-work channel — the thing `WidgetApp::about_to_wait` consults to
// decide between `Soon` and `Idle`. It ORs exactly three facts: the
// pending-paint flag, a non-empty `dirty_signals`, and any dirty computation.
// It never looks at the graveyard.
//
// So a turn that only TEARS DOWN — closes a panel, drops a row's per-item
// signals, discards a cached projection — and happens not to write any signal
// leaves `has_pending() == false`. The host parks at `Idle`, and every one of
// those cells stays in the slotmap until some unrelated later wake. This is not
// "one extra frame of latency": `drain_orphan_signals()` (runtime.rs:307) exists
// precisely so a settled app CAN park, and once parked nothing schedules the
// drain at all.
//
// The control arm is the same channel doing its job for an ordinary write, so
// the failure is specifically "reclaim is not on the channel", not "the channel
// is broken".

#[test]
fn w2_queued_reclaim_must_register_on_the_frameworks_pending_work_channel() {
    on_main(|| {
        let base = settled();
        assert_eq!(base, (0, 0), "clean baseline");
        assert!(
            !SignalRuntime::has_pending(),
            "baseline is quiescent before anything is queued"
        );

        // CONTROL: an ordinary pending WRITE does register on the channel, and
        // clears once serviced. The channel works; the question is what it
        // counts as work.
        let c = Signal::new(0_i32);
        c.set(1);
        assert!(
            SignalRuntime::has_pending(),
            "control: a pending write registers on the pending-work channel"
        );
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "control: and clears once the flush serviced it"
        );
        drop(c);
        SignalRuntime::drain_graveyard();

        // ATTACK: a pure teardown turn — 500 cells released, not one write.
        const N: usize = 500;
        for _ in 0..N {
            drop(Signal::new(0_u8));
        }
        let resident = SignalRuntime::signal_count();
        assert_eq!(
            resident, N,
            "precondition: all {N} cells are still resident in the slotmap — \
             the reclaim really is owed"
        );
        // The idle-park path the host runs on an otherwise-empty wake. It is
        // the LAST thing standing between this state and `Idle`.
        SignalRuntime::drain_orphan_signals();
        let pending = SignalRuntime::has_pending();

        // Clean up regardless of how the assertion lands.
        let after = settled();
        assert_eq!(after, (0, 0), "an explicit drain does reclaim all of them");

        assert!(
            pending,
            "W2: {resident} signal cells are queued for reclaim and still \
             resident in the graph, yet `has_pending()` reports {pending} — the \
             host has no way to learn a drain is owed, so it parks at `Idle` \
             with all {resident} cells (and their payloads, and any derived \
             recompute computations riding their graves) still alive. The \
             CONTROL write on the same channel reported `true` correctly.\n\
             \n\
             Mechanism: `has_pending()` (runtime.rs:274) ORs `pending_paint`, \
             `!dirty_signals.is_empty()` and \"any computation dirty\". The \
             GRAVEYARD (signal.rs:207) is not one of the three. Reclaim is \
             frame-aligned by design — `flush()` drains at its end \
             (runtime.rs:246) — but nothing SCHEDULES that frame, and \
             `drain_orphan_signals()` (runtime.rs:307) exists specifically so a \
             settled app parks rather than spinning.\n\
             \n\
             Consequence for an app: close a document / collapse a large tree / \
             drop a virtualized list's rows from an event handler that happens \
             to write no signal, and the whole subtree's cells are retained for \
             an unbounded time — until the user next moves the mouse. Debug \
             builds compound it: the leak sentinel's `live_count` decrements at \
             token drop (signal.rs:263-264) while `signal_count()` still sees \
             the cells, so the two disagree for exactly as long as the app \
             stays parked.\n\
             \n\
             Fix: OR a fourth arm into `has_pending()` — a `graveyard_pending()` \
             helper on `signal.rs` reading `GRAVEYARD.with(|g| \
             !g.borrow().is_empty())`. It is TLS-only (no graph borrow), so it \
             costs the same as the `dirty_signals.is_empty()` probe already \
             there, and it makes \"a reclaim is owed\" schedule exactly one \
             frame — after which the flush's own end-of-frame drain clears it \
             and the app parks."
        );
    });
}

// =========================================================================
// W3 — the derived PAIR is not disposed atomically, so a destroyed derived
//      runs user code and mutates live app state during its own reclaim.
// =========================================================================
//
// `Grave` (signal.rs:210-221) exists to make a derived's lifetime whole: the
// handle owns "BOTH halves, output cell *and* recompute computation", and the
// drain is supposed to "dispose BOTH halves at the same well-defined point".
// `write_derived_memoized`'s missing-cell skip (signal.rs:1003-1011) is
// justified in-source on exactly that basis — the arm is described as reachable
// only in the narrow window "where the last handle dropped after this recompute
// was already scheduled in the current round".
//
// But the drain does NOT dispose them together. It runs, per grave
// (signal.rs:293-327):
//
//     dispose_signal_cell(&graph, grave.key, …);   // signal.rs:305
//     dispose_computation(&graph, comp);           // signal.rs:324
//
// and `dispose_signal_cell` deliberately drops the removed cell's payload
// AFTER releasing the graph borrow (graph.rs:1226-1229). That payload `Drop` is
// arbitrary user code, and it runs in a state the `Grave` doc says cannot
// exist: **output cell already deleted, recompute computation still registered,
// still subscribed, still dirty.** A payload that re-enters the runtime — and
// the crate explicitly supports payloads that do; `dispose_computation`'s own
// rustdoc (graph.rs:1081-1086) names `SignalScope` / `EffectHandle` / `Animated`
// chains that re-borrow the graph on drop — makes the runtime execute that
// half-dead recompute.
//
// The result is half-applied: the closure's write to its OWN output is silently
// swallowed by the missing-cell skip, while every OTHER side effect it performs
// lands on live app state. A derived the application has already destroyed
// writes into a signal the UI is showing.
//
// The CONTROL arm is the identical re-entrant flush firing while the derived is
// still owned: there the recompute is legitimate and fully consistent (output
// updated AND side effect applied). Same flush, same drain, same payload shape
// — the only difference is whether the derived being serviced is one the app
// already dropped.

thread_local! {
    /// One-shot arming flag for the re-entrant flush below.
    static NEST: Cell<bool> = const { Cell::new(false) };
    /// The live "app state" signal the derived bodies write into.
    static APP_STATE: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
}

/// Plain-cell payload whose `Drop` pumps a flush — the CONTROL's re-entrant
/// payload. Stands in for any payload owning a `SignalScope` / `EffectHandle` /
/// `Animated` chain whose teardown re-enters the runtime.
struct Flusher;

impl Drop for Flusher {
    fn drop(&mut self) {
        if NEST.with(Cell::get) {
            NEST.with(|c| c.set(false));
            SignalRuntime::flush();
        }
    }
}

/// The ATTACK's derived OUTPUT payload — same re-entrant `Drop`, but now it is
/// the derived's own value, so it runs between the two halves of that derived's
/// disposal.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Nesty(i32);
impl openapp_signals::ReflexiveEq for Nesty {}

impl Drop for Nesty {
    fn drop(&mut self) {
        if NEST.with(Cell::get) {
            NEST.with(|c| c.set(false));
            SignalRuntime::flush();
        }
    }
}

#[test]
fn w3_a_reclaimed_deriveds_recompute_must_not_outlive_its_output_cell() {
    on_main(|| {
        let base = settled();
        assert_eq!(base, (0, 0), "clean baseline");

        // ── CONTROL: the same reclaim-time re-entrant flush, servicing a
        //    derived the app still OWNS. Fully consistent, as it should be.
        let ctl_state = Signal::new(0_i32);
        APP_STATE.with(|c| *c.borrow_mut() = Some(ctl_state.clone()));
        let ctl_src = Signal::new(1_i32);
        let ctl_runs = Rc::new(Cell::new(0_u32));
        let ctl_derived = {
            let src = ctl_src.clone();
            let runs = Rc::clone(&ctl_runs);
            derived(move || {
                runs.set(runs.get() + 1);
                let v = src.get();
                APP_STATE.with(|c| {
                    if let Some(s) = c.borrow().as_ref() {
                        s.set(v * 100);
                    }
                });
                v
            })
        };
        SignalRuntime::flush();
        let ctl_runs_settled = ctl_runs.get();
        assert_eq!(ctl_state.peek(), 100, "control settled");

        ctl_src.set(2);
        drop(Signal::new(Flusher)); // an unrelated cell queued for reclaim
        NEST.with(|c| c.set(true));
        SignalRuntime::drain_graveyard();
        assert_eq!(
            ctl_runs.get(),
            ctl_runs_settled + 1,
            "control: the reclaim-time flush recomputed the still-owned derived"
        );
        assert_eq!(
            ctl_derived.peek(),
            2,
            "control: and the derived's OWN output was updated — fully consistent"
        );
        assert_eq!(
            ctl_state.peek(),
            200,
            "control: and its side effect landed on app state"
        );
        NEST.with(|c| c.set(false));
        drop(ctl_derived);
        drop(ctl_src);
        APP_STATE.with(|c| *c.borrow_mut() = None);
        drop(ctl_state);
        assert_eq!(settled(), (0, 0), "control tore down clean");

        // ── ATTACK: identical shape, except the payload that re-enters the
        //    runtime IS the reclaimed derived's own output value.
        let state = Signal::new(0_i32);
        APP_STATE.with(|c| *c.borrow_mut() = Some(state.clone()));
        let src = Signal::new(1_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let d = {
            let src = src.clone();
            let runs = Rc::clone(&runs);
            derived(move || {
                runs.set(runs.get() + 1);
                let v = src.get();
                APP_STATE.with(|c| {
                    if let Some(s) = c.borrow().as_ref() {
                        s.set(v * 100);
                    }
                });
                Nesty(v)
            })
        };
        SignalRuntime::flush();
        let runs_settled = runs.get();
        let state_settled = state.peek();
        assert_eq!(state_settled, 100, "attack arm settled the same way");

        // A pending source write, then the app DESTROYS the derived: the last
        // (only) handle drops, so cell + recompute are queued as one `Grave`.
        src.set(2);
        drop(d);
        NEST.with(|c| c.set(true));
        SignalRuntime::drain_graveyard();
        let runs_after = runs.get();
        let state_after = state.peek();

        // Clean up regardless of how the assertions land.
        NEST.with(|c| c.set(false));
        APP_STATE.with(|c| *c.borrow_mut() = None);
        drop(src);
        drop(state);
        assert_eq!(settled(), (0, 0), "no residue either way");

        assert_eq!(
            runs_after,
            runs_settled,
            "W3: after `drop(d)` released the derived's only handle, the \
             recompute closure ran {} more time(s) DURING the drain that was \
             reclaiming it (and its side effect moved live app state \
             {state_settled} -> {state_after}). The `Grave` rustdoc \
             (signal.rs:210-221) promises \
             the handle owns the derived \"as a UNIT\" and that the drain \
             disposes \"BOTH halves at the same well-defined point\"; it does \
             not.\n\
             \n\
             Mechanism: `drain_graveyard` (signal.rs:293-327) calls \
             `dispose_signal_cell` (signal.rs:305) and only THEN \
             `dispose_computation` (signal.rs:324), and the first of those \
             deliberately runs the removed payload's `Drop` outside the graph \
             borrow (graph.rs:1226-1229). Any payload that re-enters the \
             runtime therefore observes a state the doc says is unreachable: \
             output cell deleted, recompute still registered, still subscribed \
             to `src`, still dirty from the pending write. `flush()` duly runs \
             it. Payloads that re-enter on drop are not exotic — \
             `dispose_computation`'s own rustdoc (graph.rs:1081-1086) names the \
             `SignalScope` / `EffectHandle` / `Animated` chains that do exactly \
             this. The CONTROL arm above proves the flush itself is innocent: \
             the same re-entrant flush servicing a STILL-OWNED derived is \
             completely consistent.\n\
             \n\
             Fix: make the pair atomic. Remove BOTH slotmap entries under one \
             `borrow_mut` (cell + `grave.producer`), stash the removed \
             `SignalCell` and `ComputationCell` together, and drop the stash \
             only after the borrow releases. Then the payload `Drop` can \
             re-enter all it likes — there is no longer a live recompute \
             pointing at a dead output for it to find.",
            runs_after - runs_settled
        );
        assert_eq!(
            state_after, state_settled,
            "W3 (consequence): the destroyed derived's recompute MUTATED live \
             app state during its own reclamation — the shared signal went \
             {state_settled} -> {state_after} after `drop(d)`. Worse, the \
             result is HALF-APPLIED: the closure's write to its own output cell \
             was silently swallowed by `write_derived_memoized`'s missing-cell \
             skip (signal.rs:1009-1011), so downstream memoization saw nothing \
             while the side effect landed. An app that drops a projection on \
             teardown can have that projection overwrite the state it was \
             derived from, after the drop, with no handle left to explain \
             where the write came from. Same mechanism and same fix as the \
             assertion above."
        );
    });
}

// =========================================================================
// G1 — the resurrection window does not exist.
// =========================================================================
//
// The highest-value attack on C3: drop the last strong handle (grave pushed,
// cell STILL in the slotmap) and upgrade a weak in that interval. If `upgrade`
// returned `Some`, the caller would hold a supposedly-live handle to a cell the
// pending drain is about to delete — read-after-reclaim, C3 falsified.
//
// It cannot happen, and the reason is structural rather than defensive:
// `WeakSignal` is an `Rc::Weak<SignalToken>` (signal.rs:1072-1076) and
// `SignalToken::drop` — the thing that pushes the grave — runs exactly when the
// strong count hits zero. The grave push and the weak's death are the same
// event. This pins all three vantage points: in the window, across a `flush()`,
// and across an explicit `drain_graveyard()`.
//
// One clause of the surrounding rustdoc IS overstated: `SignalToken`
// (signal.rs:230-234) calls the window "a window NO user code can observe".
// `SignalRuntime::signal_count()` is a public (__test-support) accessor and
// observes it directly — the count below does not move until the drain. That is
// a doc nit, not a safety hole, and this pin records both facts together.

#[test]
fn g1_weak_upgrade_refuses_the_whole_graveyard_window() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");

        let s = Signal::new(1_u8);
        let w: WeakSignal<u8> = s.downgrade();
        assert!(w.upgrade().is_some(), "weak upgrades while an owner lives");

        let before = SignalRuntime::signal_count();
        drop(s); // last strong handle → grave pushed, NOT drained
        assert_eq!(
            SignalRuntime::signal_count(),
            before,
            "the cell really is still resident — this IS the graveyard window \
             (and it is observable through the public `signal_count()`, so the \
             `SignalToken` rustdoc's \"a window NO user code can observe\" is \
             overstated)"
        );
        assert!(
            w.upgrade().is_none(),
            "C3: a weak must refuse to hand out an owner for a cell already \
             queued for disposal"
        );

        SignalRuntime::flush();
        assert!(w.upgrade().is_none(), "…still refuses across a flush");
        SignalRuntime::drain_graveyard();
        assert!(w.upgrade().is_none(), "…and across an explicit drain");
        assert_eq!(settled(), (0, 0), "cell reclaimed, nothing stranded");
    });
}

// =========================================================================
// G2 — an upgrade taken BEFORE the window is a full co-owner.
// =========================================================================
//
// The other half of the weak contract: an owner obtained through `upgrade()`
// must participate in the cell's lifetime exactly like a `clone()`. Push it —
// take the upgrade, drop every OTHER handle, then run a `flush()` AND an
// explicit `drain_graveyard()` and read THROUGH the upgraded handle. If the
// drain reclaimed the cell out from under it, the `peek()` would take the
// `dropped_signal_panic` path.

#[test]
fn g2_an_upgraded_handle_defers_the_reclaim_across_flush_and_drain() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");

        let s = Signal::new(5_i32);
        let w = s.downgrade();
        let upgraded = w.upgrade().expect("owner alive at upgrade time");
        drop(s); // the ORIGINAL handle is gone; only the upgrade owns the cell

        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        assert!(
            upgraded.is_alive(),
            "an upgraded handle is a real co-owner — the drain must not touch it"
        );
        assert_eq!(upgraded.peek(), 5, "and it still reads");
        upgraded.set(6);
        SignalRuntime::flush();
        assert_eq!(upgraded.peek(), 6, "and still writes");

        drop(upgraded);
        assert!(
            w.upgrade().is_none(),
            "…and its drop IS the last-handle drop"
        );
        assert_eq!(settled(), (0, 0), "reclaimed once, exactly once");
    });
}

// =========================================================================
// G3 — `is_alive()` never disagrees with the read that follows it.
// =========================================================================
//
// `Signal::is_alive()` (signal.rs:598) is `graph.signals.contains_key(key)`,
// while every read routes through `guard_signal_alive` / `signal_cell`
// (graph.rs:516/542) — the same membership probe. The attack is to find a
// window where the two diverge: a `true` followed by a panicking read, or a
// `false` followed by a working one.
//
// I could not build one, and the reason is again structural: `is_alive()` needs
// a `Signal<T>`, a `Signal<T>` needs a live `SignalToken`, and the ONLY caller
// of `dispose_signal_cell` is the drain, which only ever sees keys whose token
// is already dead. Four windows are pinned below, including the two where the
// cell's *reactive* status is degraded (owning scope gone; producing
// computation swept) — `is_alive()` still agrees with the read.
//
// NOTE: the orphaned-derived arm reads a STALE value. That staleness is wave
// 1's finding #2 and is deliberately NOT re-asserted here; this pin is only
// about `is_alive()` agreeing with whether the read works at all.

#[test]
fn g3_is_alive_agrees_with_the_subsequent_read_in_every_reclaim_window() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        let src = Signal::new(7_i32);

        // (a) fresh cell
        assert!(src.is_alive());
        assert_eq!(src.peek(), 7);

        // (b) owning scope torn down under a live handle
        let scoped: Signal<i32> = {
            let sc = SignalScope::new();
            sc.run(|| Signal::new(9_i32))
        };
        assert!(
            scoped.is_alive(),
            "V2: the handle owns the cell, not the scope"
        );
        assert_eq!(scoped.peek(), 9, "…and the read agrees");

        // (c) derived whose producing computation was swept with its scope
        let orphan: ReadSignal<i32> = {
            let sc = SignalScope::new();
            let src = src.clone();
            sc.run(|| derived(move || src.get() * 3))
        };
        src.set(11);
        SignalRuntime::flush();
        assert!(orphan.is_alive(), "the output cell outlives its recompute");
        let _stale = orphan.peek(); // value is wave-1 finding #2's business
        assert!(orphan.is_alive(), "…and the read did not change that");

        // (d) an upgraded handle carried across a flush AND a drain
        let w = src.downgrade();
        let upgraded = w.upgrade().expect("owner alive");
        drop(src);
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        assert!(upgraded.is_alive());
        assert_eq!(upgraded.peek(), 11);

        drop(scoped);
        drop(orphan);
        drop(upgraded);
        assert_eq!(settled(), (0, 0), "everything reclaimed");
    });
}

// =========================================================================
// G4 — batch destruction is FIFO, and cross-batch ownership cascades in order.
// =========================================================================
//
// `BatchGuard`'s rustdoc (signal.rs:331-336) promises "queued earlier disposes
// earlier". Payload `Drop` order is observable and can be load-bearing (a
// payload that flushes a write-behind cache, releases an OS handle, or logs).
// This pins the plain batch order AND the ownership-cascade case the brief
// singles out: a payload that owns the LAST handle to another cell must have
// that cell destroyed after it, in the next round, not before or out of turn.

thread_local! {
    static ORDER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

struct Tag(&'static str);

impl Drop for Tag {
    fn drop(&mut self) {
        ORDER.with(|o| o.borrow_mut().push(self.0));
    }
}

/// Owns the last handle to a `Tag` cell, so destroying THIS payload queues that
/// cell for the drain's NEXT round.
struct Owner(&'static str, Option<Signal<Tag>>);

impl Drop for Owner {
    fn drop(&mut self) {
        ORDER.with(|o| o.borrow_mut().push(self.0));
        self.1 = None;
    }
}

#[test]
fn g4_graveyard_destruction_is_fifo_including_ownership_cascades() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");
        ORDER.with(|o| o.borrow_mut().clear());

        // Plain batch: queue order b, a, c.
        let a = Signal::new(Tag("a"));
        let b = Signal::new(Tag("b"));
        let c = Signal::new(Tag("c"));
        drop(b);
        drop(a);
        drop(c);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            ORDER.with(|o| o.borrow().clone()),
            vec!["b", "a", "c"],
            "the drain destroys in queue order, not slotmap order"
        );

        // Cascade: `owner`'s payload holds the only handle to `inner`, so
        // `inner` cannot be in the same batch — it must land in the next round,
        // strictly after its owner.
        ORDER.with(|o| o.borrow_mut().clear());
        let inner = Signal::new(Tag("inner"));
        // `Owner` is `!Send` (it holds a handle), so it needs the sanctioned
        // shared-payload escape hatch.
        let owner = Signal::new_shared_payload(Owner("owner", Some(inner)));
        let tail = Signal::new(Tag("tail"));
        drop(owner);
        drop(tail);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            ORDER.with(|o| o.borrow().clone()),
            vec!["owner", "tail", "inner"],
            "the whole first batch retires before the cascade it produced — a \
             payload's owned cell is never destroyed ahead of its owner"
        );
        assert_eq!(settled(), (0, 0), "no residue");
    });
}

// =========================================================================
// G5 — a derived that disposes ITSELF from inside its own recompute survives.
// =========================================================================
//
// The nastiest self-reference the public API allows: stash the derived's only
// handle where its own closure can reach it, then — mid-flush, mid-recompute,
// with the computation on `Graph::tracking_stack` — release the handle and force
// the reclaim. That deletes the running computation out from under
// `run_computation` and then keeps reading signals, so every key-based site on
// the path (`record_read`, `enqueue_write`, `write_derived_memoized`, the
// `PopOnDrop` guard, the ranked-loop cursor) is exercised against a removed
// `ComputationKey` in one go.
//
// It holds: no panic, no stranded cell, no stranded computation.

thread_local! {
    static SELF_HANDLE: RefCell<Option<ReadSignal<i32>>> = const { RefCell::new(None) };
}

#[test]
fn g5_a_derived_disposing_itself_mid_recompute_is_clean() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");

        let src = Signal::new(1_i32);
        let other = Signal::new(100_i32);
        let observed = Rc::new(Cell::new(0_i32));

        let d = {
            let src = src.clone();
            let other = other.clone();
            let observed = Rc::clone(&observed);
            derived(move || {
                let v = src.get();
                if v == 2 {
                    // Release our own only handle, then reclaim, while this
                    // very computation is running and on the tracking stack.
                    SELF_HANDLE.with(|c| *c.borrow_mut() = None);
                    SignalRuntime::drain_graveyard();
                    // …and keep reading afterwards: `record_read` must tolerate
                    // a tracking-stack top that no longer exists.
                    observed.set(other.get());
                }
                v * 10
            })
        };
        SELF_HANDLE.with(|c| *c.borrow_mut() = Some(d));

        src.set(2);
        let panic = catch_msg(SignalRuntime::flush);
        assert_eq!(panic, None, "self-disposal mid-recompute must not panic");
        assert_eq!(
            observed.get(),
            100,
            "the read AFTER self-disposal still returns the live value"
        );

        SELF_HANDLE.with(|c| *c.borrow_mut() = None);
        drop(src);
        drop(other);
        assert_eq!(settled(), (0, 0), "both halves retired, nothing stranded");
    });
}

// =========================================================================
// G6 — a weak upgraded from a computation body mid-flush, after the owner
//      died EARLIER IN THE SAME FLUSH, sees `None`.
// =========================================================================
//
// The cross-phase version of the resurrection attack. A dirty DERIVED runs in
// flush phase (2c) and kills the owner + drains — the exact interleaving
// `dispose_signal_cell`'s rustdoc calls out ("a graveyard drain inside a derived
// recompute, phase (2c)", graph.rs:1170-1172). A dirty EFFECT then runs in phase
// (2d) of the same flush and upgrades a weak to that cell. Phase order is
// structural, so this is deterministic rather than slot-order luck.
//
// If the upgrade returned `Some` here, the effect would read a cell deleted
// microseconds earlier in the same flush.

thread_local! {
    static WEAK_SLOT: RefCell<Option<WeakSignal<i32>>> = const { RefCell::new(None) };
    static OWNER_SLOT: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
}

#[test]
fn g6_weak_upgrade_from_a_later_flush_phase_sees_an_owner_killed_in_an_earlier_one() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");

        let trigger = Signal::new(0_i32);
        let target = Signal::new(42_i32);
        WEAK_SLOT.with(|c| *c.borrow_mut() = Some(target.downgrade()));
        OWNER_SLOT.with(|c| *c.borrow_mut() = Some(target));

        // Phase (2c): a derived kills the owner and drains, mid-flush.
        let killer = {
            let trigger = trigger.clone();
            derived(move || {
                if trigger.get() == 1 {
                    OWNER_SLOT.with(|c| *c.borrow_mut() = None);
                    SignalRuntime::drain_graveyard();
                }
                trigger.get()
            })
        };
        // Phase (2d): an effect upgrades the weak.
        let seen = Rc::new(Cell::new(0_i32));
        let watcher = {
            let trigger = trigger.clone();
            let seen = Rc::clone(&seen);
            guarded_effect(move || {
                let _ = trigger.get();
                let v = WEAK_SLOT
                    .with(|c| c.borrow().as_ref().and_then(WeakSignal::upgrade))
                    // `s` is a temporary upgraded from a weak whose cell may have been
                    // reclaimed earlier in THIS flush; a dep edge onto it is the very
                    // dangling-read hazard under test, and would widen this effect's
                    // trigger set beyond `trigger`.
                    // PEEK-IN-SCOPE-OK: an upgraded-weak temporary must never be subscribed to.
                    .map(|s| s.peek())
                    .unwrap_or(-1);
                seen.set(v);
            })
        };
        SignalRuntime::flush();
        assert_eq!(seen.get(), 42, "precondition: the weak reads while owned");

        trigger.set(1);
        let panic = catch_msg(SignalRuntime::flush);
        assert_eq!(panic, None, "mid-flush reclaim must not panic the flush");
        assert_eq!(
            seen.get(),
            -1,
            "the effect's upgrade must refuse a cell reclaimed earlier in this \
             same flush — never a dangling read"
        );

        WEAK_SLOT.with(|c| *c.borrow_mut() = None);
        drop(killer);
        drop(watcher);
        drop(trigger);
        assert_eq!(settled(), (0, 0), "no residue");
    });
}

// =========================================================================
// G7 — reclaiming ONE dep of a multi-dep subscriber preserves its owed run.
// =========================================================================
//
// `dispose_signal_cell` re-settles every subscriber's dirty bit
// (graph.rs:1194-1212) with `has_live_dep && (comp.dirty || still_dirty)`. The
// hazard the source comment names is the over-clear: a reclaim landing mid-flush
// reads every surviving dep's SIGNAL bit as clean (phase (2b) already drained
// them) and would write `false` over a `true` a LIVE dep set — silently and
// permanently, with `has_pending()` reporting `false` so no host wake repairs it.
//
// This pins the fix from the dangerous side: a subscriber dirtied by BOTH a
// doomed dep and a surviving one must still owe its run after the reclaim, and
// `has_pending()` must still say so.

#[test]
fn g7_reclaiming_one_dep_does_not_cancel_a_run_a_surviving_dep_still_owes() {
    on_main(|| {
        assert_eq!(settled(), (0, 0), "clean baseline");

        let live = Signal::new(0_i32);
        let doomed = Signal::new(0_i32);
        let doomed_weak = doomed.downgrade();
        let runs = Rc::new(Cell::new(0_u32));

        // The effect subscribes to `doomed` WITHOUT co-owning it (through the
        // weak), so the reclaim below is actually reachable.
        let watcher = {
            let live = live.clone();
            let doomed_weak = doomed_weak.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = live.get();
                if let Some(d) = doomed_weak.upgrade() {
                    let _ = d.get();
                }
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        let settled_runs = runs.get();

        // Both deps written, neither flushed — then the doomed one is reclaimed.
        doomed.set(5);
        live.set(1);
        drop(doomed);
        SignalRuntime::drain_graveyard();

        assert!(
            SignalRuntime::has_pending(),
            "the surviving dep's write still owes this effect a run — the \
             reclaim must not clear the bit"
        );
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            settled_runs + 1,
            "…and the flush actually delivers it, exactly once"
        );
        assert!(!SignalRuntime::has_pending(), "then quiescent");

        drop(watcher);
        drop(live);
        assert_eq!(settled(), (0, 0), "no residue");
    });
}
