//! ADVERSARIAL BREAK-IT suite, WAVE 4 (branch `sv2-adversarial`).
//!
//! **Surface: a SYSTEMATIC re-entrancy matrix over the public operations.**
//!
//! Waves 1-3 found re-entrancy defects by hunch (payload `Clone`/`PartialEq`
//! under the graph borrow, the cycle cap defeated by a nested `flush`). This
//! wave enumerates the OUTER operations that invoke user code —
//! `Signal::update`'s closure, a `derived` body, an `effect` body, a payload
//! `Drop`, `SignalScope::run`'s closure, `SignalScope::drop`'s stashed-cell
//! drop — and calls every INNER public operation from inside each of them:
//! `set` / `update` / `peek` / `get` / `downgrade` / `upgrade` / `derived` /
//! `effect` / `EffectHandle` drop + `persist` / `SignalScope::new` / `run` /
//! drop / `SignalRuntime::flush` / `drain_graveyard` / `has_pending` /
//! `has_pending_paint` / `mark_pending_paint{,_for,_broadcast}` / the count
//! accessors. (There is NO public batching API — `flush()` is the only pump;
//! verified by reading `lib.rs`'s re-export list.)
//!
//! Three invariants are quoted verbatim from the source and then broken:
//!
//! 1. `tests/spec_flush-cycles_nested_flush_from_effect_is_safe.rs` blesses a
//!    `flush()` from inside a flushed closure as SAFE, and its sibling W-F2
//!    says a double-fire "is a genuine nested-flush reentrancy ORDERING
//!    defect". W-F2 only tested the case where the inner flush picks up a
//!    computation the OUTER snapshot never held. **w1** tests the case where
//!    both sit in the same snapshot.
//! 2. `flush_graph`'s rustdoc (graph.rs) promises the round runs "the dirty
//!    derived subgraph … Kahn-ranked and run once, then dirty effects run
//!    once" — i.e. effects observe a WHOLE round. **w2** shows a nested flush
//!    runs the effect phase from the MIDDLE of the outer derived phase, so a
//!    subscriber reads a torn generation (the exact glitch wave-3's `g12`
//!    pins as impossible on the plain path).
//! 3. `SignalRuntime::flush`'s own comment (runtime.rs): "`pending_paint ==
//!    true` must NEVER coexist with both an empty `PENDING_PAINT_OWNERS` AND
//!    a cleared broadcast bit (that would busy-spin …)". **w3** produces
//!    exactly that state through the public API, with controls proving the
//!    clear is simply mis-ordered.
//!
//! **w4** is the tracking-attribution cell: `derived()` runs its
//! value-capturing `f()` with the PARENT computation still on the tracking
//! stack, so a `derived` constructed inside any computation body silently
//! subscribes its parent to the derived's SOURCES — permanently defeating the
//! memo. Its control is the same shape built with `effect()`, which is
//! correctly tracked.
//!
//! Cells that held are kept as `g*` pins — notably the whole `Signal::update`
//! shadowing family, where the rustdoc turns out to be exactly right even for
//! a write the RUNTIME performs during the closure (`g1`).

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{
    derived, effect, guarded_effect, EffectHandle, ReadSignal, Signal, SignalRuntime, SignalScope,
    WeakSignal,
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

// #########################################################################
// RED — matrix cells that are genuinely defective.
// #########################################################################

// =========================================================================
// w1 — MATRIX CELL (outer: flush → effect body; inner: flush).
//      A nested flush must not make a SIBLING effect run twice.
// =========================================================================
//
// `flush_graph`'s effect phase (graph.rs (2d)) snapshots the dirty-effect SET,
// then for every entry unconditionally does `iter_count += 1; cell.dirty =
// false; run_computation(..)`. It never re-checks `dirty` against the
// snapshot. So if an EARLIER effect in that snapshot pumps
// `SignalRuntime::flush()` — a shape the crate's own
// `spec_flush-cycles_nested_flush_from_effect_is_safe.rs` blesses as safe —
// the inner flush collects the still-dirty LATER effects, clears their bits
// and runs them; the outer loop then walks the rest of its stale snapshot and
// runs them AGAIN.
//
// The identical hazard exists in the derived phase's `ranked` loop
// (graph.rs (2c)); w2 below exercises that side.
//
// For a GUI this is duplicated side effects from ONE user action: a
// double-sent request, a row appended twice, a document saved twice. It is
// silent, and it is order-dependent — only effects registered AFTER the
// pumping one are affected, so slotmap insertion order decides who is hit.
#[test]
fn w1_a_nested_flush_must_not_re_run_an_effect_the_inner_flush_already_ran() {
    on_main(|| {
        // ---- ATTACK: e1 (registered first) pumps a nested flush; e2 shares
        // the same source signal, so both land in the SAME dirty snapshot.
        let a = Signal::new(0_i32);
        let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));
        let pump = {
            let a = a.clone();
            let log = Rc::clone(&log);
            guarded_effect(move || {
                let _ = a.get();
                log.borrow_mut().push("e1");
                SignalRuntime::flush();
            })
        };
        let sibling = {
            let a = a.clone();
            let log = Rc::clone(&log);
            guarded_effect(move || {
                let _ = a.get();
                log.borrow_mut().push("e2");
            })
        };
        SignalRuntime::flush();
        log.borrow_mut().clear();
        a.set(1);
        SignalRuntime::flush();
        let attack: Vec<&'static str> = log.borrow().clone();

        // ---- CONTROL: byte-identical pair, minus the nested flush.
        let b = Signal::new(0_i32);
        let clog = Rc::new(RefCell::new(Vec::<&'static str>::new()));
        let cpump = {
            let b = b.clone();
            let clog = Rc::clone(&clog);
            guarded_effect(move || {
                let _ = b.get();
                clog.borrow_mut().push("e1");
            })
        };
        let csibling = {
            let b = b.clone();
            let clog = Rc::clone(&clog);
            guarded_effect(move || {
                let _ = b.get();
                clog.borrow_mut().push("e2");
            })
        };
        SignalRuntime::flush();
        clog.borrow_mut().clear();
        b.set(1);
        SignalRuntime::flush();
        let control: Vec<&'static str> = clog.borrow().clone();

        // ---- AMPLIFICATION: four effects on one source, each pumping. The
        // duplication compounds — the k-th effect runs k times.
        let c = Signal::new(0_i32);
        let counts = Rc::new(RefCell::new(vec![0_u32; 4]));
        let mut amp_handles: Vec<EffectHandle> = Vec::new();
        for i in 0..4_usize {
            let c = c.clone();
            let counts = Rc::clone(&counts);
            amp_handles.push(guarded_effect(move || {
                let _ = c.get();
                counts.borrow_mut()[i] += 1;
                SignalRuntime::flush();
            }));
        }
        SignalRuntime::flush();
        counts.borrow_mut().iter_mut().for_each(|n| *n = 0);
        c.set(1);
        SignalRuntime::flush();
        let amplified: Vec<u32> = counts.borrow().clone();

        assert_eq!(
            control,
            vec!["e1", "e2"],
            "control sanity: without the nested flush each effect must run once"
        );
        assert_eq!(
            attack,
            vec!["e1", "e2"],
            "w1: ONE write to one signal ran the sibling effect TWICE — observed \
             {attack:?} against the control's {control:?}. Mechanism: \
             `flush_graph`'s effect phase (graph.rs (2d)) snapshots the dirty \
             effect SET, then for every entry unconditionally does `iter_count \
             += 1; cell.dirty = false; run_computation(..)` with NO re-check of \
             `dirty`. The first effect's `SignalRuntime::flush()` — a shape the \
             crate's own `spec_flush-cycles_nested_flush_from_effect_is_safe` \
             pins as SAFE, and whose sibling W-F2 calls a double-fire 'a \
             genuine nested-flush reentrancy ORDERING defect' — runs the \
             still-dirty siblings and clears their bits; the outer loop then \
             replays its stale snapshot. It compounds: four pumping effects on \
             one source ran {amplified:?} times (must be [1, 1, 1, 1]), i.e. \
             the k-th effect runs k times for a single write. Consequence for \
             an app: duplicated side effects from one user action (a request \
             sent twice, a row appended twice, a document saved twice), \
             silently, and dependent on effect registration order. Fix: re-read \
             the snapshot entry's `dirty` bit inside the loop and `continue` \
             when it is already clear (same for the `ranked` derived loop at \
             graph.rs (2c)); better, make a re-entrant `flush()` a no-op that \
             defers to the in-flight outer loop."
        );

        drop(amp_handles);
        drop((pump, sibling, cpump, csibling));
    });
}

// =========================================================================
// w2 — MATRIX CELL (outer: flush → derived body; inner: flush).
//      A nested flush must not publish a HALF-APPLIED round to subscribers.
// =========================================================================
//
// `flush_graph`'s contract (its rustdoc, graph.rs) is round-atomic: within a
// round the dirty derived subgraph is Kahn-ranked and run, and only THEN do
// dirty effects run once. That ordering is the whole reason wave-3's `g12`
// diamond pin holds — a subscriber can never see two deriveds of one source at
// different generations.
//
// A `flush()` invoked from INSIDE a derived recompute breaks the round open.
// The nested call re-enters at phase (2a), finds the OTHER deriveds dirty,
// runs them, and then runs phase (2d) — the effect phase — while the outer
// round's derived phase is only partially applied: the pumping derived has not
// yet written its own output, because its closure has not returned
// (`run_computation` invokes the closure; `write_derived_memoized` only runs
// after it returns). The subscriber therefore reads the pumping derived at
// generation N-1 and its siblings at generation N.
//
// A derived body is allowed to do this: `derived` takes `Fn() -> T`, and
// pumping the runtime from inside one is exactly what a "recompute, then
// settle dependents synchronously" helper does.
#[test]
fn w2_a_nested_flush_must_not_publish_a_torn_derived_generation() {
    on_main(|| {
        // Graph: a → z (optionally pumps a nested flush), a → p → c.
        // Consistency invariant for any observed triple: p == 2*z && c == p+1.
        fn run_case(pump: bool) -> Vec<(i32, i32, i32)> {
            let a = Signal::new(1_i32);
            let z = {
                let a = a.clone();
                derived(move || {
                    let v = a.get();
                    if pump {
                        SignalRuntime::flush();
                    }
                    v
                })
            };
            let p = {
                let a = a.clone();
                derived(move || a.get() * 2)
            };
            let c = {
                let p = p.clone();
                derived(move || p.get() + 1)
            };
            let observed = Rc::new(RefCell::new(Vec::<(i32, i32, i32)>::new()));
            let watch = {
                let (z, p, c) = (z.clone(), p.clone(), c.clone());
                let observed = Rc::clone(&observed);
                guarded_effect(move || observed.borrow_mut().push((z.get(), p.get(), c.get())))
            };
            SignalRuntime::flush();
            observed.borrow_mut().clear();
            for v in 2..6_i32 {
                a.set(v);
                SignalRuntime::flush();
            }
            drop(watch);
            observed.borrow().clone()
        }

        let control = run_case(false);
        let attack = run_case(true);

        fn torn(rows: &[(i32, i32, i32)]) -> Vec<(i32, i32, i32)> {
            rows.iter()
                .copied()
                .filter(|(z, p, c)| *p != 2 * *z || *c != *p + 1)
                .collect()
        }
        let control_torn = torn(&control);
        let attack_torn = torn(&attack);

        assert!(
            control_torn.is_empty(),
            "control sanity: the same diamond WITHOUT a nested flush must be \
             glitch-free, but saw torn rows {control_torn:?} in {control:?}"
        );
        assert!(
            attack_torn.is_empty(),
            "w2: a subscriber observed a TORN generation — rows {attack_torn:?} \
             out of {attack:?}, while the identical diamond without the nested \
             flush produced ZERO torn rows ({control:?}). Mechanism: a \
             `SignalRuntime::flush()` called from inside a `derived` body \
             re-enters `flush_graph` at phase (2a) and runs phase (2d), the \
             EFFECT phase, while the outer round's derived phase (2c) is only \
             half applied — the pumping derived has not written its output yet, \
             because its closure has not returned (graph.rs: `run_computation` \
             invokes the closure, and `write_derived_memoized` only runs after \
             it returns). `flush_graph`'s own rustdoc promises the opposite: \
             the dirty derived subgraph is Kahn-ranked and run, and only THEN \
             do dirty effects run once. This is precisely the glitch wave-3's \
             `g12` pins as impossible on the plain path. Consequence for an \
             app: one frame painted (or one effect fired, one request sent) \
             against mutually inconsistent derived state — the class of bug \
             glitch-free propagation exists to prevent. The same nested flush \
             also double-recomputes the sibling deriveds, the (2c) twin of w1. \
             Fix: make `flush_graph` re-entrancy-aware — a re-entrant `flush()` \
             should be a no-op that defers to the in-flight round rather than \
             opening a new one."
        );
    });
}

// =========================================================================
// w3 — MATRIX CELL (outer: flush → effect body; inner: mark_pending_paint*).
//      A paint marked DURING a flush must keep its window attribution.
// =========================================================================
//
// `SignalRuntime::flush` (runtime.rs) does, in order:
//
//     flush_graph(&rt.graph);              // clears `pending_paint` FIRST,
//                                          // THEN runs every derived + effect
//     PENDING_PAINT_OWNERS.clear();
//     PENDING_PAINT_GLOBAL_BROADCAST.set(false);
//
// and the comment on those two lines states the invariant they must preserve:
// "`pending_paint == true` must NEVER coexist with both an empty
// `PENDING_PAINT_OWNERS` AND a cleared broadcast bit (that would busy-spin:
// the unchanged `has_pending()` NextWake gate keeps scheduling `Soon` while
// `owner_has_pending_paint` returns false for every window, so no window ever
// draws to drain it)."
//
// User code runs BETWEEN those steps. `flush_graph` clears
// `Graph::pending_paint` at its very top (step (1)) and only then runs the
// dirty deriveds and effects; a `mark_pending_paint*` from one of those bodies
// sets the global flag back to `true` — and is then stripped of its
// attribution by the two `clear()` lines that follow. The result is exactly
// the forbidden coexistence.
//
// This is NOT wave-2's N5 (one window's flush discarding another window's owed
// paint). There the state stays SYMMETRIC — `pending_paint` is cleared too, so
// a frame is merely lost. Here it is ASYMMETRIC: the runtime keeps reporting
// pending work that no window will ever claim.
//
// Two controls localise the bug to ORDERING, not to the marks themselves: a
// mark from outside any flush is attributed, and so is a mark from a payload
// `Drop` during the graveyard drain — which `flush()` runs AFTER the clears.
#[test]
fn w3_a_paint_marked_from_inside_a_flush_must_keep_its_window_attribution() {
    on_main(|| {
        const WINDOW: u64 = 0xC0FFEE;

        // ---- CONTROL 1: mark outside any flush.
        SignalRuntime::mark_pending_paint_for(WINDOW);
        assert!(
            SignalRuntime::owner_has_pending_paint(WINDOW),
            "control sanity: a mark made outside a flush must be attributed"
        );
        SignalRuntime::flush();

        // ---- CONTROL 2: mark from a payload `Drop`, which the graveyard
        // drain runs at the END of `flush()` — i.e. AFTER the two clears.
        struct MarkOnDrop;
        impl Drop for MarkOnDrop {
            fn drop(&mut self) {
                SignalRuntime::mark_pending_paint_for(WINDOW);
            }
        }
        let doomed = Signal::new_shared_payload(Some(Rc::new(MarkOnDrop)));
        drop(doomed);
        SignalRuntime::flush();
        let drain_phase_attributed = SignalRuntime::owner_has_pending_paint(WINDOW);
        assert!(
            drain_phase_attributed,
            "control sanity: a mark from the graveyard-drain phase (which runs \
             after the clears) must survive attributed"
        );
        SignalRuntime::flush();

        // ---- ATTACK: mark from an effect body, i.e. from inside `flush_graph`.
        let a = Signal::new(0_i32);
        let marker = {
            let a = a.clone();
            guarded_effect(move || {
                let _ = a.get();
                SignalRuntime::mark_pending_paint_for(WINDOW);
            })
        };
        SignalRuntime::flush();
        a.set(1);
        SignalRuntime::flush();

        let global = SignalRuntime::has_pending_paint();
        let attributed = SignalRuntime::owner_has_pending_paint(WINDOW);
        let pending = SignalRuntime::has_pending();

        assert!(
            !global || attributed,
            "w3: after a flush whose EFFECT marked a paint, the runtime sits in \
             the state its own source says must never occur — \
             has_pending_paint()={global}, \
             owner_has_pending_paint(W)={attributed}, has_pending()={pending}. \
             `SignalRuntime::flush` (runtime.rs) clears PENDING_PAINT_OWNERS \
             and PENDING_PAINT_GLOBAL_BROADCAST AFTER `flush_graph` returns, \
             but `flush_graph` clears `Graph::pending_paint` at its TOP (step \
             (1)) and only then runs user code — so a \
             `mark_pending_paint`/`_for`/`_broadcast` from a derived or effect \
             body raises the global flag and then has its attribution wiped by \
             the two trailing clears. The comment on those very lines states \
             the invariant this breaks: 'pending_paint == true must NEVER \
             coexist with both an empty PENDING_PAINT_OWNERS AND a cleared \
             broadcast bit (that would busy-spin: the unchanged has_pending() \
             NextWake gate keeps scheduling Soon while owner_has_pending_paint \
             returns false for every window, so no window ever draws to drain \
             it)'. Controls localise it to ordering, not to the marks: the same \
             mark made OUTSIDE a flush is attributed, and so is one made from a \
             payload `Drop` during the graveyard drain, which runs AFTER the \
             clears (drain_phase_attributed={drain_phase_attributed}). This is \
             not wave-2's N5 — there the state stays symmetric (pending_paint \
             is cleared too) so a frame is merely lost; here the runtime keeps \
             reporting pending work no window will claim. Fix: clear \
             PENDING_PAINT_OWNERS and the broadcast bit in lockstep with \
             `Graph::pending_paint` inside `flush_graph` step (1), before any \
             user code runs — not after `flush_graph` returns."
        );

        drop(marker);
    });
}

// =========================================================================
// w4 — MATRIX CELL (outer: effect body / derived body; inner: derived()).
//      A `derived` built inside a computation must not subscribe its PARENT
//      to the derived's own sources.
// =========================================================================
//
// `derived()` (derived.rs step 2) captures the initial value with a bare
// `let initial = f();`, described in-source as running "once *outside* the
// tracking context". It is outside the NEW computation's tracking context, but
// it is NOT outside the caller's: `Graph::tracking_stack` still has the
// enclosing derived/effect on top, so every `signal.get()` the inner closure
// performs is recorded as a dependency of the PARENT (`Graph::record_read`,
// graph.rs).
//
// The parent thereby subscribes to the inner derived's SOURCES in addition to
// its output — precisely what a derived exists to prevent. The memo is
// bypassed: the parent re-runs on every source write even when the derived's
// value is provably unchanged.
//
// Control B is the same shape built with `effect()`, which routes its
// registration run through `run_computation` and so is properly tracked
// against the NEW computation. That asymmetry is what makes this a bug in
// `derived()` rather than a deliberate design choice.
#[test]
fn w4_a_derived_built_inside_a_computation_must_not_leak_its_sources_to_the_parent() {
    on_main(|| {
        thread_local! {
            /// Keeps the inner derived's handle alive so the measurement is
            /// not perturbed by graveyard churn.
            static INNER: RefCell<Option<ReadSignal<i32>>> = const { RefCell::new(None) };
            /// Same, for control B's inner effect.
            static INNER_EFFECT: RefCell<Option<EffectHandle>> = const { RefCell::new(None) };
        }

        // ---- ATTACK: the effect body constructs the derived.
        let src = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let attacker = {
            let src = src.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                runs.set(runs.get() + 1);
                let src = src.clone();
                // `src.get() / 100` is CONSTANT (0) across every write below,
                // so the derived's memo must absorb all of them.
                let d = derived(move || src.get() / 100);
                INNER.with(|slot| *slot.borrow_mut() = Some(d.clone()));
                let _ = d.get();
            })
        };
        SignalRuntime::flush();
        let base = runs.get();
        for v in 1..5_i32 {
            src.set(v);
            SignalRuntime::flush();
        }
        let attack_extra = runs.get() - base;
        INNER.with(|slot| *slot.borrow_mut() = None);
        SignalRuntime::flush();

        // ---- CONTROL A: identical graph, derived HOISTED out of the body.
        let csrc = Signal::new(0_i32);
        let cruns = Rc::new(Cell::new(0_u32));
        let hoisted = {
            let csrc = csrc.clone();
            derived(move || csrc.get() / 100)
        };
        let control = {
            let hoisted = hoisted.clone();
            let cruns = Rc::clone(&cruns);
            guarded_effect(move || {
                cruns.set(cruns.get() + 1);
                let _ = hoisted.get();
            })
        };
        SignalRuntime::flush();
        let cbase = cruns.get();
        for v in 1..5_i32 {
            csrc.set(v);
            SignalRuntime::flush();
        }
        let control_extra = cruns.get() - cbase;

        // ---- CONTROL B: the same construct-inside-the-body shape, but with
        // `effect()`. Its registration run IS tracked, so the parent must not
        // inherit the inner effect's dependency on `esrc`.
        let esrc = Signal::new(0_i32);
        let gate = Signal::new(0_i32);
        let outer_runs = Rc::new(Cell::new(0_u32));
        let inner_runs = Rc::new(Cell::new(0_u32));
        let nesting = {
            let esrc = esrc.clone();
            let gate = gate.clone();
            let outer_runs = Rc::clone(&outer_runs);
            let inner_runs = Rc::clone(&inner_runs);
            guarded_effect(move || {
                let _ = gate.get();
                outer_runs.set(outer_runs.get() + 1);
                if INNER_EFFECT.with(|slot| slot.borrow().is_none()) {
                    let esrc = esrc.clone();
                    let inner_runs = Rc::clone(&inner_runs);
                    let h = guarded_effect(move || {
                        let _ = esrc.get();
                        inner_runs.set(inner_runs.get() + 1);
                    });
                    INNER_EFFECT.with(|slot| *slot.borrow_mut() = Some(h));
                }
            })
        };
        SignalRuntime::flush();
        let (ob, ib) = (outer_runs.get(), inner_runs.get());
        esrc.set(9);
        SignalRuntime::flush();
        let outer_extra = outer_runs.get() - ob;
        let inner_extra = inner_runs.get() - ib;
        INNER_EFFECT.with(|slot| *slot.borrow_mut() = None);

        assert_eq!(
            control_extra, 0,
            "control A sanity: with the derived hoisted out of the body the memo \
             must absorb all four writes"
        );
        assert_eq!(
            (outer_extra, inner_extra),
            (0, 1),
            "control B sanity: `effect()` built inside a computation body must \
             track against the NEW effect only — the inner effect re-runs, the \
             parent does not"
        );
        assert_eq!(
            attack_extra, 0,
            "w4: an effect that BUILDS a `derived` in its body re-ran \
             {attack_extra} extra time(s) across four writes whose derived value \
             never changed, while the identical graph with the derived hoisted \
             out re-ran {control_extra} times and the `effect()`-built control \
             leaked nothing ({outer_extra} parent re-runs). Mechanism: \
             `derived()` captures its initial value with a bare `let initial = \
             f();` (derived.rs step 2, commented as running 'outside the \
             tracking context'). That call is outside the NEW computation's \
             tracking context but NOT outside the caller's — \
             `Graph::tracking_stack` still names the enclosing derived/effect, \
             so `Graph::record_read` files every read the inner closure makes as \
             a dependency of the PARENT. The parent ends up subscribed to the \
             derived's SOURCES, which is exactly what a derived exists to \
             prevent, and the memo is bypassed for as long as that edge lives. \
             `effect()` does not have the bug: it runs its registration pass \
             through `run_computation`, which pushes the new computation first. \
             Consequence for an app: any view or effect that mints a `derived` \
             inline (the `for_each` / `dynamic` row-builder shape the crate's \
             own rustdoc discusses) recomputes on every keystroke-level source \
             write instead of only when the derived value actually changes — \
             silent, unbounded extra work, with no way for the caller to see \
             the edge. Fix: run `derived()`'s initial `f()` under the new \
             computation (or with the tracking stack temporarily suspended), \
             the way `effect()` already does."
        );

        drop((attacker, hoisted, control, nesting));
    });
}

