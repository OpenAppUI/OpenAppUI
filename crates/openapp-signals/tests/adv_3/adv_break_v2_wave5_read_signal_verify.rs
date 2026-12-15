//! VERIFIER probes for the wave-5 `read-signal-type` audit (branch `sv2-wave5`,
//! pinned at `c9774c9c5`). These are NOT witnesses — every test here PASSES and
//! records an independently measured fact used to adjudicate the three reported
//! findings. Nothing here is a deliverable.
//!
//! * `v1` — W5-RS-1. Reproduces the irreflexive-memo defeat through a SECOND,
//!   independently written type, and additionally measures whether the user's
//!   own `impl Eq` is already a violation of `core::cmp::Eq`'s documented
//!   contract (it is). Bears on SEVERITY and on "who broke what first".
//! * `v2` — W5-RS-3. Reproduces the permanent derived-unit leak through PLAIN
//!   `derived` with a wholly SANCTIONED `MemoEq` impl (`memo_eq` returns
//!   `false`, which the trait's own rustdoc calls the safe answer). If this
//!   leaks identically, `derived_with_eq` is not the hatch and the hazard is
//!   not new.
//! * `v3` — W5-RS-3 control. The same payload shape holding a
//!   `WeakReadSignal` retires cleanly, and a handle-bearing payload that is
//!   NOT self-referential also retires cleanly — so the leak is the cycle, not
//!   the missing `Send` bound per se.
//! * `v4` — W5-RS-2. Measures what §12.3 introspection SURVIVES for a derived
//!   output: the widget-keyed query works, the signal-keyed ones do not exist
//!   for a read-only handle.

#![forbid(unsafe_code)]
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). This file's
// witnesses that read a `#[cfg(debug_assertions)]` diagnostic are gated to the
// debug profile (each with its reason at the site), and they take their
// helpers, fixture types and imports with them. Those are dead in RELEASE and
// only in RELEASE — the allow is cfg'd so the debug build, where the tests
// actually run, still reports an unused helper as the mistake it would be.
#![cfg_attr(not(debug_assertions), allow(dead_code, unused_imports))]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_signals::{
    derived, guarded_effect, memo_eq_fields, EffectHandle, MemoEq, ReadSignal, ReflexiveEq, Signal,
    SignalRuntime, WeakReadSignal,
};

use openapp_test_worker::on_main;

fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

// =========================================================================
// v1 — W5-RS-1: the irreflexive-memo defeat, reproduced independently, plus
//      the std-contract measurement the finding does not make.
// =========================================================================

/// Independently written from the auditor's `BlessedRatio`: a single-float
/// newtype, `PartialEq` DERIVED, `Eq` hand-written. This is the shape clippy's
/// `derive_partial_eq_without_eq` nudges an author towards.
#[derive(Clone, Debug, PartialEq)]
struct Frac(f32);
impl Eq for Frac {}
impl ReflexiveEq for Frac {}

/// The sanctioned declaration of the same shape.
#[derive(Clone, Debug, PartialEq)]
struct FracOk {
    v: f32,
}
memo_eq_fields!(FracOk { v });

/// Run `f` with the panic hook silenced; `None` when it panicked. The
/// hostile-comparison arms are now EXPECTED to be refused by the runtime
/// (W5-MEMO-2's debug reflexivity check), so they must be measured under a
/// catch — the shape `adv_break_v2_wave5_memo_eq.rs::w2` already used, and the
/// one this file's arms were missing.
fn quiet<R, F: FnOnce() -> R>(f: F) -> Option<R> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.ok()
}

