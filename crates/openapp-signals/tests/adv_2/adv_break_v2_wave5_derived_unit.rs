//! ADVERSARIAL BREAK-IT suite, WAVE 5 — **the "a derived is an indivisible UNIT
//! owned by its handle" ownership change** (fix `8a19219ef`) and the
//! `scope.rs::SignalScope::drop` internals it rewrote (branch `sv2-wave5`).
//!
//! Waves 1-4 found 36 defects; a hardening campaign then landed five fixes.
//! `8a19219ef` closed wave 1's F-B ("a derived orphaned by scope teardown reads
//! silently stale") by making `SignalScope::drop` **SKIP** a `Derived` whose
//! output cell is still present, and — in the same commit, as its N4 half —
//! by making `run_computation` **PUSH the computation's registration-time
//! owning scope** for the duration of every run. This file attacks the
//! resulting teardown logic for incomplete closure, displacement and new
//! hazards.
//!
//! # The claims under attack, quoted from the crate's own text
//!
//! 1. `scope.rs` (`SignalScope` rustdoc, and `graph.rs::ScopeCell::computations`):
//!    *"An effect is scope-owned … the scope IS its lifetime"*, and `effect.rs`:
//!    *"it registers into the currently-active `SignalScope`, so when that scope
//!    drops the effect is swept and unsubscribed — **leak-safe by
//!    construction**."*
//! 2. `graph.rs:1170-1185` (the N4 scope push): *"Ownership decided by which run
//!    happened to execute the line, and the flush-run copies escaped their
//!    logical owner's teardown permanently (the BUG #06 leak class). **Pinning
//!    the owner here makes it deterministic and reachable by the sweep.**"*
//!    ARCH §4.3 restates it: *"Ownership is a property of the source site, not
//!    of which run happened to execute it."*
//! 3. `EffectHandle::persist` rustdoc, `effect.rs`: *"On a plain `effect` handle,
//!    `persist` simply hands sole ownership to the active scope (the effect is
//!    still swept when that scope drops) — equivalent to never having held the
//!    guard."*
//! 4. `leak_sentinel.rs` module doc: the sentinel exists to make *"a `Signal` /
//!    `effect` minted on a path that runs more than once per process — per
//!    widget, per URL, per turn, per window, per rebuild — and then **lost track
//!    of** … observable at its source"*, and it therefore **excludes** *"mints
//!    into an explicit `SignalScope`"* because such a mint *"has a declared,
//!    reviewable owner."*
//!
//! # What wave 5 found — ONE root cause, four broken promises
//!
//! The F-B fix created the first shape in this runtime where a **live
//! computation's pinned owner scope is already DEAD**: a `derived` now outlives
//! the `SignalScope` it was registered in (that is the whole point of the fix),
//! and `run_computation` pushes that dead `ScopeKey` onto `Graph::scope_stack`
//! for every later flush-driven re-run. `current_or_default_scope_key`
//! (`scope.rs:318`) reads the stack top and returns it **without checking that
//! the scope still exists**, and both registration paths then swallow the
//! failure silently — `derived.rs:261` and `effect.rs:257` are
//! `if let Some(sc) = g.scopes.get_mut(scope) { sc.computations.push(key) }`,
//! so when the resolved scope is gone the computation is registered in the
//! graph and recorded in **NO sweep list at all**.
//!
//! * `w1` — a `derived` that outlived its scope mints one **immortal**
//!   computation per flush-driven re-run. 64 writes ⇒ 64 permanently
//!   unreachable effect cells, still there after the derived unit itself is
//!   fully retired. Claims 1-3 all break at once: not scope-owned (the scope is
//!   gone), not handle-owned (`persist` is the sanctioned way to drop the
//!   handle), not reachable by any sweep. This is the BUG #06 leak class the
//!   N4 half of the same commit says it retired — displaced, not killed, and
//!   made worse: the old flush-run copies at least landed in the default scope,
//!   which `SignalRuntime::scope_count()` can see and the sentinel warns about.
//! * `w2` — the live consequence. A derived the application has **destroyed**
//!   (last handle dropped, pair reclaimed) leaves behind effects that keep
//!   running user code on every later write — work per write grows linearly in
//!   the number of re-runs the derived ever did — and keep their captured
//!   `Signal` handles alive, so `WeakSignal::upgrade()` still succeeds on a
//!   cell whose every visible owner is gone.
//! * `w3` — the crate's own diagnostic for exactly this leak class is silent.
//!   `leak_sentinel.rs:410` filters to the DEFAULT scope only, on the stated
//!   premise that an explicit-scope mint "has a declared, reviewable owner".
//!   Here the declared owner was dropped before the mint happened. The
//!   byte-identical `effect(..).persist()` that resolves to the default scope
//!   warns loudly; this one adds no row.
//! * `w4` — the defect is **not** confined to `derived`. The same dead pinned
//!   owner is reachable with no derived anywhere: an effect that drops the
//!   `SignalScope` owning it (from inside its own body) and then registers a
//!   follow-up effect leaks that follow-up permanently. This constrains where
//!   the fix belongs — `current_or_default_scope_key` / the two registration
//!   sites, not the `derived` path.
//!
//! # What HELD — eleven green pins
//!
//! The core of the F-B fix is sound and I could not break it. `g1`-`g11` pin:
//! unit reclaim in all three scope/handle orders (including with no drain in
//! between), an orphan derived over a signal minted in the same dead scope,
//! cross-referencing deriveds in nested scopes, the effect/derived asymmetry,
//! `ScopeKey` slot reuse (no ABA against a still-held `ScopeId`), a panicking
//! derived payload `Drop` mid-drain, a scope dropped from inside an effect it
//! owns during a live flush, the documented `SignalScope::run` escape hatch,
//! an effect holding the derived's last handle, ARCH §4.3's "a pre-drop write
//! delivers on the recovery flush", and a three-deep nested scope teardown
//! chain driven through `SignalScope::drop`'s stashed-cell re-entrancy. The
//! `ScopeCell::signals` loop the source calls "DEAD IN V2" (`scope.rs:172`) is
//! genuinely dead — nothing in the crate pushes into it, and `g2` pins
//! behaviourally that a scope drop reclaims exactly zero cells.
//!
//! Deliberately NOT re-reported (waves 1-4 own them): the orphaned-derived
//! stale read itself, the registration panic leak, the nested-flush cycle-cap
//! defeat, the writable derived output, `ScopeCell::computations` growth, the
//! non-atomic derived-pair dispose, the uncapped drain, `has_pending()`'s
//! blindness to the graveyard, and the widget-subscription index's missing
//! owner dimension.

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
    current_scope, derived, effect, leak_sentinel, ReadSignal, ReflexiveEq, ScopeId, Signal,
    SignalRuntime, SignalScope, WeakSignal,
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

/// Run `f` with the panic hook muted; `true` if it panicked.
fn expect_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