// #########################################################################
// GREEN — wave-4 matrix cells that HELD. Kept as regression pins.
// #########################################################################

// =========================================================================
// g1 — every `Signal::update` self-write cell behaves exactly as the rustdoc
//      says, INCLUDING a write the runtime itself performs. (Attack failed —
//      the doc is precise.)
// =========================================================================
//
// `update` clone-reads the value under `graph.borrow()`, runs the closure with
// NO borrow held, then writes the local back. The write-back is unconditional,
// so anything the closure causes to land in the cell is discarded. The rustdoc
// states this outright:
//
//   "If a concurrent `set`/`update` mutates the same cell from inside the
//    closure … the inner write is shadowed by `update`'s write-back of its
//    local copy — **last write wins on `update` return**."
//
// The sharpest version of the attack is an INDIRECT write: the closure never
// mentions the signal, it just pumps the runtime, and an EFFECT writes the
// cell. That write is lost permanently (the effect will not re-run, so nothing
// repairs it). It still is not a defect: `update` is documented as
// `peek` + mutate + `set`, and the hand-written `peek` + mutate + `set` below
// loses the identical write for the identical reason. Pinned so the contract
// cannot drift silently.
#[test]
fn g1_update_shadowing_matches_its_rustdoc_even_for_runtime_driven_writes() {
    on_main(|| {
        // (a) direct inner `set` on the same signal — shadowed.
        let a = Signal::new(0_i32);
        a.update(|v| {
            a.set(99);
            *v += 1;
        });
        assert_eq!(a.peek(), 1, "a direct inner `set` must be shadowed");

        // (b) direct inner `update` on the same signal — shadowed.
        let b = Signal::new(0_i32);
        b.update(|v| {
            b.update(|w| *w += 100);
            *v += 1;
        });
        assert_eq!(b.peek(), 1, "a nested inner `update` must be shadowed");

        // (c) `peek` inside the closure reads the PRE-update value (the
        // closure works on a local clone, per the rustdoc).
        let c = Signal::new(5_i32);
        let seen = Rc::new(Cell::new(-1_i32));
        {
            let seen = Rc::clone(&seen);
            c.update(|v| {
                *v += 1;
                seen.set(c.peek());
            });
        }
        assert_eq!(
            seen.get(),
            5,
            "`peek` inside the closure sees the old value"
        );
        assert_eq!(c.peek(), 6, "and the closure's mutation still lands");

        // (d) INDIRECT: the closure pumps a flush and an EFFECT writes the
        // cell. Same shadowing, permanently.
        let d = Signal::new(0_i32);
        let trigger = Signal::new(false);
        let writer = {
            let d = d.clone();
            let trigger = trigger.clone();
            guarded_effect(move || {
                if trigger.get() {
                    d.set(100);
                }
            })
        };
        SignalRuntime::flush();
        d.update(|v| {
            trigger.set(true);
            SignalRuntime::flush();
            *v += 1;
        });
        SignalRuntime::flush();
        assert_eq!(
            d.peek(),
            1,
            "the documented 'last write wins on update return' shape: the \
             effect's write is shadowed by the write-back of the local clone"
        );

        // The hand-written equivalent the rustdoc names loses the same write —
        // which is why (d) is contract, not defect.
        let manual = Signal::new(0_i32);
        let mut local = manual.peek();
        SignalRuntime::flush();
        local += 1;
        manual.set(local);
        assert_eq!(manual.peek(), 1, "peek + mutate + set is the same shape");

        drop(writer);
    });
}