// RE-POLARISED (open-ledger card 7) on its ATTACK arm. `derived` now CHECKS
// the reflexivity its memo depends on (debug only) and refuses a comparison
// that reports a value not equal to itself, so "re-notifies on EVERY no-op
// write" is the pre-fix record, not the contract.
//
// The two DIAGNOSTIC arms are untouched and are the reason the check is
// defensible rather than officious: `core::cmp::Eq`'s own rustdoc requires
// reflexivity, so a hand-written `impl Eq` over a NaN-bearing type is ALREADY
// a violation of a std trait contract before `openapp-signals` sees it. The
// runtime is reporting a broken invariant, not inventing one.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail, CORRECTED by its
// verifier). Exactly the REFUSAL assertion below is debug-only: the refusal
// is `assert_memo_eq_reflexive`, which `derived` invokes under
// `#[cfg(debug_assertions)]` (`derived.rs`, "One extra comparison, DEBUG
// ONLY"), and in release the irreflexive comparison is absorbed rather than
// refused — the documented cost of the zero-release-cost gate, not a
// regression. It is gated per-ASSERTION.
//
// The first commit of this classification gated the WHOLE test with the reason
// "the observable below is `assert_memo_eq_reflexive`". That was not true of
// every observable: the two `Frac(NAN)` reflexivity measurements and the
// CONTROL (`memo_eq_fields!` memoizes perfectly) pin the SANCTIONED route
// working, have no profile dependence whatever, and whole-test gating silently
// retired all three from the profile that ships. The RELEASE side of the
// refusal is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn v1_a_hand_written_eq_that_breaks_core_eq_is_refused_by_the_memo_path() {
    let (bad, good, self_unequal, memo_eq_self) = on_main(|| {
        // The measurement that decides who broke what: `core::cmp::Eq`'s own
        // rustdoc requires reflexivity ("a == a"), and this value is NOT
        // reflexive. So the hand-written `impl Eq` is ALREADY a violation of a
        // std trait contract, before openapp-signals sees it at all.
        let v = Frac(f32::NAN);
        let self_unequal = v != v;
        let memo_eq_self = v.memo_eq(&v);

        // ---- ATTACK arm: hand-written `impl Eq` + `impl ReflexiveEq`. ----
        let bad = quiet(|| {
            let src = Signal::new(0.0_f32);
            let d = derived({
                let src = src.clone();
                move || {
                    let x = src.get();
                    Frac(x / x)
                }
            });
            let runs = Rc::new(Cell::new(0usize));
            let h: EffectHandle = guarded_effect({
                let d = d.clone();
                let runs = Rc::clone(&runs);
                move || {
                    let _ = d.get();
                    runs.set(runs.get() + 1);
                }
            });
            SignalRuntime::flush();
            assert!(d.peek().0.is_nan(), "attack setup: value must be NaN");
            let before = runs.get();
            for _ in 0..6 {
                src.set(0.0);
                SignalRuntime::flush();
            }
            let after = runs.get();
            drop(h);
            after - before
        });

        // ---- CONTROL arm: `memo_eq_fields!`. ----
        let good = {
            let src = Signal::new(0.0_f32);
            let d = derived({
                let src = src.clone();
                move || {
                    let x = src.get();
                    FracOk { v: x / x }
                }
            });
            let runs = Rc::new(Cell::new(0usize));
            let h: EffectHandle = guarded_effect({
                let d = d.clone();
                let runs = Rc::clone(&runs);
                move || {
                    let _ = d.get();
                    runs.set(runs.get() + 1);
                }
            });
            SignalRuntime::flush();
            assert!(d.peek().v.is_nan(), "control setup: value must be NaN");
            let before = runs.get();
            for _ in 0..6 {
                src.set(0.0);
                SignalRuntime::flush();
            }
            let after = runs.get();
            drop(h);
            after - before
        };

        SignalRuntime::drain_graveyard();
        (bad, good, self_unequal, memo_eq_self)
    });

    assert!(
        self_unequal,
        "v1: `Frac(NAN) != Frac(NAN)` must hold — the derived PartialEq is \
         irreflexive"
    );
    assert!(
        !memo_eq_self,
        "v1: the blanket `impl<T: ReflexiveEq> MemoEq` therefore reports a value \
         NOT memo-equal to ITSELF"
    );
    assert_eq!(good, 0, "v1: the sanctioned route memoizes perfectly");
    #[cfg(not(debug_assertions))]
    let _ = bad;
    // DEBUG-ONLY: a refusal reads as `None`, and the refusal is debug-only.
    #[cfg(debug_assertions)]
    assert_eq!(
        bad, None,
        "FIXED CONTRACT (W5-MEMO-2): the hand-written-`Eq` route used to \
         re-notify on EVERY no-op upstream write — the P1 signature, \
         reproduced independently of the auditor's own type. `derived` now \
         refuses the comparison instead of absorbing it (a refusal reads as \
         `None` here). The two arms above are why that is legitimate rather \
         than officious: this value is not `Eq`-reflexive, so the user broke a \
         `core` trait contract first. Observed {bad:?}."
    );
}