/// Build a `derived` inside a `SignalScope` that is dropped immediately —
/// THE shape the F-B fix exists to make safe (`derived`'s rustdoc: "mint a
/// `derived` in a transient scope, keep the handle in longer-lived state, and
/// it keeps working after the next diff tears the scope down"). `body` runs on
/// every recompute.
fn orphaned_derived<F>(body: F) -> ReadSignal<i32>
where
    F: Fn() -> i32 + 'static,
{
    let scope = SignalScope::new();
    scope.run(move || derived(body))
    // `scope` drops here; under `8a19219ef` the derived survives it.
}

// #########################################################################
// RED WITNESSES
// #########################################################################

// =========================================================================
// W1 — a computation minted by an orphaned derived must not be immortal.
// =========================================================================
//
// MECHANISM. `8a19219ef` made two changes that compose into a leak:
//
//   (a) `scope.rs:288-299` — `SignalScope::drop` now SKIPS a `Derived` whose
//       output cell is still present, so a derived legitimately outlives the
//       scope it was registered in.
//   (b) `graph.rs:1184-1185` — `run_computation` pushes that derived's
//       REGISTRATION-TIME `ComputationCell::scope` onto `Graph::scope_stack`
//       for the duration of every run.
//
// After (a) that pinned `ScopeKey` can name a scope that no longer exists.
// `current_or_default_scope_key` (`scope.rs:318-331`) returns the stack top
// verbatim — it never checks `g.scopes.contains_key(..)` — so a `Signal::new`
// / `derived` / `effect` minted from the orphan's body resolves to a DEAD
// scope. Both registration paths then swallow that silently:
//
//     // effect.rs:257 (and, identically, derived.rs:261)
//     if let Some(sc) = g.scopes.get_mut(scope) { sc.computations.push(key); }
//
// `get_mut` yields `None`, the `push` is skipped, and the computation lands in
// the graph recorded in NO scope's sweep list. For a `derived` that is
// survivable — the handle owns the unit. For an `effect` it is terminal: an
// effect has no mandatory handle-side owner (that asymmetry is the fix's own
// doctrine), and `EffectHandle::persist()` — documented as "hands sole
// ownership to the active scope (the effect is still swept when that scope
// drops)" — hands it to a scope that was swept before the effect existed.
//
// This is the BUG #06 leak class that the N4 half of THIS SAME COMMIT says it
// retired ("the flush-run copies escaped their logical owner's teardown
// permanently … pinning the owner here makes it deterministic and reachable by
// the sweep"). It is displaced, not killed — and made harder to see: the old
// flush-run copies landed in the default scope, which at least exists, is
// counted by `scope_count()`, and is what the leak sentinel watches.
//
// THREE CONTROLS, each a one-token edit away from the failing arm:
//   A. keep the scope ALIVE across the writes  -> every effect is swept.
//   B. mint a `Signal` instead of an `effect`  -> handle-owned, reclaimed.
//   C. wrap the mint in `SignalScope::run`     -> the documented override
//      re-homes it into a live scope, which then sweeps it.
// All three settle to (0, 0). Only the orphan+effect combination leaks.
#[test]
fn w1_a_computation_minted_by_an_orphaned_derived_must_not_be_immortal() {
    on_main(|| {
        const WRITES: i32 = 64;

        // ---- CONTROL A: identical body, scope kept ALIVE. -----------------
        let (a0, ac0) = settled();
        {
            let src = Signal::new(0_i32);
            let scope = SignalScope::new();
            let d = scope.run({
                let src = src.clone();
                move || {
                    derived(move || {
                        let v = src.get();
                        if v > 0 {
                            effect(|| {});
                        }
                        v
                    })
                }
            });
            for i in 1..=WRITES {
                src.set(i);
                SignalRuntime::flush();
            }
            drop(d);
            drop(scope);
        }
        let (a1, ac1) = settled();
        assert_eq!(
            (a1 - a0, ac1 - ac0),
            (0, 0),
            "CONTROL A BROKEN — with the registering scope still alive, the \
             {WRITES} persisted effects minted by the derived's re-runs must \
             all be swept by that scope's teardown. Got (+{} signals, +{} \
             computations).",
            a1 - a0,
            ac1 - ac0
        );

        // ---- CONTROL B: orphaned derived, but it mints a SIGNAL. ----------
        let (b0, bc0) = settled();
        {
            let src = Signal::new(0_i32);
            let d = orphaned_derived({
                let src = src.clone();
                move || {
                    let v = src.get();
                    if v > 0 {
                        let _tmp = Signal::new(v);
                    }
                    v
                }
            });
            for i in 1..=WRITES {
                src.set(i);
                SignalRuntime::flush();
            }
            drop(d);
        }
        let (b1, bc1) = settled();
        assert_eq!(
            (b1 - b0, bc1 - bc0),
            (0, 0),
            "CONTROL B BROKEN — a `Signal` minted from an orphaned derived's \
             body is HANDLE-owned, so dropping it must reclaim it regardless of \
             which scope it resolved to. Got (+{} signals, +{} computations).",
            b1 - b0,
            bc1 - bc0
        );

        // ---- CONTROL C: the documented `SignalScope::run` override. -------
        let (c0, cc0) = settled();
        {
            let src = Signal::new(0_i32);
            let host: Rc<RefCell<Option<SignalScope>>> =
                Rc::new(RefCell::new(Some(SignalScope::new())));
            let d = orphaned_derived({
                let src = src.clone();
                let host = Rc::clone(&host);
                move || {
                    let v = src.get();
                    if v > 0 {
                        let h = host.borrow();
                        h.as_ref().expect("host scope alive").run(|| effect(|| {}));
                    }
                    v
                }
            });
            for i in 1..=WRITES {
                src.set(i);
                SignalRuntime::flush();
            }
            drop(d);
            host.borrow_mut().take();
        }
        let (c1, cc1) = settled();
        assert_eq!(
            (c1 - c0, cc1 - cc0),
            (0, 0),
            "CONTROL C BROKEN — `current_or_default_scope_key`'s documented \
             precedence rule says an explicit `SignalScope::run` entered inside \
             a computation body WINS over the pinned owner, so these effects \
             must be swept by the host scope. Got (+{} signals, +{} \
             computations).",
            c1 - c0,
            cc1 - cc0
        );

        // ---- THE ARM: orphaned derived + `effect(..).persist()`. ----------
        let (d0, dc0) = settled();
        let live_after_writes;
        {
            let src = Signal::new(0_i32);
            let d = orphaned_derived({
                let src = src.clone();
                move || {
                    let v = src.get();
                    if v > 0 {
                        effect(|| {});
                    }
                    v
                }
            });
            for i in 1..=WRITES {
                src.set(i);
                SignalRuntime::flush();
            }
            assert_eq!(
                d.peek(),
                WRITES,
                "precondition: the orphaned derived must still be tracking \
                 (that IS the F-B fix)"
            );
            live_after_writes = SignalRuntime::computation_count() - dc0;
            drop(d);
        }
        // Everything the test built is now dropped: no `Signal`, no
        // `ReadSignal`, no `EffectHandle`, no `SignalScope`. Nothing in the
        // process can reach anything minted above.
        let (d1, dc1) = settled();
        let leaked = dc1 - dc0;
        assert_eq!(
            (d1 - d0, leaked),
            (0, 0),
            "IMMORTAL COMPUTATIONS. A `derived` registered in a `SignalScope` \
             that was then dropped keeps running (correctly — that is fix \
             `8a19219ef`), and every flush-driven re-run of its body registered \
             one `effect(..).persist()`. After {WRITES} writes the graph held \
             +{live_after_writes} computations; after the derived's LAST HANDLE \
             dropped and the graveyard drained it still holds +{leaked} \
             computations and +{} signal cells, with every handle in this test \
             gone.\n\
             \n\
             MECHANISM. `run_computation` (graph.rs:1184-1185) pushes the \
             derived's registration-time `ComputationCell::scope` for every \
             run; after the F-B skip (scope.rs:288-299) that key can name a \
             scope that no longer exists. `current_or_default_scope_key` \
             (scope.rs:318-331) returns the stack top without checking \
             `g.scopes.contains_key`, and `effect.rs:257`'s \
             `if let Some(sc) = g.scopes.get_mut(scope)` then silently skips \
             the sweep-list push. The effect is registered in the graph and \
             listed in NO scope — unreachable by `SignalScope::drop` (its \
             owner was swept before the effect existed), unreachable by \
             `EffectHandle` (`persist()` is the sanctioned way to give the \
             handle up), unreachable by the graveyard (effects have no cell to \
             own them). CONTROLS A/B/C above all settle to (0,0).\n\
             \n\
             CONSEQUENCE. This is the BUG #06 leak class that the N4 half of \
             this same commit claims to retire (\"the flush-run copies escaped \
             their logical owner's teardown permanently … pinning the owner \
             here makes it deterministic and reachable by the sweep\"). It is \
             DISPLACED, not closed, and made less visible: the pre-fix copies \
             landed in the DEFAULT scope, which exists, is counted by \
             `scope_count()`, and is exactly what the leak sentinel watches. \
             The shape is the one `derived`'s own rustdoc recommends — mint a \
             derived in a per-row/per-build scope, keep the handle in \
             longer-lived state — so the growth is per rebuild x per write, \
             for the life of the process.\n\
             \n\
             SUGGESTED FIX (AMENDED, open-ledger card 7 — the original text \
             named a destination that CANNOT deliver what this witness asserts, \
             which is the defect `adv_break_v2_wave6_meta.rs::w3` reports). It \
             read \"have `current_or_default_scope_key` fall through to the \
             thread-local default scope when the stack top no longer resolves\". \
             That destination is NEVER DISPOSED — `Signal::new`'s own rustdoc \
             says so — so re-homing the mint there makes the leak VISIBLE (a \
             `scope_count()`-tracked owner, a leak-sentinel row) without making \
             it RECLAIMABLE, and this witness asserts a return to BASELINE CELL \
             COUNTS. What actually shipped, and what greens this witness, is \
             the total-write repair: `enrol_computation_in_scope` REPORTS the \
             miss instead of swallowing it, and each caller answers for its own \
             kind — a `derived` is unit-owned by its handle and survives \
             un-enrolled, while an effect's only other owner is its \
             `EffectHandle`, so `EffectHandle::persist` refuses to hand sole \
             ownership to a scope that cannot take it and disposes the effect \
             instead. Better still, and complementary: when `SignalScope::drop` \
             SKIPS a derived, RE-HOME that \
             `ComputationCell::scope` to the default scope in the same pass, so \
             a skipped derived never carries a dangling owner at all. Either \
             way, turn the two `if let Some(sc) = …` silent skips \
             (derived.rs:261, effect.rs:257) into an assertion that the \
             resolved scope exists.",
            d1 - d0
        );
    });
}