// =========================================================================
// g2 — a `SignalScope` dropped from inside ANOTHER scope's `Drop` tears down
//      cleanly. (Attack failed — the stashed-cell discipline covers it.)
// =========================================================================
//
// `SignalScope::drop` removes its cells inside `with_runtime`, stashes them,
// and drops the stash only after the graph borrow releases. If the outer scope
// owns an effect whose CLOSURE owns the inner scope, that inner
// `SignalScope::drop` therefore runs from inside the outer one — the deepest
// teardown re-entrancy the type system permits. (Dropping a scope while it is
// the ACTIVE scope is not expressible at all: `run(&self)` borrows it for the
// duration of the closure. That is a genuine strength of the API shape.)
#[test]
fn g2_a_scope_dropped_from_inside_another_scopes_drop_tears_down_cleanly() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(0_i32);
        let inner_runs = Rc::new(Cell::new(0_u32));

        let panicked = catch_msg({
            let src = src.clone();
            let inner_runs = Rc::clone(&inner_runs);
            move || {
                let outer = SignalScope::new();
                outer.run(|| {
                    let inner = SignalScope::new();
                    let src2 = src.clone();
                    let inner_runs2 = Rc::clone(&inner_runs);
                    inner.run(|| {
                        effect(move || {
                            let _ = src2.get();
                            inner_runs2.set(inner_runs2.get() + 1);
                        });
                    });
                    // The OUTER scope owns this effect, and its closure OWNS
                    // the inner scope — so `drop(outer)` drops `inner` from
                    // inside `SignalScope::drop`.
                    effect(move || {
                        let _ = &inner;
                    });
                });
                drop(outer);
            }
        });
        assert_eq!(panicked, None, "nested scope teardown must not panic");

        let before = inner_runs.get();
        src.set(1);
        SignalRuntime::flush();
        assert_eq!(
            inner_runs.get(),
            before,
            "the inner scope's effect must be swept by the nested teardown"
        );
        drop(src);
        assert_eq!(
            settled(),
            (sig0, comp0),
            "nested scope teardown must leave nothing behind"
        );
    });
}

