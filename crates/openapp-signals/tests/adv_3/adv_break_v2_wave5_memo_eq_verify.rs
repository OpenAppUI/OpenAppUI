//! VERIFICATION probes for the wave-5 `memo-equality-tier` audit.
//!
//! Every test here asserts the behavior I actually MEASURED (not the correct
//! behavior), so the file is green and each assertion is a recorded fact. It
//! exists to independently confirm / refute the four wave-5 findings and to
//! establish how much of each is genuinely NEW to the fix commits.

#![forbid(unsafe_code)]
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). This file's
// witnesses that read a `#[cfg(debug_assertions)]` diagnostic are gated to the
// debug profile (each with its reason at the site), and they take their
// helpers, fixture types and imports with them. Those are dead in RELEASE and
// only in RELEASE — the allow is cfg'd so the debug build, where the tests
// actually run, still reports an unused helper as the mistake it would be.
#![cfg_attr(not(debug_assertions), allow(dead_code, unused_imports))]

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::sync::Arc;

use openapp_signals::{
    derived, derived_with_eq, guarded_effect, EffectHandle, MemoEq, ReadSignal, ReflexiveEq,
    Signal, SignalRuntime,
};

use openapp_test_worker::on_main;
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// My own P1 measurement shape: N no-op writes to a tick, count re-fires of a
/// single subscriber on the derived. A total memo answers 0.
fn spurious<T, M>(n: u32, make: M) -> u32
where
    T: Clone + 'static,
    M: Fn(Signal<i32>) -> ReadSignal<T>,
{
    let tick = Signal::new(0_i32);
    let d = make(tick.clone());
    let fires = Rc::new(Cell::new(0_u32));
    let _obs: EffectHandle = {
        let d = d.clone();
        let fires = Rc::clone(&fires);
        guarded_effect(move || {
            let _ = d.get();
            fires.set(fires.get() + 1);
        })
    };
    SignalRuntime::flush();
    fires.set(0);
    for _ in 0..n {
        tick.set(0);
        SignalRuntime::flush();
    }
    fires.get()
}

// =========================================================================
// V1 — W5-MEMO-1. Independent repro of the memo-comparison clobber.
// =========================================================================
thread_local! {
    static V1_SRC: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
    static V1_ARM: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Debug)]
struct FlushingEq(i32);

impl MemoEq for FlushingEq {
    fn memo_eq(&self, other: &Self) -> bool {
        if V1_ARM.with(|a| a.get()) {
            V1_ARM.with(|a| a.set(false));
            V1_SRC.with(|s| {
                if let Some(sig) = s.borrow().as_ref() {
                    sig.set(777);
                }
            });
            SignalRuntime::flush();
        }
        self.0 == other.0
    }
}

// **REWRITTEN by the W4-2 fix (RC-1).** This probe recorded the PRE-FIX
// measurement — `(dep, got) == (777, 30)`, the derived left holding the value
// computed from the PREVIOUS dep reading while the dep itself had moved on.
// The mechanism was a nested `flush()` reached from inside a `derived`
// recompute (here via the memo comparison, which `write_derived_memoized` runs
// in the closure's tail): it published a HALF-APPLIED round, and the pumping
// derived's own write-back then landed on top of it.
//
// A flush called from inside a derived body is now a GUARDED NO-OP
// (`SignalRuntime::flush_serving`, keyed on `graph::inside_derived_recompute`),
// so nothing is published mid-round and nothing is clobbered: the closure
// returns, its write-back lands, and the ENCLOSING flush — which re-collects
// the dirty derived set after every ranked pass — converges the derived onto
// the source the comparison wrote. The pin is now the CONVERGED value, which
// is strictly stronger than the old one: `30` was merely "some stale number",
// `7770` is the unique honest function of the final dep.
//
// This is the same contract `adv_break_v2_wave5_memo_eq.rs::w1` and
// `adv_break_v2_wave5_borrow_hoist.rs::w3` assert, both of which flipped
// RED → GREEN with it.
#[test]
fn v1_memo_eq_nested_flush_leaves_the_derived_converged_on_its_current_source() {
    let (dep, got, pending) = on_main(|| {
        let src = Signal::new(1_i32);
        V1_SRC.with(|s| *s.borrow_mut() = Some(src.clone()));
        let d = {
            let s = src.clone();
            derived(move || FlushingEq(s.get() * 10))
        };
        SignalRuntime::flush();
        V1_ARM.with(|a| a.set(true));
        src.set(3);
        SignalRuntime::flush();
        let out = (src.peek(), d.peek().0, SignalRuntime::has_pending());
        V1_SRC.with(|s| *s.borrow_mut() = None);
        out
    });
    // PINNED: the dep ends at 777, so the honest value is 7770 — and that is
    // what the cell holds. The graph is quiescent, so nothing is owed that
    // would repair it later: the flush itself converged.
    assert_eq!(
        (dep, got, pending),
        (777, 7770, false),
        "a `flush()` from inside the memo comparison is a guarded no-op, so \
         the enclosing flush converges the derived onto the source that \
         comparison wrote — `derived == f(deps)` holds at flush exit. \
         (Pre-fix this read (777, 30): the nested flush published a \
         half-applied round and the pumping derived's write-back clobbered \
         the fresh value.)"
    );
}