// =========================================================================
// W2 — a DESTROYED derived must not keep running side effects, and must not
//      keep its captures alive.
// =========================================================================
//
// The count in `w1` is the memory half. This is the behavioural half, and it
// is the worse one for a GUI: the effects stranded by the dead pinned owner
// are not inert cells, they are live subscribers.
//
// The derived here is destroyed outright — last `ReadSignal` handle dropped,
// pair reclaimed by the graveyard, `derived_count()` back to zero. ARCH §4.3
// states what that must mean: "dropping the LAST handle queues both, and the
// next graveyard drain reclaims the cell and disposes the computation together
// — **the closure never runs again, and the dep handles it captured are
// released**."
//
// It does not hold transitively. The effects the closure registered on each
// re-run outlive it, keep their subscriptions to the shared source, and keep
// their own captured `Signal` handles — so
//
//   * writing the source after the derived is destroyed still runs user code,
//     once per stranded effect. Work per write grows linearly in the number of
//     re-runs the derived ever performed (this test measures the triangular
//     1,3,6,10,15,21 growth on the way in), and
//   * `WeakSignal::upgrade()` still returns `Some` for a cell whose every
//     visible owner is gone — the framework's documented "hold a `WeakSignal`
//     in any registry that must not extend the derived's life" escape hatch
//     silently stops working.
//
// CONTROL: the identical graph with the registering scope kept alive. There
// dropping the scope stops every stranded effect and releases the pinned cell,
// which is what makes this an ownership defect and not a property of `persist`.
#[test]
fn w2_a_destroyed_derived_must_not_keep_running_side_effects() {
    on_main(|| {
        // ---- CONTROL: same graph, scope alive, swept on drop. -------------
        {
            let fires = Rc::new(Cell::new(0_u32));
            let src = Signal::new(0_i32);
            let pinned = Signal::new(7_i32);
            let weak: WeakSignal<i32> = pinned.downgrade();
            {
                let scope = SignalScope::new();
                let d = scope.run({
                    let (src, fires, pinned) = (src.clone(), Rc::clone(&fires), pinned.clone());
                    move || {
                        derived(move || {
                            let v = src.get();
                            if v > 0 {
                                let (src, fires, pinned) =
                                    (src.clone(), Rc::clone(&fires), pinned.clone());
                                effect(move || {
                                    let _ = src.get();
                                    // This effect exists to OWN a `pinned` handle — the
                                    // `weak.upgrade()` probe measures that ownership — not
                                    // to depend on the cell. Its dep set must stay exactly
                                    // `{src}` so the measured fire growth is attributable
                                    // to `src` writes alone.
                                    // PEEK-IN-SCOPE-OK: the effect must own `pinned`, not subscribe to it.
                                    let _ = pinned.peek();
                                    fires.set(fires.get() + 1);
                                });
                            }
                            v
                        })
                    }
                });
                for i in 1..=6 {
                    src.set(i);
                    SignalRuntime::flush();
                }
                drop(d);
            }
            drop(pinned);
            SignalRuntime::drain_graveyard();
            let before = fires.get();
            src.set(99);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                before,
                "CONTROL BROKEN — with the registering scope alive, its \
                 teardown must sweep every effect the derived's body \
                 registered; none may fire afterwards."
            );
            assert!(
                weak.upgrade().is_none(),
                "CONTROL BROKEN — the swept effects must release the `Signal` \
                 handles they captured, so the pinned cell is reclaimed."
            );
        }

        // ---- THE ARM: the registering scope is dropped at build time. -----
        let fires = Rc::new(Cell::new(0_u32));
        let src = Signal::new(0_i32);
        let growth: Vec<u32>;
        let weak: WeakSignal<i32>;
        {
            let pinned = Signal::new(7_i32);
            weak = pinned.downgrade();
            let d = orphaned_derived({
                let (src, fires, pinned) = (src.clone(), Rc::clone(&fires), pinned.clone());
                move || {
                    let v = src.get();
                    if v > 0 {
                        let (src, fires, pinned) = (src.clone(), Rc::clone(&fires), pinned.clone());
                        effect(move || {
                            let _ = src.get();
                            // This effect exists to OWN a `pinned` handle — the
                            // `weak.upgrade()` probe measures that ownership — not to depend
                            // on the cell. Its dep set must stay exactly `{src}` so the
                            // measured triangular fire growth is attributable to `src`
                            // writes alone.
                            // PEEK-IN-SCOPE-OK: the effect must own `pinned`, not subscribe to it.
                            let _ = pinned.peek();
                            fires.set(fires.get() + 1);
                        });
                    }
                    v
                }
            });
            let mut g = Vec::new();
            for i in 1..=6 {
                src.set(i);
                SignalRuntime::flush();
                g.push(fires.get());
            }
            growth = g;
            drop(d); // DESTROY the derived unit
            drop(pinned); // …and the only visible owner of the pinned cell
        }
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::derived_count(),
            0,
            "precondition: the derived unit itself must be fully retired"
        );

        let before = fires.get();
        src.set(99);
        SignalRuntime::flush();
        let after = fires.get();

        assert_eq!(
            (after - before, weak.upgrade().is_some()),
            (0, false),
            "A DESTROYED DERIVED IS STILL RUNNING USER CODE. The derived was \
             registered in a `SignalScope` that was dropped at build time, so \
             (per fix `8a19219ef`) it kept tracking; each of its 6 \
             flush-driven re-runs registered one `effect(..).persist()`. The \
             cumulative fire counts on the way in were {growth:?} — triangular, \
             i.e. every write re-runs every effect stranded by every earlier \
             write. The derived's last handle has now dropped and \
             `derived_count()` is 0, yet ONE more write to the source fired {} \
             stranded effects, and `WeakSignal::upgrade()` still returns \
             {:?} for a cell whose only remaining owners are those effects' \
             closures.\n\
             \n\
             MECHANISM (same root cause as `w1`). The effects were homed in the \
             derived's pinned registration scope (`graph.rs:1184-1185`), which \
             `SignalScope::drop` had already swept, so `effect.rs:257`'s \
             `if let Some(sc) = g.scopes.get_mut(scope)` skipped the sweep-list \
             push and nothing owns them.\n\
             \n\
             CONSEQUENCE. ARCH §4.3 promises of the unit: \"the closure never \
             runs again, and the dep handles it captured are released\". \
             Neither holds transitively. In the per-row shape `derived`'s \
             rustdoc recommends, a destroyed row keeps executing its side \
             effects — persistence, IPC, `openapp-net` requests — forever, \
             with per-write cost growing linearly in the row's lifetime edit \
             count, and `WeakSignal`, the documented way to hold a \
             non-extending reference, silently stops reporting death. The \
             CONTROL above (scope alive) stops both.\n\
             \n\
             SUGGESTED FIX (AMENDED — see `w1`). As `w1`: make a dead pinned \
             owner unrepresentable. NOT by re-homing to the never-disposed \
             default scope, which cannot deliver reclamation; by the \
             total-write repair on `enrol_computation_in_scope` plus \
             `EffectHandle::persist` refusing a dead owner, or by re-homing a \
             skipped derived's \
             `ComputationCell::scope` inside `SignalScope::drop`. Retiring a \
             derived unit should additionally dispose the computations \
             registered from its body that no live scope claims.",
            after - before,
            weak.upgrade().map(|s| s.peek())
        );
    });
}