// =========================================================================
// g3 — an effect that tears down its OWN owning scope mid-flush leaves the
//      flush intact and correctly cancels its not-yet-run siblings.
//      (Attack failed.)
// =========================================================================
//
// The scope removes a computation that is still on `tracking_stack` (the one
// currently running) AND one that is still in the flush's dirty snapshot. Both
// intolerances are covered: `Graph::record_read`'s D1 `get_mut` bail-out and
// the flush loop's `get_mut(..) => continue` arm.
#[test]
fn g3_an_effect_that_drops_its_owning_scope_midflush_cancels_its_siblings() {
    on_main(|| {
        let src = Signal::new(0_i32);
        let sibling_runs = Rc::new(Cell::new(0_u32));
        let slot: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));

        let panicked = catch_msg({
            let src = src.clone();
            let sibling_runs = Rc::clone(&sibling_runs);
            let slot = Rc::clone(&slot);
            move || {
                let scope = SignalScope::new();
                let slot2 = Rc::clone(&slot);
                let src1 = src.clone();
                let src2 = src.clone();
                scope.run(|| {
                    effect(move || {
                        let _ = src1.get();
                        // Tear down my own owning scope, mid-flush, while a
                        // dirty sibling is still in the flush's snapshot.
                        *slot2.borrow_mut() = None;
                    });
                    effect(move || {
                        let _ = src2.get();
                        sibling_runs.set(sibling_runs.get() + 1);
                    });
                });
                *slot.borrow_mut() = Some(scope);
                SignalRuntime::flush();
                src.set(1);
                SignalRuntime::flush();
            }
        });

        assert_eq!(panicked, None, "self-teardown mid-flush must not panic");
        assert_eq!(
            sibling_runs.get(),
            1,
            "the sibling must run only its registration pass — once its owning \
             scope is gone the flush must skip it, not re-run a removed \
             computation"
        );
    });
}

