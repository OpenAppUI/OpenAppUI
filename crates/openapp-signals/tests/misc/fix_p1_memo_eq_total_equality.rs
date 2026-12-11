//! REGRESSION SUITE for wave-3 finding **P1** — `NaN` permanently defeated the
//! `derived` memo — and for the shape of the fix.
//!
//! # The finding
//!
//! `write_derived_memoized` decided whether to notify with `*old == new_value`
//! under a `T: PartialEq` bound. `PartialEq` is the *partial* equivalence
//! trait: it does not promise **reflexivity**, and the canonical reason
//! `f32`/`f64` implement it rather than `Eq` is `NaN != NaN`. A derived whose
//! value went `NaN` therefore compared unequal to ITSELF on every recompute and
//! re-notified every subscriber on every no-op write to any upstream dep —
//! memoization permanently off, exactly when a layout divides by a zero extent.
//! `adv_break_v2_wave3.rs::p1_nan_valued_derived_must_not_defeat_memoization`
//! is the finding's own witness (10 spurious notifications vs 0 for the finite
//! control); this file is the regression suite around the fix.
//!
//! # The fix
//!
//! `derived`'s bound is [`MemoEq`] — a TOTAL equality (reflexive, symmetric,
//! transitive). `f32`/`f64` get `==` **plus** `NaN ≡ NaN`; containers forward
//! field-wise; every other type declares `impl ReflexiveEq for T {}` (its
//! `PartialEq` already being total) or writes a field-wise `MemoEq`.
//!
//! # The arm that matters most: NO OVER-SUPPRESSION
//!
//! The obvious one-line "repair" — *if `old != old` and `new != new`, call it
//! unchanged* — was rejected outright, and
//! `nan_field_with_a_changed_sibling_field_must_still_notify` is why. A
//! composite with one `NaN` field and one genuinely CHANGED field is
//! self-unequal on both sides, so that guard would declare a real change
//! unchanged and leave every subscriber **silently stale** — trading a
//! performance defect for a correctness defect, which is the worse class. That
//! test goes RED the moment anyone reaches for the guard, and it is the reason
//! `MemoEq` composes field-wise rather than whole-value.
//!
//! Band-aid immunity (AP#15): every arm's observable is a real notification
//! COUNT taken from a downstream effect body (or the value log it recorded),
//! against a paired control in the same test — never a bool, never a return
//! value, never `has_pending`.
//!
//! Multi-`#[test]` binary: bodies route through the singleton `on_main` worker.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{derived, derived_with_eq, guarded_effect, MemoEq, Signal, SignalRuntime};

use openapp_test_worker::on_main;

// =========================================================================
// A composite carrying a float — the shape the rejected guard breaks.
// =========================================================================

/// A layout ratio: `w` can go `NaN` (divide by a zero extent — the dossier's
/// own scenario), `tag` is an ordinary reflexive field.
#[derive(Clone, Debug, PartialEq)]
struct Ratio {
    w: f64,
    tag: i32,
}

/// FIELD-WISE, which is the only correct shape: the float field goes through
/// the float impl (`NaN ≡ NaN`) and the reflexive field through its own, so a
/// changed `tag` stays visible even while `w` is `NaN` on both sides.
impl MemoEq for Ratio {
    fn memo_eq(&self, other: &Self) -> bool {
        self.w.memo_eq(&other.w) && self.tag.memo_eq(&other.tag)
    }
}