// =========================================================================
// W3 — the leak sentinel must not exclude a mint whose "declared owner" is
//      already gone.
// =========================================================================
//
// `leak_sentinel.rs`'s module doc names its whole purpose: the framework's
// leak class is "a `Signal` / `effect` minted on a path that runs more than
// once per process — per widget, per URL, per turn, per window, per rebuild —
// and then *lost track of*. This module makes that class *observable at its
// source*." The `w1`/`w2` shape is precisely that, at its most literal (per
// rebuild AND per write).
//
// It records nothing. `leak_sentinel.rs:405-413`:
//
//     // Only mints resolving to the DEFAULT scope are this diagnostic's
//     // business; a mint inside an explicit user scope has a declared owner.
//     let is_default = with_runtime(|rt| *rt.default_scope.borrow() == Some(scope));
//     if !is_default { return; }
//
// The exclusion's stated premise — "has a declared, reviewable owner" — is
// false here: the declared owner was dropped BEFORE the mint ran. The filter
// tests scope IDENTITY, never scope EXISTENCE, so the one mint shape with no
// owner at all is the one shape it refuses to look at.
//
// The assertion is deliberately a disjunction, so that EITHER sound repair
// greens it: warn about the mint, or make it reclaimable. Today neither holds.
//
// CONTROL (asserted first, as a precondition): the byte-identical
// `effect(..).persist()` resolved to the default scope crosses the threshold
// and produces the loud warning. Same sentinel, same threshold, same call
// shape — the only difference is whether the resolved scope still exists.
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
fn w3_the_leak_sentinel_must_not_ignore_a_mint_into_a_dropped_scope() {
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
        leak_sentinel::set_threshold_for_test(3);

        // ---- CONTROL: default-scope `effect(..).persist()` warns. ---------
        leak_sentinel::begin_capture_for_test();
        for _ in 0..10 {
            effect(|| {});
        }
        let control = leak_sentinel::take_captured_warnings_for_test();
        assert!(
            !control.is_empty(),
            "CONTROL BROKEN — 10 `effect(..).persist()` calls from one site \
             resolving to the never-disposed default scope must cross the \
             threshold (3) and emit the once-per-site sentinel warning. Got \
             none, so the sentinel is not armed and the arm below proves \
             nothing."
        );

        // ---- THE ARM: the same call shape, into a DROPPED scope. ----------
        let (base_s, base_c) = settled();
        leak_sentinel::begin_capture_for_test();
        {
            let src = Signal::new(0_i32);
            let d = orphaned_derived({
                let src = src.clone();
                move || {
                    let v = src.get();
                    if v > 0 {
                        effect(|| {});
                    }
                    v
                }
            });
            for i in 1..=10 {
                src.set(i);
                SignalRuntime::flush();
            }
            drop(d);
        }
        let warnings = leak_sentinel::take_captured_warnings_for_test();
        let (after_s, after_c) = settled();
        let retired = (after_s - base_s, after_c - base_c) == (0, 0);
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

        assert!(
            !warnings.is_empty() || retired,
            "SILENT LEAK. 10 flush-driven re-runs of a derived whose \
             registering `SignalScope` is already dropped each registered one \
             `effect(..).persist()`. Afterwards the graph still holds +{} \
             computations and +{} signal cells with no handle anywhere in the \
             process, and the leak sentinel captured {} warnings — the \
             CONTROL, the byte-identical call resolving to the default scope, \
             captured {}.\n\
             \n\
             MECHANISM. `leak_sentinel.rs:410` filters on scope IDENTITY \
             (`*rt.default_scope.borrow() == Some(scope)`) and returns early \
             for everything else, on the stated premise that \"a mint inside \
             an explicit user scope has a declared owner\". Since fix \
             `8a19219ef` a running computation's pinned owner \
             (`graph.rs:1184-1185`) can name a scope `SignalScope::drop` \
             already removed, so that premise is false exactly where it \
             matters: the declared owner was swept before the mint executed. \
             The filter never asks whether the scope still EXISTS.\n\
             \n\
             CONSEQUENCE. The sentinel's own module doc says it exists to make \
             \"a `Signal` / `effect` minted on a path that runs more than once \
             per process — per widget, per URL, per turn, per window, per \
             rebuild — and then *lost track of*\" observable at its source. \
             This is that class, at its purest, and it is the one case the \
             sentinel is coded to skip. A framework consumer gets no `log::warn`, \
             no row in `site_table()`, and no `scope_count()` movement — nothing \
             to find it by short of a heap profiler.\n\
             \n\
             SUGGESTED FIX. Fixing the ownership (see `w1`) greens this \
             assertion via the `retired` branch. If the mint is instead left \
             where it is, widen the sentinel's filter from \"is the default \
             scope\" to \"is the default scope OR no longer resolves in \
             `g.scopes`\", and give the dropped-scope case its own message — \
             \"registered into a scope that had already been dropped\" is a \
             different bug report from \"registered into the default scope\".",
            after_c - base_c,
            after_s - base_s,
            warnings.len(),
            control.len()
        );
    });
}