// =========================================================================
// g4 — an effect body that disposes a SIBLING's `EffectHandle` mid-flush
//      cleanly cancels that sibling. (Attack failed — the flush's
//      `get_mut(..) => continue` arm covers it.)
// =========================================================================
#[test]
fn g4_an_effect_that_disposes_a_sibling_handle_midflush_skips_the_dead_sibling() {
    on_main(|| {
        let a = Signal::new(0_i32);
        let sibling_runs = Rc::new(Cell::new(0_u32));
        let slot: Rc<RefCell<Option<EffectHandle>>> = Rc::new(RefCell::new(None));

        let killer = {
            let a = a.clone();
            let slot = Rc::clone(&slot);
            guarded_effect(move || {
                let _ = a.get();
                *slot.borrow_mut() = None;
            })
        };
        {
            let a = a.clone();
            let sibling_runs = Rc::clone(&sibling_runs);
            *slot.borrow_mut() = Some(guarded_effect(move || {
                let _ = a.get();
                sibling_runs.set(sibling_runs.get() + 1);
            }));
        }
        SignalRuntime::flush();
        let before = sibling_runs.get();

        let panicked = catch_msg(|| {
            a.set(1);
            SignalRuntime::flush();
        });
        assert_eq!(
            panicked, None,
            "disposing a sibling mid-flush must not panic"
        );
        assert_eq!(
            sibling_runs.get(),
            before,
            "a sibling disposed mid-flush must not run again"
        );
        drop(killer);
    });
}