// =========================================================================
// v2 — W5-RS-3: the SAME permanent leak, through PLAIN `derived` and a
//      wholly sanctioned `MemoEq` impl. No `derived_with_eq` anywhere.
// =========================================================================

#[derive(Clone, Default)]
struct SelfOwn(Option<ReadSignal<SelfOwn>>);

// HARNESS REPAIR (open-ledger card 7). This was an always-`false` impl,
// justified by `MemoEq::memo_eq`'s "when in doubt, return `false`" advice. That
// advice is about an uncertain PAIR; the trait's own CONTRACT section is
// explicit that `a.memo_eq(&a)` must be `true` for every value, and an
// always-`false` impl breaks exactly that half — which W5-MEMO-2's reflexivity
// check now reports. (The rustdoc tension is resolved in the same commit.)
//
// The comparison is now reflexive and no less conservative: identity of the
// held handle, so `v.memo_eq(&v)` is `true` while two DIFFERENT handles still
// compare unequal. Nothing this probe measures changes — its subject is the
// payload CYCLE, and the comparison was always incidental to it.
impl MemoEq for SelfOwn {
    fn memo_eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => a.id() == b.id(),
            _ => false,
        }
    }
}

#[test]
fn v2_plain_derived_reaches_the_same_permanent_leak_without_derived_with_eq() {
    let leaked = on_main(|| {
        let base = settled();
        let src = Signal::new(0_i32);
        let slot: Rc<RefCell<SelfOwn>> = Rc::new(RefCell::new(SelfOwn(None)));

        // PLAIN `derived` — the ordinary, `MemoEq`-bounded spelling the fix
        // commits advertise, with no escape hatch involved.
        let d = derived({
            let slot = Rc::clone(&slot);
            let src = src.clone();
            move || {
                let _ = src.get();
                slot.borrow().clone()
            }
        });
        SignalRuntime::flush();
        *slot.borrow_mut() = SelfOwn(Some(d.clone()));
        src.set(1);
        SignalRuntime::flush();
        assert!(
            d.peek().0.is_some(),
            "v2 setup: the derived's own payload must hold a ReadSignal to its \
             own cell"
        );

        *slot.borrow_mut() = SelfOwn(None);
        drop(d);
        SignalRuntime::drain_graveyard();
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        let leaked = (
            SignalRuntime::signal_count() - base.0,
            SignalRuntime::computation_count() - base.1,
        );
        drop(src);
        SignalRuntime::drain_graveyard();
        (
            leaked,
            (
                SignalRuntime::signal_count() - base.0,
                SignalRuntime::computation_count() - base.1,
            ),
        )
    });

    assert_eq!(
        leaked.0,
        (2, 1),
        "v2: plain `derived` + a sanctioned `MemoEq` leaks the derived output \
         cell, its recompute AND the captured source cell — identical to the \
         `derived_with_eq` measurement the finding attributes to `bbf74479b`"
    );
    assert_eq!(
        leaked.1,
        (2, 1),
        "v2: and the residue is permanent after every user handle is gone"
    );
}

// =========================================================================
// v3 — W5-RS-3 controls. The leak is the CYCLE, not the absent `Send` bound.
// =========================================================================

#[derive(Clone, Default)]
struct WeakOwn(Option<WeakReadSignal<WeakOwn>>);
// Reflexive by identity — see the note on `SelfOwn`'s impl above. A dead weak
// handle upgrades to `None` on both sides, which is still reflexive.
impl MemoEq for WeakOwn {
    fn memo_eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => a.upgrade().map(|s| s.id()) == b.upgrade().map(|s| s.id()),
            _ => false,
        }
    }
}