// =========================================================================
// W4 — the dead pinned owner is reachable with NO derived involved.
// =========================================================================
//
// `w1`/`w2` arrive at the dead owner through the F-B skip. This arm shows the
// hazard belongs to the N4 scope push itself, so a repair confined to the
// `derived` path would not close it.
//
// `run_computation` pushes `ComputationCell::scope` for EVERY run of EVERY
// kind (`graph.rs:1184-1185`) and pops it only in `PopOnDrop`. Nothing
// re-validates the key in between — and `SignalScope::drop` does not touch
// `Graph::scope_stack`. So an effect that drops the scope owning it, from
// inside its own body, spends the rest of that body with a dangling owner on
// the stack; anything it registers after that point is homed in a scope that
// no longer exists. `g7` pins that the drop itself is safe (the running effect
// is swept mid-flight without a panic); what is NOT safe is minting afterwards.
//
// This shape is not exotic in a UI: an effect that reacts to a state change by
// tearing its own subtree down and then wiring up the replacement is the
// ordinary rebuild idiom (ARCH §12: "synchronous reactive-context disposal by
// dropping the old child `SignalScope`").
//
// CONTROL: the same effect that drops the same scope but registers its
// follow-up BEFORE the drop — one statement reordered — is swept normally.
#[test]
fn w4_a_mint_after_dropping_the_running_scope_must_still_have_an_owner() {
    on_main(|| {
        // ---- CONTROL: mint BEFORE dropping the owning scope. --------------
        let (c0, cc0) = settled();
        {
            let src = Signal::new(0_i32);
            let slot: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));
            let scope = SignalScope::new();
            scope.run({
                let (src, slot) = (src.clone(), Rc::clone(&slot));
                move || {
                    effect(move || {
                        if src.get() > 0 {
                            effect(|| {}); // mint FIRST
                            slot.borrow_mut().take(); // …then drop my scope
                        }
                    });
                }
            });
            *slot.borrow_mut() = Some(scope);
            src.set(1);
            SignalRuntime::flush();
            slot.borrow_mut().take();
        }
        let (c1, cc1) = settled();
        assert_eq!(
            (c1 - c0, cc1 - cc0),
            (0, 0),
            "CONTROL BROKEN — an `effect(..).persist()` registered while its \
             owning scope is still alive must be swept by that scope's \
             teardown. Got (+{} signals, +{} computations).",
            c1 - c0,
            cc1 - cc0
        );

        // ---- THE ARM: mint AFTER dropping the owning scope. ---------------
        let (a0, ac0) = settled();
        {
            let src = Signal::new(0_i32);
            let slot: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));
            let scope = SignalScope::new();
            scope.run({
                let (src, slot) = (src.clone(), Rc::clone(&slot));
                move || {
                    effect(move || {
                        if src.get() > 0 {
                            slot.borrow_mut().take(); // drop my scope FIRST
                            effect(|| {}); // …then mint into it
                        }
                    });
                }
            });
            *slot.borrow_mut() = Some(scope);
            src.set(1);
            SignalRuntime::flush();
        }
        let (a1, ac1) = settled();
        assert_eq!(
            (a1 - a0, ac1 - ac0),
            (0, 0),
            "IMMORTAL COMPUTATION, NO DERIVED INVOLVED. An effect dropped the \
             `SignalScope` that owns it (from inside its own body) and then \
             registered one `effect(..).persist()`. The outer effect was swept \
             correctly by that very drop; the follow-up survives forever — \
             +{} computations, +{} signal cells remain with every handle and \
             every scope in this test gone. Reordering the two statements \
             (CONTROL above) settles to (0, 0).\n\
             \n\
             MECHANISM. `run_computation` pushes `ComputationCell::scope` onto \
             `Graph::scope_stack` for the whole run (graph.rs:1184-1185) and \
             `SignalScope::drop` never touches that stack, so the rest of the \
             body executes with a dangling `ScopeKey` on top. \
             `current_or_default_scope_key` (scope.rs:318-331) returns it \
             unvalidated and `effect.rs:257`'s \
             `if let Some(sc) = g.scopes.get_mut(scope)` silently skips the \
             sweep-list push.\n\
             \n\
             CONSEQUENCE. This is the same defect as `w1` reached without any \
             `derived`, which is what makes it load-bearing for the FIX \
             LOCATION: a repair confined to the derived/orphan path (e.g. only \
             re-homing skipped deriveds in `SignalScope::drop`) leaves this arm \
             red. The shape is the ordinary rebuild idiom — ARCH §12 has the \
             framework itself doing \"synchronous reactive-context disposal by \
             dropping the old child `SignalScope`\" — so an effect that tears \
             down its own subtree and wires up the replacement leaks one \
             computation per rebuild.\n\
             \n\
             SUGGESTED FIX (AMENDED — see `w1`). Validate at the REGISTRATION \
             site, not by re-homing to the never-disposed default scope: the \
             two registration sites must report the miss rather than silently \
             skip, and each kind must answer for it — which is what \
             `enrol_computation_in_scope` returning a `bool` and \
             `EffectHandle::persist` refusing a dead owner now do.",
            ac1 - ac0,
            a1 - a0
        );
    });
}

// #########################################################################
// GREEN PINS — attacks that FAILED. These are the evidence the F-B fix is
// sound where it matters, and regression pins against re-tearing the unit.
// #########################################################################