// =========================================================================
// g5 — `WeakSignal::upgrade` from inside a payload `Drop` running during the
//      graveyard drain never resurrects a queued cell. (Attack failed.)
// =========================================================================
//
// Between "last handle dropped" and "cell removed" the cell is still present
// in the slotmap — a window the `SignalToken` rustdoc claims "NO user code can
// observe". A payload `Drop` running inside `drain_graveyard` executes exactly
// in that window, so a `WeakSignal` to another cell in the SAME batch is the
// one way to try to reach it. `Rc`'s strong count closes it.
#[test]
fn g5_weak_upgrade_from_a_payload_drop_during_the_drain_never_resurrects() {
    on_main(|| {
        thread_local! {
            static WEAK: RefCell<Option<WeakSignal<i32>>> = const { RefCell::new(None) };
            /// 0 = never ran, 1 = upgraded (BAD), 2 = returned None (correct).
            static OUTCOME: Cell<u8> = const { Cell::new(0) };
        }
        struct Prober;
        impl Drop for Prober {
            fn drop(&mut self) {
                let upgraded = WEAK.with(|w| w.borrow().as_ref().and_then(|w| w.upgrade()));
                OUTCOME.with(|o| o.set(if upgraded.is_some() { 1 } else { 2 }));
            }
        }

        let victim = Signal::new(7_i32);
        WEAK.with(|w| *w.borrow_mut() = Some(victim.downgrade()));
        let holder = Signal::new_shared_payload(Some(Rc::new(Prober)));
        // Both graves land in the SAME drain batch, victim first.
        drop(victim);
        drop(holder);
        SignalRuntime::drain_graveyard();

        assert_eq!(
            OUTCOME.with(|o| o.get()),
            2,
            "a `WeakSignal` upgraded from inside the drain must return None — a \
             `Some` here would hand out an owning handle to a cell already \
             queued for (or mid-) reclaim"
        );
        WEAK.with(|w| *w.borrow_mut() = None);
    });
}