/// **THE OVER-SUPPRESSION WITNESS.** A composite whose float field is `NaN` on
/// both sides but whose sibling field genuinely CHANGED must still notify.
///
/// The naive irreflexivity guard ("both sides self-unequal ⇒ unchanged")
/// passes P1's own witness and fails this one — it would suppress a real
/// change and leave the subscriber silently stale. A whole-value
/// `self == other` shortcut in `Ratio`'s `MemoEq` fails P1's arm below.
/// Only the field-wise total equality satisfies both.
#[test]
fn nan_field_with_a_changed_sibling_field_must_still_notify() {
    on_main(|| {
        // `den == 0` forever, so `w` is `0.0 / 0.0` = `NaN` on every recompute
        // (note `1.0 / 0.0` would be `+Inf`, which IS reflexive and would not
        // exercise the finding at all).
        let den = Signal::new(0.0_f64);
        let tag = Signal::new(1_i32);
        let d = {
            let (den, tag) = (den.clone(), tag.clone());
            derived(move || Ratio {
                w: den.get() / den.get(),
                tag: tag.get(),
            })
        };
        let seen: Rc<std::cell::RefCell<Vec<i32>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
        let _watch = {
            let d = d.clone();
            let seen = Rc::clone(&seen);
            guarded_effect(move || seen.borrow_mut().push(d.get().tag))
        };
        SignalRuntime::flush();
        assert!(d.peek().w.is_nan(), "precondition: the float field IS NaN");
        seen.borrow_mut().clear();

        for t in [2_i32, 3, 4] {
            tag.set(t);
            SignalRuntime::flush();
        }

        assert_eq!(
            seen.borrow().clone(),
            vec![2, 3, 4],
            "OVER-SUPPRESSION: the derived's `tag` field genuinely changed on \
             every write while `w` stayed NaN. Every change must reach the \
             subscriber. A memo rule that treats 'both sides are self-unequal' \
             as 'unchanged' silently drops these — staleness, which is strictly \
             worse than the spurious wakeups P1 was about."
        );
    });
}