// =========================================================================
// G1 — the unit is reclaimed in EVERY scope/handle drop order.
// =========================================================================
//
// The fix's central risk: a skip in a destructor that no other path picks up.
// Three orders, including the one with no drain between the handle drop and
// the scope drop — there the output cell is still IN the slotmap (the
// graveyard window), so the sweep's `g.signals.contains_key(out)` predicate
// says "present" and SKIPS, and the reclaim rests entirely on the graveyard
// back-link. All three settle to (0, 0): the fix converted the F-B staleness
// into a correctly-retired unit, not into a leak.
#[test]
fn g1_the_derived_unit_is_reclaimed_in_every_drop_order() {
    on_main(|| {
        // (a) scope first, then handle.
        let (s0, c0) = settled();
        {
            let src = Signal::new(0_i32);
            let d = orphaned_derived({
                let src = src.clone();
                move || src.get() + 1
            });
            let (mid_s, mid_c) = settled();
            assert_eq!(
                (mid_s - s0, mid_c - c0),
                (2, 1),
                "with the scope gone and the handle live, BOTH halves must \
                 still be present (source cell + output cell, one recompute)"
            );
            drop(d);
        }
        let (s1, c1) = settled();
        assert_eq!((s1 - s0, c1 - c0), (0, 0), "scope-then-handle must reclaim");

        // (b) handle first, then scope.
        let (s0, c0) = settled();
        {
            let src = Signal::new(0_i32);
            let scope = SignalScope::new();
            let d = scope.run({
                let src = src.clone();
                move || derived(move || src.get() + 2)
            });
            drop(d);
            SignalRuntime::drain_graveyard();
            drop(scope);
        }
        let (s1, c1) = settled();
        assert_eq!((s1 - s0, c1 - c0), (0, 0), "handle-then-scope must reclaim");

        // (c) handle, then scope, with NO drain in between (graveyard window).
        let (s0, c0) = settled();
        {
            let src = Signal::new(0_i32);
            let scope = SignalScope::new();
            let d = scope.run({
                let src = src.clone();
                move || derived(move || src.get() + 3)
            });
            drop(d); // TLS push only — the cell is still in the slotmap
            drop(scope); // sweep sees the cell PRESENT and skips the derived
        }
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (0, 0),
            "the graveyard window must not let the skip strand the pair"
        );
    });
}

// =========================================================================
// G2 — a scope drop reclaims exactly ZERO cells, and an orphan derived over
//      a signal minted in that same dead scope keeps tracking.
// =========================================================================
//
// `scope.rs:172` calls `ScopeCell::signals` "DEAD IN V2: no code path ever
// pushes into it" and then still iterates it and `remove`s from `g.signals`.
// The fixes added +126 lines to `scope.rs`, so the question is whether
// anything can now repopulate that vec — if it could, the sweep would silently
// reclaim cells the token model owns. Nothing does (`allocate_signal_cell`,
// signal.rs:1356, documents "V2: no scope registration"), and this pins it
// behaviourally from the outside: a signal minted INSIDE the scope survives its
// teardown with full read/write behaviour, and a derived whose only dep is that
// signal keeps recomputing after both are orphaned.
#[test]
fn g2_a_scope_drop_reclaims_no_signal_cell() {
    on_main(|| {
        let (s0, c0) = settled();
        let (src, d): (Signal<i32>, ReadSignal<i32>) = {
            let scope = SignalScope::new();
            scope.run(|| {
                let src = Signal::new(2_i32);
                let d = {
                    let src = src.clone();
                    derived(move || src.get() * 10)
                };
                (src, d)
            })
        };
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (2, 1),
            "the scope teardown must reclaim NOTHING: both cells ride handles"
        );
        assert_eq!(src.peek(), 2, "the scope-minted signal is still readable");
        src.set(7);
        SignalRuntime::flush();
        assert_eq!(
            d.peek(),
            70,
            "the orphan derived must still track a source minted in the SAME \
             dropped scope — its closure's captured handle keeps the dep alive"
        );
        drop(d);
        drop(src);
        let (s2, c2) = settled();
        assert_eq!(
            (s2 - s0, c2 - c0),
            (0, 0),
            "…and both retire on handle drop"
        );
    });
}

// =========================================================================
// G3 — nested scopes owning deriveds that reference each other's outputs.
// =========================================================================
//
// Outer scope owns `a` (over a source); inner scope owns `b` (over `a`'s
// output). Both scopes die at build time. The chain must keep converging, and
// dropping `a`'s handle must NOT reclaim `a` — `b`'s closure is a co-owner.
#[test]
fn g3_nested_scope_cross_referencing_deriveds_survive_and_cascade() {
    on_main(|| {
        let (s0, c0) = settled();
        let src = Signal::new(1_i32);
        let (a, b) = {
            let outer = SignalScope::new();
            outer.run(|| {
                let a = {
                    let src = src.clone();
                    derived(move || src.get() * 2)
                };
                let inner = SignalScope::new();
                let b = inner.run({
                    let a = a.clone();
                    move || derived(move || a.get() + 1)
                });
                (a, b)
            })
        };
        src.set(4);
        SignalRuntime::flush();
        assert_eq!(
            (a.peek(), b.peek()),
            (8, 9),
            "both scopes gone, chain intact"
        );

        let (s1, c1) = settled();
        drop(a);
        let (s2, c2) = settled();
        assert_eq!(
            (s2 - s1, c2 - c1),
            (0, 0),
            "dropping `a`'s handle must reclaim nothing — `b`'s recompute \
             closure holds a co-owning clone"
        );
        src.set(9);
        SignalRuntime::flush();
        assert_eq!(b.peek(), 19, "the co-owned upstream must still recompute");

        drop(b);
        drop(src);
        let (s3, c3) = settled();
        assert_eq!(
            (s3 - s0, c3 - c0),
            (0, 0),
            "dropping the downstream handle must cascade the whole chain"
        );
    });
}

// =========================================================================
// G4 — the derived/effect asymmetry holds: the scope still sweeps effects.
// =========================================================================
//
// The fix's doctrine is an asymmetry, and an asymmetry breaks in two
// directions. `g1`-`g3` pin the derived side; this pins that the effect side
// did NOT get skipped too. Three persisted effects, no handles retained, scope
// dropped: all three gone, none fires again.
#[test]
fn g4_the_scope_still_sweeps_every_effect_it_owns() {
    on_main(|| {
        let (s0, c0) = settled();
        let src = Signal::new(0_i32);
        let ran = Rc::new(Cell::new(0_u32));
        {
            let scope = SignalScope::new();
            scope.run({
                let (src, ran) = (src.clone(), Rc::clone(&ran));
                move || {
                    for _ in 0..3 {
                        let (src, ran) = (src.clone(), Rc::clone(&ran));
                        effect(move || {
                            ran.set(ran.get() + 1);
                            let _ = src.get();
                        });
                    }
                }
            });
            assert_eq!(ran.get(), 3, "each effect ran once at registration");
        }
        let before = ran.get();
        src.set(1);
        SignalRuntime::flush();
        assert_eq!(ran.get(), before, "a swept effect must never fire again");
        drop(src);
        let (s1, c1) = settled();
        assert_eq!((s1 - s0, c1 - c0), (0, 0), "and leave nothing behind");
    });
}