#[derive(Clone, Default)]
struct ForeignHandle(Option<ReadSignal<i32>>);
// Reflexive by identity — see the note on `SelfOwn`'s impl above.
impl MemoEq for ForeignHandle {
    fn memo_eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => a.id() == b.id(),
            _ => false,
        }
    }
}

#[test]
fn v3_a_handle_bearing_derived_payload_only_leaks_when_the_cycle_closes() {
    let (weak_residue, foreign_residue) = on_main(|| {
        // (a) WEAK self-handle — the documented remedy.
        let base = settled();
        let src = Signal::new(0_i32);
        let slot: Rc<RefCell<WeakOwn>> = Rc::new(RefCell::new(WeakOwn(None)));
        let d = derived({
            let slot = Rc::clone(&slot);
            let src = src.clone();
            move || {
                let _ = src.get();
                slot.borrow().clone()
            }
        });
        SignalRuntime::flush();
        *slot.borrow_mut() = WeakOwn(Some(d.downgrade()));
        src.set(1);
        SignalRuntime::flush();
        assert!(d.peek().0.is_some(), "v3(a) setup");
        *slot.borrow_mut() = WeakOwn(None);
        drop(d);
        drop(src);
        SignalRuntime::drain_graveyard();
        let weak_residue = (
            SignalRuntime::signal_count() - base.0,
            SignalRuntime::computation_count() - base.1,
        );

        // (b) An OWNING handle to a DIFFERENT cell inside a derived payload —
        //     the `Send` gate on `Signal::new` forbids this shape outright,
        //     `derived` permits it, and it is perfectly reclaimable.
        let base2 = settled();
        let other = Signal::new(41_i32);
        let src2 = Signal::new(0_i32);
        let d2 = derived({
            let other = other.read_only();
            let src2 = src2.clone();
            move || {
                let _ = src2.get();
                ForeignHandle(Some(other.clone()))
            }
        });
        SignalRuntime::flush();
        assert_eq!(
            d2.peek().0.expect("armed").peek(),
            41,
            "v3(b) setup: the derived payload carries an owning handle to \
             another cell"
        );
        drop(d2);
        drop(src2);
        drop(other);
        SignalRuntime::drain_graveyard();
        let foreign_residue = (
            SignalRuntime::signal_count() - base2.0,
            SignalRuntime::computation_count() - base2.1,
        );
        (weak_residue, foreign_residue)
    });

    assert_eq!(
        weak_residue,
        (0, 0),
        "v3(a): the WeakReadSignal payload retires the whole unit"
    );
    assert_eq!(
        foreign_residue,
        (0, 0),
        "v3(b): a handle-bearing derived payload with NO cycle retires cleanly \
         — the absent `Send` bound alone is not the leak"
    );
}

// =========================================================================
// v4 — W5-RS-2: what §12.3 introspection actually survives for a derived.
// =========================================================================

#[test]
fn v4_widget_keyed_introspection_still_answers_for_a_derived_output() {
    use openapp_geo::WidgetId;
    use openapp_signals::FieldTag;
    use std::num::NonZeroU64;

    on_main(|| {
        let base = settled();
        let w = WidgetId::from_raw(NonZeroU64::new(0x5EED_9001).unwrap());
        let src = Signal::new(1_i32);
        let d = derived({
            let src = src.clone();
            move || src.get() * 2
        });
        SignalRuntime::flush();
        {
            let _g = SignalRuntime::push_widget_tracking(w, FieldTag::LayoutAffecting);
            let _ = d.get();
        }

        // SURVIVES: the widget-keyed cardinality query.
        assert_eq!(
            SignalRuntime::widget_subscription_count(w),
            1,
            "v4: `widget_subscription_count(widget)` still reports the derived's \
             edge — signal-KEYED introspection is what the read-only conversion \
             locked out, not all of it"
        );

        // SURVIVES for a writable source, by contrast — the asymmetry is the
        // finding.
        assert_eq!(
            SignalRuntime::signal_widget_subscriber_count(&src),
            0,
            "v4: the source cell was never read under widget tracking"
        );

        drop(d);
        SignalRuntime::drain_graveyard();
        assert_eq!(SignalRuntime::widget_subscription_count(w), 0);
        drop(src);
        assert_eq!(settled(), base);
    });
}