/// The P1 arm for the same composite: with NOTHING changed, a `NaN` field must
/// NOT re-notify. (A whole-value `self == other` shortcut inside `Ratio`'s
/// `MemoEq` fails here — that is the shortcut this arm forbids.)
#[test]
fn nan_field_alone_must_not_defeat_the_composite_memo() {
    on_main(|| {
        let den = Signal::new(0.0_f64);
        let tag = Signal::new(1_i32);
        let d = {
            let (den, tag) = (den.clone(), tag.clone());
            derived(move || Ratio {
                w: den.get() / den.get(),
                tag: tag.get(),
            })
        };
        let runs = Rc::new(Cell::new(0_u32));
        let _watch = {
            let d = d.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = d.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert!(d.peek().w.is_nan(), "precondition: the float field IS NaN");
        let base = runs.get();

        // Ten NO-OP writes: both deps re-written with the value they already
        // hold, so the recompute runs and produces an identical `Ratio`.
        for _ in 0..10 {
            den.set(0.0);
            tag.set(1);
            SignalRuntime::flush();
        }

        assert_eq!(
            runs.get(),
            base,
            "P1: a composite whose ONLY difference is that a float field is \
             NaN on both sides is UNCHANGED — the memo must hold. It re-fired \
             {} times.",
            runs.get() - base
        );
    });
}

/// Scalar `f64`: `NaN` memoizes, and a genuine change still fires. Both
/// directions in one test so neither can be satisfied by over-suppressing.
#[test]
fn scalar_f64_nan_memoizes_and_real_changes_still_fire() {
    on_main(|| {
        let src = Signal::new(0.0_f64);
        let d = {
            let src = src.clone();
            derived(move || src.get() / src.get())
        };
        let runs = Rc::new(Cell::new(0_u32));
        let _watch = {
            let d = d.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = d.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert!(d.peek().is_nan(), "0.0/0.0 is NaN");
        let base = runs.get();

        for _ in 0..10 {
            src.set(0.0); // no-op write: recompute yields NaN again
            SignalRuntime::flush();
        }
        assert_eq!(
            runs.get(),
            base,
            "P1: ten no-op writes over a NaN-valued derived must notify ZERO \
             times; observed {}",
            runs.get() - base
        );

        // …and a REAL change still gets through.
        src.set(2.0);
        SignalRuntime::flush();
        assert_eq!(d.peek(), 1.0, "the value tracked the dep");
        assert_eq!(
            runs.get(),
            base + 1,
            "a genuine NaN -> 0.5 transition must notify exactly once"
        );

        // …and back to NaN is also a real change.
        src.set(0.0);
        SignalRuntime::flush();
        assert!(d.peek().is_nan(), "back to NaN");
        assert_eq!(
            runs.get(),
            base + 2,
            "1.0 -> NaN is a real transition and must notify exactly once"
        );
    });
}

/// `f32` behaves identically to `f64`, and `-0.0` vs `0.0` stays MEMO-EQUAL
/// (they are `PartialEq`-equal and indistinguishable to any reader — the fix
/// adds the `NaN` pair to `==` and removes nothing).
#[test]
fn f32_nan_memoizes_and_signed_zero_stays_equal() {
    on_main(|| {
        let src = Signal::new(0.0_f32);
        let d = {
            let src = src.clone();
            derived(move || src.get() * f32::NAN)
        };
        let nan_runs = Rc::new(Cell::new(0_u32));
        let _wn = {
            let d = d.clone();
            let runs = Rc::clone(&nan_runs);
            guarded_effect(move || {
                let _ = d.get();
                runs.set(runs.get() + 1);
            })
        };

        // Independent derived over the sign of zero.
        let z = {
            let src = src.clone();
            derived(move || src.get() + 0.0_f32)
        };
        let z_runs = Rc::new(Cell::new(0_u32));
        let _wz = {
            let z = z.clone();
            let runs = Rc::clone(&z_runs);
            guarded_effect(move || {
                let _ = z.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert!(d.peek().is_nan(), "f32 NaN arm");
        let (nan_base, z_base) = (nan_runs.get(), z_runs.get());

        for _ in 0..10 {
            src.set(-0.0_f32);
            SignalRuntime::flush();
            src.set(0.0_f32);
            SignalRuntime::flush();
        }

        assert_eq!(
            nan_runs.get(),
            nan_base,
            "P1: the f32 NaN derived must stay memoized across 20 writes"
        );
        assert_eq!(
            z_runs.get(),
            z_base,
            "0.0 and -0.0 are `PartialEq`-equal and must REMAIN memo-equal — \
             the fix adds the NaN pair to `==`, it does not switch to raw bits"
        );
    });
}

/// Container forwarding: `Option<f64>` and `Vec<f64>` inherit the total float
/// equality without any user impl.
#[test]
fn container_shapes_forward_the_total_float_equality() {
    on_main(|| {
        let src = Signal::new(0.0_f64);
        let opt = {
            let src = src.clone();
            derived(move || Some(src.get() / src.get()))
        };
        let vecd = {
            let src = src.clone();
            derived(move || vec![src.get() / src.get(), 2.0])
        };
        let runs = Rc::new(Cell::new(0_u32));
        let _w = {
            let (opt, vecd) = (opt.clone(), vecd.clone());
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = opt.get();
                let _ = vecd.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert!(opt.peek().unwrap().is_nan(), "Option<f64> arm is NaN");
        assert!(vecd.peek()[0].is_nan(), "Vec<f64> arm is NaN");
        let base = runs.get();

        for _ in 0..10 {
            src.set(0.0);
            SignalRuntime::flush();
        }
        assert_eq!(
            runs.get(),
            base,
            "P1: `Option<f64>` / `Vec<f64>` forward to the float `MemoEq`, so a \
             NaN element must not defeat their memo either; observed {} \
             spurious notifications",
            runs.get() - base
        );

        // A real element change still fires.
        src.set(4.0);
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            base + 1,
            "a genuine element change must notify exactly once"
        );
    });
}

/// The escape hatch for a type that can implement neither trait (a
/// third-party type, or one from a zero-dependency crate like `openapp-geo`):
/// `derived_with_eq` takes the comparison explicitly and memoizes on it.
#[test]
fn derived_with_eq_supplies_the_total_equality_explicitly() {
    on_main(|| {
        // Deliberately NOT `MemoEq` and NOT even `PartialEq` — this is the
        // shape the hatch exists for.
        #[derive(Clone, Debug)]
        struct Opaque {
            ratio: f64,
        }

        let den = Signal::new(0.0_f64);
        let d = {
            let den = den.clone();
            derived_with_eq(
                // Reflexive by construction: the float compare goes through
                // `MemoEq`, so NaN ≡ NaN.
                |a: &Opaque, b: &Opaque| a.ratio.memo_eq(&b.ratio),
                move || Opaque {
                    ratio: den.get() / den.get(),
                },
            )
        };
        let runs = Rc::new(Cell::new(0_u32));
        let _w = {
            let d = d.clone();
            let runs = Rc::clone(&runs);
            guarded_effect(move || {
                let _ = d.get();
                runs.set(runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert!(d.peek().ratio.is_nan(), "precondition: NaN");
        let base = runs.get();

        for _ in 0..10 {
            den.set(0.0);
            SignalRuntime::flush();
        }
        assert_eq!(
            runs.get(),
            base,
            "the explicit comparison memoizes exactly like `derived`'s"
        );

        den.set(2.0);
        SignalRuntime::flush();
        assert_eq!(d.peek().ratio, 1.0, "and it still tracks its dep");
        assert_eq!(runs.get(), base + 1, "a real change notifies once");
    });
}

/// SOURCE-PRESENCE pin (AP#15) for the shape of the fix: the memo decision no
/// longer routes through `PartialEq`.
///
/// The behavioral arms above prove the OUTCOME. This pins the MECHANISM, so a
/// future edit cannot quietly restore `*old == new_value` (which would keep
/// every arm above green only until the next float-bearing type appears) or
/// slip in the rejected irreflexivity guard.
#[test]
fn the_memo_compare_is_a_supplied_total_equality_not_partial_eq() {
    const SIGNAL_SRC: &str = include_str!("../../src/signal.rs");
    const DERIVED_SRC: &str = include_str!("../../src/derived.rs");
    // The memo-equality tier is DECLARED in `openapp-geo` (the zero-dependency
    // bottom of the graph) so every value-type-owning crate can name it; see
    // `crates/openapp/tests/misc_4/fix_n2p1_framework_types_flow_through_plain_derived.rs`
    // for the standing reach gate on that placement.
    const MEMO_EQ_SRC: &str = include_str!("../../../openapp-geo/src/memo_eq.rs");

    assert!(
        SIGNAL_SRC.contains("eq: &dyn Fn(&T, &T) -> bool,")
            && SIGNAL_SRC.contains("eq(old, &new_value)"),
        "P1: `write_derived_memoized` must take the comparison as a parameter \
         and call it — a hard-coded `*old == new_value` under a `PartialEq` \
         bound is the defect (NaN != NaN ⇒ the memo never holds)"
    );
    assert!(
        !SIGNAL_SRC.contains("*old == new_value"),
        "P1: the `PartialEq` memo compare must be gone from the write path"
    );
    // RE-POINTED (open-ledger card 7). This used to pin the whole
    // single-expression closure verbatim — `derived_core(f, |a, b| a.memo_eq(b))`
    // — so W5-MEMO-2's fix, which adds a DEBUG-ONLY reflexivity check beside
    // that same call, broke a pin whose stated intent ("memoize through
    // `MemoEq::memo_eq`, not `==`") it does not violate at all. The pin now
    // states that intent directly, in two halves, and is therefore insensitive
    // to what else lives in the closure while still catching the regression it
    // was written for.
    assert!(
        DERIVED_SRC.contains("derived_core(f, |a, b| {") && DERIVED_SRC.contains("a.memo_eq(b)"),
        "P1: `derived` must memoize through `MemoEq::memo_eq` (the total \
         equality), not `==`"
    );
    assert!(
        !DERIVED_SRC.contains("derived_core(f, |a, b| a == b)"),
        "P1: `derived` must not fall back to `PartialEq` in the memo compare"
    );
    assert!(
        MEMO_EQ_SRC.contains("self == other || (self.is_nan() && other.is_nan())"),
        "P1: the float `MemoEq` is `==` PLUS `NaN ≡ NaN` — it ADDS one pair to \
         `PartialEq` and removes none, which is why it can never suppress a \
         real change"
    );
    // The rejected repair, spelled out so nobody re-derives it: the guard
    // would have to test SELF-inequality of both sides.
    //
    // NOT the same thing as W5-MEMO-2's debug reflexivity CHECK, which lives in
    // `derived.rs` and PANICS. The rejected guard SUPPRESSES: it declares a
    // composite with one NaN field and one genuinely changed field "unchanged",
    // trading spurious wakeups for silent staleness — a correctness defect. The
    // check suppresses nothing and changes no release behaviour; it reports a
    // broken invariant the way this crate reports every other one
    // (`dropped_signal_panic`, `assert_main_thread`, the cycle cap). The
    // over-suppression arm `nan_field_with_a_changed_sibling_field_must_still_notify`
    // is what holds that line, and it is green.
    for banned in ["old != old", "!(old == old)", "new != new", "!(new == new)"] {
        assert!(
            !SIGNAL_SRC.contains(banned),
            "P1: the irreflexivity guard (`{banned}` ⇒ unchanged) is REJECTED — \
             it over-suppresses a composite with one NaN field and one changed \
             field, trading spurious wakeups for silent staleness. See \
             `nan_field_with_a_changed_sibling_field_must_still_notify`."
        );
    }
}