// =========================================================================
// g6 — a payload `Drop` that writes its OWN signal does not re-enter the
//      graph borrow. (Attack failed — the C-1 stash discipline holds on the
//      `update` write-back path too.)
// =========================================================================
#[test]
fn g6_a_payload_drop_that_updates_its_own_signal_does_not_reenter_the_borrow() {
    on_main(|| {
        thread_local! {
            static SELF_REF: RefCell<Option<Signal<Option<Rc<Bomb>>>>> =
                const { RefCell::new(None) };
            static ARMED: Cell<bool> = const { Cell::new(false) };
        }
        struct Bomb;
        impl Drop for Bomb {
            fn drop(&mut self) {
                if !ARMED.with(|a| a.get()) {
                    return;
                }
                ARMED.with(|a| a.set(false));
                SELF_REF.with(|s| {
                    if let Some(sig) = s.borrow().as_ref() {
                        // Re-enter `update` on the very cell whose old payload
                        // is being dropped by that cell's own write-back.
                        sig.update(|v| *v = None);
                    }
                });
            }
        }

        let s = Signal::new_shared_payload(Some(Rc::new(Bomb)));
        SELF_REF.with(|c| *c.borrow_mut() = Some(s.clone()));
        ARMED.with(|a| a.set(true));

        let panicked = catch_msg(|| s.update(|v| *v = None));
        assert_eq!(
            panicked, None,
            "a payload `Drop` that writes its own signal must not hit a raw \
             RefCell panic — `Signal::update` stashes the old payload and drops \
             it after the borrow releases"
        );
        assert!(s.peek().is_none(), "and the write still lands");
        SELF_REF.with(|c| *c.borrow_mut() = None);
    });
}

// =========================================================================
// g7 — a `Signal::update` closure may mint, drain and tear down without
//      re-entering the graph borrow. (Attack failed — the defer-user-code
//      refactor really does hold no borrow across the closure.)
// =========================================================================
#[test]
fn g7_an_update_closure_may_mint_drain_and_tear_down_freely() {
    on_main(|| {
        // (a) drain_graveyard from inside the closure
        let a = Signal::new(0_i32);
        assert_eq!(
            catch_msg(|| a.update(|v| {
                SignalRuntime::drain_graveyard();
                *v += 1;
            })),
            None,
            "`drain_graveyard` inside an `update` closure must not panic"
        );
        assert_eq!(a.peek(), 1);

        // (b) mint a Signal + a derived + an effect from inside the closure
        let b = Signal::new(0_i32);
        assert_eq!(
            catch_msg(|| b.update(|v| {
                let n = Signal::new(1_i32);
                let d = {
                    let n = n.clone();
                    derived(move || n.get() * 2)
                };
                let h = {
                    let n = n.clone();
                    guarded_effect(move || {
                        let _ = n.get();
                    })
                };
                *v += d.peek();
                drop(h);
            })),
            None,
            "minting inside an `update` closure must not panic"
        );
        assert_eq!(b.peek(), 2);

        // (c) drop a whole `SignalScope` from inside the closure
        let c = Signal::new(0_i32);
        let holder = Rc::new(RefCell::new(Some(SignalScope::new())));
        assert_eq!(
            catch_msg({
                let c = c.clone();
                let holder = Rc::clone(&holder);
                move || {
                    c.update(|v| {
                        *holder.borrow_mut() = None;
                        *v += 1;
                    })
                }
            }),
            None,
            "tearing down a scope inside an `update` closure must not panic"
        );
        assert_eq!(c.peek(), 1);
    });
}