// V1b — THE REFUTATION PROBE. Is the clobber NEW to the memo hoist, or does a
// nested flush from the derived's OWN closure (which has always run outside
// the borrow, before AND after `6ec897697`) produce the same stale write-back?
//
// **REWRITTEN by the W4-2 fix (RC-1), and it still answers the question it was
// asked.** Pre-fix BOTH routes clobbered identically `(777, 30)`, which is what
// showed the defect was not new to the memo hoist. Post-fix both routes
// CONVERGE identically `(777, 7770)` — the guard is keyed on "a derived body is
// running", not on which construct inside it happened to call `flush()`, so the
// symmetry the probe exists to demonstrate is preserved at the fixed contract.
thread_local! {
    static V1B_SRC: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
    static V1B_ARM: Cell<bool> = const { Cell::new(false) };
}

#[test]
fn v1b_a_nested_flush_from_the_deriveds_own_closure_converges_identically() {
    let (dep, got, pending) = on_main(|| {
        let src = Signal::new(1_i32);
        V1B_SRC.with(|s| *s.borrow_mut() = Some(src.clone()));
        let d = {
            let s = src.clone();
            derived(move || {
                let v = s.get(); // tracked read FIRST
                if V1B_ARM.with(|a| a.get()) {
                    V1B_ARM.with(|a| a.set(false));
                    V1B_SRC.with(|h| {
                        if let Some(sig) = h.borrow().as_ref() {
                            sig.set(777);
                        }
                    });
                    SignalRuntime::flush();
                }
                v * 10
            })
        };
        SignalRuntime::flush();
        V1B_ARM.with(|a| a.set(true));
        src.set(3);
        SignalRuntime::flush();
        let out = (src.peek(), d.peek(), SignalRuntime::has_pending());
        V1B_SRC.with(|s| *s.borrow_mut() = None);
        out
    });
    // PINNED: identical shape to V1 — dep 777, cell 7770. The comparison is
    // not involved at all here: this is the pure-closure route, which predates
    // the hoist, and the W4-2 guard covers it for the same reason it covers
    // the comparison route — the whole `derived` body runs with
    // `DERIVED_BODY_DEPTH` raised.
    assert_eq!(
        (dep, got, pending),
        (777, 7770, false),
        "the pure-closure nested-flush route converges exactly as the \
         memo-comparison route does — the guard keys on the derived BODY, not \
         on the construct that called `flush()`. (Pre-fix both read (777, 30).)"
    );
}

// V1c — is the same check-then-act observable on `Signal::update`, whose
// closure also runs outside the borrow? (`update`'s rustdoc documents
// last-write-wins for exactly this.)
#[test]
fn v1c_signal_update_also_clobbers_a_nested_write_and_documents_it() {
    let got = on_main(|| {
        let s = Signal::new(1_i32);
        let inner = s.clone();
        s.update(|v| {
            inner.set(999); // nested write from inside the closure
            *v += 1;
        });
        s.peek()
    });
    assert_eq!(got, 2, "the update write-back wins, as its rustdoc states");
}

// =========================================================================
// V2 — W5-MEMO-2. A hand-written `impl Eq` re-opens P1; and so does any
//      hostile hand-written `MemoEq`, which no doc claims otherwise about.
// =========================================================================

#[derive(Clone, Debug)]
struct Lying(f64);
impl PartialEq for Lying {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl Eq for Lying {} // legal, warning-free, and a LIE about reflexivity
impl ReflexiveEq for Lying {}

#[derive(Clone, Debug)]
struct AlwaysDiffers(i32);
impl MemoEq for AlwaysDiffers {
    fn memo_eq(&self, other: &Self) -> bool {
        let _ = self.0 == other.0; // ... and then ignores the answer
        false // a hand-written MemoEq that simply lies — no `Eq` involved
    }
}

/// Run `f` with the panic hook silenced; `None` when it panicked. The
/// hostile-comparison arms below are now EXPECTED to be refused by the
/// runtime, so they must be measured under a catch.
fn quiet<R, F: FnOnce() -> R>(f: F) -> Option<R> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.ok()
}