// =========================================================================
// G5 — `ScopeKey` slot reuse cannot make a fresh scope adopt an orphan.
// =========================================================================
//
// `current_scope()` hands out a `Copy + Send + Sync` `ScopeId`, and a dropped
// scope's slotmap slot is freed for reuse. If reuse were version-blind, the
// orphan derived's pinned owner would silently become the NEXT scope, whose
// teardown would then dispose a derived it never registered — re-opening F-B
// through the back door. `slotmap`'s key versioning prevents it: the observed
// ids differ (`2v1` vs `2v3` on this run), and a fresh scope taking the freed
// slot sweeps nothing of the orphan's.
#[test]
fn g5_scope_slot_reuse_does_not_adopt_an_orphaned_derived() {
    on_main(|| {
        let (s0, c0) = settled();
        let src = Signal::new(0_i32);
        let seen: Rc<RefCell<Vec<Option<ScopeId>>>> = Rc::new(RefCell::new(Vec::new()));
        let d = orphaned_derived({
            let (src, seen) = (src.clone(), Rc::clone(&seen));
            move || {
                seen.borrow_mut().push(current_scope());
                src.get()
            }
        });
        // A fresh scope very likely takes the freed slot.
        let fresh = SignalScope::new();
        let fresh_id = fresh.run(current_scope);
        src.set(3);
        SignalRuntime::flush();

        let pinned_owner = *seen.borrow().last().expect("the body ran");
        assert_ne!(
            pinned_owner, fresh_id,
            "a recycled scope SLOT must not compare equal to the orphan's \
             pinned owner — versioned slotmap keys are what stops the ABA"
        );

        drop(fresh);
        assert_eq!(
            d.peek(),
            3,
            "dropping the scope that reused the slot must not dispose the \
             orphan derived"
        );
        src.set(5);
        SignalRuntime::flush();
        assert_eq!(d.peek(), 5, "…and it must still be tracking afterwards");

        drop(d);
        drop(src);
        let (s1, c1) = settled();
        assert_eq!((s1 - s0, c1 - c0), (0, 0));
    });
}

// =========================================================================
// G6 — a panicking derived payload `Drop` mid-drain does not strand the
//      recompute.
// =========================================================================
//
// The property: a panicking payload `Drop` mid-drain must never leave a derived
// that no scope lists and no handle owns — a permanent zombie.
//
// REWRITTEN at the W4-WD-3 fix (`graph::dispose_derived_pair`). This pin was
// authored against the SPLIT reclaim: `dispose_signal_cell` then
// `dispose_computation`, two borrows with arbitrary user `Drop` running in
// between, so a panic there left "output cell gone, recompute alive" — the
// exact state the scope sweep's orphan backstop was written for — and the pin's
// precondition asserted that mid-reclaim state before checking that
// `BatchGuard`'s re-queued grave finished the job on the next drain.
//
// The blessed fix retires both halves under ONE graph borrow before either
// stash is dropped, so the window the precondition described no longer exists:
// a panic can only come from a stash `Drop`, i.e. after both slotmap removals.
// The pin is re-keyed to the STRONGER contract — the recompute is gone at the
// panic, not merely gone by the next drain — while keeping the original
// end-state assertion (nothing stranded, the re-queued grave's second pass is a
// clean idempotent no-op) intact and un-weakened.
#[derive(Clone)]
struct FusedPayload {
    tag: i32,
    fuse: Rc<Cell<bool>>,
}
impl PartialEq for FusedPayload {
    fn eq(&self, other: &Self) -> bool {
        self.tag == other.tag
    }
}
impl Eq for FusedPayload {}
impl ReflexiveEq for FusedPayload {}
impl Drop for FusedPayload {
    fn drop(&mut self) {
        if self.fuse.get() {
            self.fuse.set(false); // one-shot
            panic!("payload Drop exploded during reclaim");
        }
    }
}

#[test]
fn g6_a_panicking_payload_drop_does_not_strand_the_recompute() {
    on_main(|| {
        let (s0, c0) = settled();
        let fuse = Rc::new(Cell::new(false));
        let src = Signal::new(1_i32);
        let d = {
            let (src, fuse) = (src.clone(), Rc::clone(&fuse));
            derived(move || FusedPayload {
                tag: src.get(),
                fuse: Rc::clone(&fuse),
            })
        };
        SignalRuntime::flush();
        fuse.set(true);
        drop(d);
        assert!(
            expect_panic(SignalRuntime::drain_graveyard),
            "precondition: the payload's `Drop` must panic out of the drain"
        );
        // Post-fix (W4-WD-3): the pair left the slotmaps together, under one
        // borrow, BEFORE the payload stash was dropped — so the panic cannot
        // have interrupted the reclaim half-way.
        assert_eq!(
            SignalRuntime::computation_count() - c0,
            0,
            "the interrupted drain must leave NO recompute behind: \
             `dispose_derived_pair` removes the output cell and the recompute \
             under one `borrow_mut`, and only then drops the stashes, so the \
             panicking payload `Drop` fires after both removals. A `1` here is \
             the pre-fix split reclaim (`dispose_signal_cell` then \
             `dispose_computation`, with user code and a whole unwind possible \
             between them), which left a live recompute pointing at a dead \
             output cell until the next drain — and, per \
             `adv_break_v2_wave4_weak_drain.rs::w3`, let a re-entrant flush RUN \
             it against live app state in the meantime."
        );
        drop(src);
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (0, 0),
            "and the re-queued grave's second pass must be a clean idempotent \
             no-op, stranding nothing"
        );
    });
}

// =========================================================================
// G7 — a scope dropped from inside an effect that scope OWNS, mid-flush.
// =========================================================================
//
// `SignalScope::drop` takes its own `borrow_mut`, and it runs here while
// `run_computation` is mid-flight for one of the very computations it is
// sweeping. It removes the running effect's cell, stashes it, and drops it only
// after releasing the borrow — the `Rc` clone `run_computation` took keeps the
// closure alive under its own feet. No panic, no double-borrow, no zombie: the
// effect is disposed exactly once and never fires again.
#[test]
fn g7_a_scope_dropped_from_inside_its_own_effect_is_safe() {
    on_main(|| {
        let (s0, c0) = settled();
        let src = Signal::new(0_i32);
        let ran = Rc::new(Cell::new(0_u32));
        let slot: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));
        {
            let scope = SignalScope::new();
            scope.run({
                let (src, ran, slot) = (src.clone(), Rc::clone(&ran), Rc::clone(&slot));
                move || {
                    effect(move || {
                        ran.set(ran.get() + 1);
                        if src.get() > 0 {
                            slot.borrow_mut().take();
                        }
                    });
                }
            });
            *slot.borrow_mut() = Some(scope);
        }
        src.set(1);
        SignalRuntime::flush();
        let after_suicide = ran.get();
        assert!(
            slot.borrow().is_none(),
            "precondition: the effect dropped its own owning scope"
        );
        src.set(2);
        SignalRuntime::flush();
        assert_eq!(
            ran.get(),
            after_suicide,
            "the effect must be disposed by the very drop it triggered, and \
             must not run again"
        );
        drop(src);
        let (s1, c1) = settled();
        assert_eq!((s1 - s0, c1 - c0), (0, 0), "and must leave nothing behind");
    });
}