// =========================================================================
// g8 — the introspection surface is borrow-safe from inside a computation
//      body. (Attack failed — every accessor takes a fresh short borrow.)
// =========================================================================
//
// `has_pending` / `has_pending_paint` / the count accessors each take
// `graph.borrow()`. Called from inside an effect body they run while
// `flush_graph` holds NO borrow (it releases before `run_computation`), so
// they must succeed rather than hit a `BorrowError` — the failure mode wave 3
// found for payload `Clone` / `PartialEq`, which run WITH the borrow held.
#[test]
fn g8_introspection_from_inside_a_computation_body_is_borrow_safe() {
    on_main(|| {
        let a = Signal::new(0_i32);
        let seen = Rc::new(RefCell::new(Vec::<(bool, usize, usize, bool)>::new()));
        let watcher = {
            let a = a.clone();
            let seen = Rc::clone(&seen);
            guarded_effect(move || {
                let _ = a.get();
                seen.borrow_mut().push((
                    SignalRuntime::has_pending(),
                    SignalRuntime::signal_count(),
                    SignalRuntime::computation_count(),
                    SignalRuntime::has_pending_paint(),
                ));
            })
        };
        let panicked = catch_msg(|| {
            a.set(1);
            SignalRuntime::flush();
        });
        assert_eq!(
            panicked, None,
            "introspection from inside an effect body must not hit a RefCell panic"
        );
        assert_eq!(seen.borrow().len(), 2, "registration run + one flush run");
        drop(watcher);
    });
}

// =========================================================================
// g9 — an EXPLICIT `SignalScope::run` entered from inside a computation body
//      still owns what it builds. (Attack failed — wave-2's scope drift is
//      confined to the IMPLICIT default-scope path.)
// =========================================================================
//
// Wave 2's N4 found that a computation created during a FLUSH run silently
// landed in the never-disposed default scope, because `flush_graph` ran with an
// empty `scope_stack`. Card B fixed that at the root (`run_computation` pushes
// the computation's REGISTRATION-TIME owning scope for the duration of every
// run), so the drift is gone and this test's original framing — "an explicit
// inner scope is the WORKAROUND for the drift" — no longer applies.
//
// What it still pins, and now pins at full strength, is the PRECEDENCE rule
// that the N4 fix must not break: an explicit `SignalScope::run` entered from
// inside a computation body pushes ON TOP of the pinned owner, so what it builds
// is owned by the INNER scope, not by the running computation's scope. The
// effect arm is the load-bearing one (effects are scope-owned, so the inner
// scope's teardown is observable as a dispose); the derived arm pins the F-B
// complement — the inner scope does NOT sweep a derived whose handle is live,
// exactly as an outer scope does not.
#[test]
fn g9_an_explicit_scope_entered_inside_a_computation_body_still_owns_what_it_builds() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let a = Signal::new(0_i32);
        let built: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));
        let scope_slot: Rc<RefCell<Option<SignalScope>>> =
            Rc::new(RefCell::new(Some(SignalScope::new())));

        let builder = {
            let a = a.clone();
            let built = Rc::clone(&built);
            let scope_slot = Rc::clone(&scope_slot);
            let done = Cell::new(false);
            guarded_effect(move || {
                let _ = a.get();
                if done.get() {
                    return;
                }
                done.set(true);
                let slot = scope_slot.borrow();
                let scope = slot.as_ref().expect("scope still held");
                scope.run(|| {
                    let d = derived(|| 1_i32);
                    *built.borrow_mut() = Some(d);
                    // An EFFECT built in the same inner scope. Its handle is
                    // `persist`ed, so the ONLY thing that can retire it is the
                    // inner scope's sweep — which is what makes the precedence
                    // rule observable.
                    effect(|| {});
                });
            })
        };
        a.set(1);
        SignalRuntime::flush();

        assert!(built.borrow().is_some(), "the derived was built");
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0 + 3,
            "three computations: the builder effect, the inner derived, and \
             the inner persisted effect"
        );

        *scope_slot.borrow_mut() = None; // drop the explicit scope
        assert_eq!(
            SignalRuntime::computation_count(),
            comp0 + 2,
            "PRECEDENCE: the inner explicit scope owns the EFFECT it built and \
             sweeps it — the N4 fix pins the running computation's registration \
             scope, but an explicit `run` inside the body still takes priority. \
             `comp0 + 3` here means the inner effect escaped into the builder's \
             scope (or the default scope) instead."
        );
        assert!(
            built.borrow().is_some(),
            "the derived's handle is still held…"
        );
        assert_eq!(
            built.borrow().as_ref().expect("built").peek(),
            1,
            "…and its unit survived the inner scope's teardown (F-B): a derived \
             is owned by its handle, not by whichever scope minted it"
        );

        drop(builder);
        *built.borrow_mut() = None;
        drop(a);
        assert_eq!(settled(), (sig0, comp0), "and everything reclaims");
    });
}