// RE-POLARISED (open-ledger card 7) on its two HOSTILE arms. The probe's
// thesis was "the `Eq` supertrait is not enforced and neither is the `MemoEq`
// contract" — and it measured both hostile shapes defeating the memo six times
// out of six. `derived` now CHECKS the reflexivity it depends on (debug only,
// one extra self-comparison per recompute) and refuses, so the contract IS
// enforced — at run time rather than by the type system, which is the only
// place it can be: `Eq` is a method-less marker the compiler never verifies.
//
// The two CONTROL arms are unchanged and are what make the re-polarisation
// meaningful: the same lying type with a FINITE value must still memoize
// silently (the check fires on the violation, not on the type), and the
// blessed bare-`f64` route must stay closed.
//
// This is NOT the "irreflexivity guard" ARCH §4.2 rejects. That guard
// SUPPRESSES — it declares a composite with one NaN field and one genuinely
// changed field "unchanged", trading spurious wakeups for silent staleness.
// The check suppresses nothing, changes no release behaviour, and reports the
// broken invariant the way this crate reports every other one.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by its
// verifier). Exactly the REFUSAL assertions below are debug-only: the refusal
// is `assert_memo_eq_reflexive`, which `derived` invokes under
// `#[cfg(debug_assertions)]` (`derived.rs`, "One extra comparison, DEBUG
// ONLY"), and in release the irreflexive comparison is absorbed rather than
// refused — the documented cost of the zero-release-cost gate, not a
// regression. They are gated per-ASSERTION.
//
// The first commit of this classification gated the WHOLE test with the reason
// "the observable below is `assert_memo_eq_reflexive`". That was not true of
// every observable: the two CONTROLS (the same lying type with a FINITE value
// memoizes silently; the blessed bare-`f64` route stays closed) pin the
// SANCTIONED route working, have no profile dependence whatever, and
// whole-test gating silently retired them from the profile that ships. The
// RELEASE side of the refusal is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn v2_a_lying_eq_or_a_lying_memoeq_is_refused_rather_than_absorbed() {
    let (nan_marker, finite_marker, hostile_memoeq, blessed) = on_main(|| {
        let nan_marker = quiet(|| {
            spurious(6, |tick| {
                derived(move || {
                    let _ = tick.get();
                    Lying(f64::NAN)
                })
            })
        });
        let finite_marker = quiet(|| {
            spurious(6, |tick| {
                derived(move || {
                    let _ = tick.get();
                    Lying(1.0)
                })
            })
        });
        let hostile_memoeq = quiet(|| {
            spurious(6, |tick| {
                derived(move || {
                    let _ = tick.get();
                    AlwaysDiffers(1)
                })
            })
        });
        let blessed = spurious(6, |tick| {
            derived(move || {
                let _ = tick.get();
                f64::NAN
            })
        });
        (nan_marker, finite_marker, hostile_memoeq, blessed)
    });
    #[cfg(not(debug_assertions))]
    let _ = (nan_marker, hostile_memoeq);
    // DEBUG-ONLY: a refusal reads as `None`, and the refusal is debug-only.
    #[cfg(debug_assertions)]
    assert_eq!(
        nan_marker, None,
        "FIXED CONTRACT (W5-MEMO-2): a hand-written `impl Eq` over a \
         float-bearing type satisfies `ReflexiveEq` and therefore the blanket \
         `MemoEq` — warning-free, with the compiler silent — and used to \
         re-open finding P1 in full. The runtime must now refuse it instead of \
         absorbing it. Observed {nan_marker:?} spurious notifications where a \
         refusal reads as `None`."
    );
    #[cfg(debug_assertions)]
    assert_eq!(
        hostile_memoeq, None,
        "…and the check is on the CONTRACT, not on `Eq`: a directly \
         hand-written lying `MemoEq` with no `Eq` anywhere must be refused on \
         the same terms. Observed {hostile_memoeq:?}."
    );
    assert_eq!(
        finite_marker,
        Some(0),
        "CONTROL: the SAME lying type with a FINITE value is reflexive, so it \
         must memoize silently. The check fires on the VIOLATION, not on the \
         type — otherwise it would be an unusable tripwire."
    );
    assert_eq!(
        blessed, 0,
        "CONTROL: the blessed bare-`f64` route stays closed"
    );
}