// =========================================================================
// G8 — the documented `SignalScope::run` override still wins inside an
//      orphaned derived's body.
// =========================================================================
//
// `current_or_default_scope_key`'s rustdoc: "An explicit `SignalScope::run`
// entered inside the body still wins (it pushes above)". The interesting case
// is when what it pushes above is a DANGLING pinned owner — the precedence
// must still hold, and it does: the mint is homed in the live host scope and
// swept by it. This is the only working workaround for `w1` today, which is
// why it is pinned.
#[test]
fn g8_an_explicit_scope_run_inside_an_orphan_body_wins() {
    on_main(|| {
        let (s0, c0) = settled();
        let src = Signal::new(0_i32);
        let ran = Rc::new(Cell::new(0_u32));
        let host: Rc<RefCell<Option<SignalScope>>> =
            Rc::new(RefCell::new(Some(SignalScope::new())));
        let d = orphaned_derived({
            let (src, ran, host) = (src.clone(), Rc::clone(&ran), Rc::clone(&host));
            move || {
                let v = src.get();
                if v > 0 {
                    let h = host.borrow();
                    let ran = Rc::clone(&ran);
                    h.as_ref().expect("host alive").run(move || {
                        effect(move || {
                            ran.set(ran.get() + 1);
                        });
                    });
                }
                v
            }
        });
        for i in 1..=4 {
            src.set(i);
            SignalRuntime::flush();
        }
        assert_eq!(ran.get(), 4, "precondition: four effects registered + ran");
        drop(d);
        host.borrow_mut().take();
        drop(src);
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (0, 0),
            "the host scope's teardown must sweep every effect the orphaned \
             derived's body registered under it"
        );
    });
}

// =========================================================================
// G9 — an effect holding the derived's LAST handle: teardown cascades.
// =========================================================================
//
// The nastiest ordering the sweep can meet: one scope owns both a derived and
// an effect whose closure is the derived's only remaining owner. The sweep must
// SKIP the derived (its cell is live), dispose the effect, and — only after the
// graph borrow is released — drop that closure, which releases the last handle
// and queues the unit. Everything must retire; nothing may re-borrow the graph
// under the live borrow.
#[test]
fn g9_an_effect_holding_the_last_derived_handle_cascades_cleanly() {
    on_main(|| {
        let (s0, c0) = settled();
        let src = Signal::new(1_i32);
        {
            let scope = SignalScope::new();
            scope.run({
                let src = src.clone();
                move || {
                    let d = derived(move || src.get() * 3);
                    effect(move || {
                        // A subscription edge would give the sweep a SECOND route to `d`
                        // (unsubscribe) and confound the ownership cascade under test —
                        // skip-live-derived, dispose effect, then drop the closure so the
                        // last handle retires the unit.
                        // PEEK-IN-SCOPE-OK: this closure must be the derived's last OWNER and nothing else.
                        let _ = d.peek();
                    });
                }
            });
            let (mid_s, mid_c) = settled();
            assert_eq!(
                (mid_s - s0, mid_c - c0),
                (2, 2),
                "precondition: source + output cells, recompute + effect"
            );
        }
        drop(src);
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (0, 0),
            "the swept effect's closure drop must release the derived's last \
             handle and the graveyard must retire the whole unit"
        );
    });
}

// =========================================================================
// G10 — ARCH §4.3: a write issued before the dep's mint-scope dropped
//       DELIVERS on the recovery flush.
// =========================================================================
//
// The consumer-visible half of "scopes own EFFECTS only": under V1 a scope drop
// killed the cell and scrubbed the pending write. §4.3 states V2 delivers it
// instead ("pinned by the rewritten surviving-subscriber witnesses"). The dead
// `ScopeCell::signals` loop's SD-3 dirty re-settlement (scope.rs:182-242) is
// the code that WOULD scrub it, so this is the outside-in proof that the loop
// is unreachable.
#[test]
fn g10_a_pre_scope_drop_write_delivers_on_the_recovery_flush() {
    on_main(|| {
        let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let src = {
            let minting = SignalScope::new();
            minting.run(|| Signal::new(1_i32))
        };
        let watcher_scope = SignalScope::new();
        watcher_scope.run({
            let (src, seen) = (src.clone(), Rc::clone(&seen));
            move || {
                effect(move || {
                    seen.borrow_mut().push(src.get());
                });
            }
        });
        assert_eq!(&*seen.borrow(), &[1], "precondition: registration run");
        {
            // A transient scope minting its own signal, torn down un-flushed
            // in the same batch as the write to `src`.
            let dying = SignalScope::new();
            let transient = dying.run(|| Signal::new(100_i32));
            transient.set(101);
            src.set(2);
        }
        SignalRuntime::flush();
        assert_eq!(
            &*seen.borrow(),
            &[1, 2],
            "the write issued before the scope teardown must still be \
             delivered on the recovery flush"
        );
        drop(watcher_scope);
        drop(src);
    });
}

// =========================================================================
// G11 — `SignalScope::drop` re-entrancy: a three-deep teardown chain.
// =========================================================================
//
// The drop stashes removed cells and drops them only after the graph borrow
// releases, precisely so a removed closure's own `Drop` may re-enter. Chain it:
// `s1` owns an effect whose closure OWNS `s2`, which owns an effect whose
// closure OWNS `s3`, which owns a derived+effect pair. Dropping `s1` must
// unwind all three levels and retire everything, with no "already mutably
// borrowed" panic anywhere.
#[test]
fn g11_a_nested_scope_teardown_chain_unwinds_cleanly() {
    on_main(|| {
        let (s0, c0) = settled();
        let src = Signal::new(0_i32);
        {
            let s1 = SignalScope::new();
            let s2 = SignalScope::new();
            let s3 = SignalScope::new();
            s3.run({
                let src = src.clone();
                move || {
                    let d = derived(move || src.get() + 3);
                    effect(move || {
                        // Subscribing would add an unsubscribe path to the unwind and stop
                        // this arm isolating the handle-drop route `s3` -> `s2` -> `s1`.
                        // PEEK-IN-SCOPE-OK: the innermost teardown link holds the derived by ownership only.
                        let _ = d.peek();
                    });
                }
            });
            s2.run(move || {
                let held = RefCell::new(Some(s3));
                effect(move || {
                    let _ = held.borrow().is_some();
                });
            });
            s1.run(move || {
                let held = RefCell::new(Some(s2));
                effect(move || {
                    let _ = held.borrow().is_some();
                });
            });
            let (mid_s, mid_c) = settled();
            assert_eq!(
                (mid_s - s0, mid_c - c0),
                (2, 4),
                "precondition: source + derived output; recompute + 3 effects"
            );
        }
        drop(src);
        let (s1c, c1c) = settled();
        assert_eq!(
            (s1c - s0, c1c - c0),
            (0, 0),
            "the whole three-level chain must retire through the stashed-cell \
             drop path"
        );
        assert_eq!(
            SignalRuntime::scope_count(),
            1,
            "only the never-disposed default scope may remain"
        );
    });
}