// =========================================================================
// V3 — W5-MEMO-3. A read performed only by `memo_eq` becomes a dep.
// =========================================================================
thread_local! {
    static V3_SIDE: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
struct EqReads(i32);
impl MemoEq for EqReads {
    fn memo_eq(&self, other: &Self) -> bool {
        let _ = V3_SIDE.with(|s| s.borrow().as_ref().map(Signal::get));
        self.0 == other.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EqQuiet(i32);
impl ReflexiveEq for EqQuiet {}

#[test]
fn v3_a_read_inside_memo_eq_permanently_subscribes_the_derived() {
    let (hot_delta, cold_delta, hot_val, downstream_fires) = on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let side = Signal::new(0_i32);
        V3_SIDE.with(|s| *s.borrow_mut() = Some(side.clone()));

        let hot_runs = Rc::new(Cell::new(0_u32));
        let hot = {
            let s = src.clone();
            let r = Rc::clone(&hot_runs);
            derived(move || {
                r.set(r.get() + 1);
                EqReads(s.get())
            })
        };
        let cold_runs = Rc::new(Cell::new(0_u32));
        let cold = {
            let s = src.clone();
            let r = Rc::clone(&cold_runs);
            derived(move || {
                r.set(r.get() + 1);
                EqQuiet(s.get())
            })
        };
        // A downstream subscriber, to check whether the spurious recompute
        // also produces a spurious NOTIFICATION (it should not: the memo
        // suppresses it).
        let fires = Rc::new(Cell::new(0_u32));
        let _obs: EffectHandle = {
            let hot = hot.clone();
            let fires = Rc::clone(&fires);
            guarded_effect(move || {
                let _ = hot.get();
                fires.set(fires.get() + 1);
            })
        };
        SignalRuntime::flush();
        let (h0, c0) = (hot_runs.get(), cold_runs.get());
        fires.set(0);

        // THREE writes to a signal NEITHER closure reads — is the dep
        // permanent, or does it evaporate after the first?
        for n in 1..=3 {
            side.set(n);
            SignalRuntime::flush();
        }
        let (h1, c1) = (hot_runs.get(), cold_runs.get());
        let f1 = fires.get();

        src.set(9);
        SignalRuntime::flush();
        let hv = hot.peek().0;

        V3_SIDE.with(|s| *s.borrow_mut() = None);
        drop(hot);
        drop(cold);
        drop(_obs);
        drop(src);
        drop(side);
        assert_eq!(settled(), base, "no leak in the V3 probe");
        (h1 - h0, c1 - c0, hv, f1)
    });
    // RE-POLARISED (open-ledger card 7). This measured the defect: the hot
    // derived re-ran once PER write to a signal NEITHER closure reads —
    // a permanent dependency injected by a read inside `memo_eq`, not a
    // one-shot. `write_derived_memoized` now runs the comparison under an
    // `UntrackedGuard`, so the two arms must AGREE: a comparison-only read
    // subscribes nothing.
    //
    // The remaining arms are kept: they were the narrowing that showed the
    // VALUE stayed honest and the memo still suppressed the downstream
    // notification, i.e. the defect was scheduling-only. They must stay true
    // under the fix, and `hot_val == 9` in particular forbids a "fix" that
    // suppressed the comparison's reads by suppressing the comparison.
    assert_eq!(
        hot_delta, 0,
        "FIXED CONTRACT (W5-MEMO-3): a signal read ONLY from inside \
         `MemoEq::memo_eq` must not become a dependency of the derived. The \
         comparison is not part of the derived's definition — it is how the \
         runtime decides whether to publish — and `ComputationCell::deps` is \
         what the flush's Kahn ranking builds its edges from, so a \
         comparison-only read also injected a FALSE producer->consumer edge \
         into the SCHEDULER (W6-INTERACT-1: an acyclic pipeline rank-inverted \
         into a re-run loop and reported as a cycle)."
    );
    assert_eq!(
        cold_delta, 0,
        "control derived, whose comparison reads nothing, is untouched — as \
         it always was"
    );
    assert_eq!(hot_val, 9, "the derived's VALUE stays correct");
    assert_eq!(downstream_fires, 0, "no spurious downstream notification");
}

// =========================================================================
// V4 — W5-MEMO-4. Does `Arc<T>` reach `MemoEq`, and can an app repair it?
// =========================================================================

// Autoref specialization: a compile-time probe for "does `T: MemoEq` hold?"
// that does NOT fail to build when it does not.
struct Probe<T>(PhantomData<T>);
trait ReachesMemoEq {
    fn reaches(&self) -> bool;
}
impl<T: MemoEq> ReachesMemoEq for &Probe<T> {
    fn reaches(&self) -> bool {
        true
    }
}
// KEPT (open-ledger card 7) although no probe resolves to it any more, now
// that `Arc<T>` reaches `MemoEq`. It is load-bearing for the PROBE's
// soundness, not for any one call: autoref specialization needs a fallback
// arm, and without it `reaches_memo_eq!(T)` would be a COMPILE ERROR for a
// type without `MemoEq` rather than the `false` this file's whole reach probe
// depends on.
#[allow(dead_code)]
trait ReachesFallback {
    fn reaches(&self) -> bool;
}
impl<T> ReachesFallback for Probe<T> {
    fn reaches(&self) -> bool {
        false
    }
}
macro_rules! reaches_memo_eq {
    ($t:ty) => {
        (&&Probe::<$t>(PhantomData)).reaches()
    };
}

/// App-side repair #1: a newtype the application owns.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Model(Arc<Vec<u32>>);
impl ReflexiveEq for Model {}

#[test]
fn v4_arc_does_not_reach_memo_eq_but_two_app_side_repairs_do() {
    // The trait-reach probe, monomorphic at each call site.
    assert!(reaches_memo_eq!(Rc<u32>), "Rc<T> forwards");
    assert!(reaches_memo_eq!(Vec<u32>), "Vec<T> forwards");
    assert!(reaches_memo_eq!(Option<f64>), "Option<T> forwards");
    // RE-POLARISED (open-ledger card 7). These two asserted the REACH GAP —
    // `Arc<T>` had no `MemoEq` impl, while `Rc<T>` did, which is exactly
    // inverted: `Signal::new` requires `T: Send`, so `Arc` is the shared
    // payload a SOURCE signal can hold and `Rc` is the one it cannot. The
    // forwarding impl now exists in `openapp-geo/src/memo_eq.rs`.
    assert!(
        reaches_memo_eq!(Arc<u32>),
        "FIXED CONTRACT (W5-MEMO-4): `Arc<T>` must reach `MemoEq`. An app \
         could not repair this itself — `Arc` and `MemoEq` are both foreign to \
         it, so `impl MemoEq for Arc<Vec<Row>>` is orphan-blocked, and the \
         `#[diagnostic::on_unimplemented]` note's own suggestion \
         (`impl ReflexiveEq for Arc<u32> {{}}`) is orphan-blocked too."
    );
    assert!(
        reaches_memo_eq!(Arc<Vec<u32>>),
        "…and it must forward ELEMENT-WISE, like `Rc<T>`, so an `Arc<Vec<f32>>` \
         reaches the float's own TOTAL comparison rather than being rejected \
         for having no `Eq`"
    );
    // The two app-side repairs the probe found are KEPT: they are still the
    // right answers for a type an app wants to name, and they now coexist with
    // the forwarding impl rather than substituting for it.
    assert!(
        reaches_memo_eq!(Model),
        "an app newtype over Arc reaches it"
    );

    let (newtype_spurious, hatch_spurious, arc_payload_ok) = on_main(|| {
        let a = spurious(6, |tick| {
            derived(move || {
                let _ = tick.get();
                Model(Arc::new(vec![1_u32, 2, 3]))
            })
        });
        let b = spurious(6, _arc_via_hatch);
        // `Signal::new` really does accept an `Arc` payload (T: Send).
        let s = Signal::new(Arc::new(5_u32));
        (a, b, *s.peek() == 5)
    });
    assert_eq!(newtype_spurious, 0, "newtype repair memoizes properly");
    assert_eq!(
        hatch_spurious, 0,
        "derived_with_eq repair memoizes properly"
    );
    assert!(
        arc_payload_ok,
        "Signal::new(Arc::new(..)) compiles and reads back"
    );
}

// The `derived_with_eq` escape hatch over a bare `Arc` payload — compiles
// today, no orphan problem, and is the route the `on_unimplemented` note's
// last bullet names.
fn _arc_via_hatch(tick: Signal<i32>) -> ReadSignal<Arc<Vec<u32>>> {
    derived_with_eq(
        |a: &Arc<Vec<u32>>, b: &Arc<Vec<u32>>| Arc::ptr_eq(a, b) || a == b,
        move || {
            let _ = tick.get();
            Arc::new(vec![1_u32, 2, 3])
        },
    )
}
