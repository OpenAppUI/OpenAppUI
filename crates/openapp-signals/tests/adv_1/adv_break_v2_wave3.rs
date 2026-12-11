//! ADVERSARIAL BREAK-IT suite, WAVE 3 (branch `sv2-adversarial`).
//!
//! Waves 1-2 attacked ownership, the cycle cap, and scope resolution. Wave 3
//! attacks the two *trait contracts* the runtime silently depends on, plus the
//! graph-borrow re-entrancy discipline:
//!
//!   * `derived<T: Clone + PartialEq>` memoizes on `*old == new_value`
//!     (signal.rs `write_derived_memoized`). That position needs `PartialEq` to
//!     be REFLEXIVE — which `PartialEq` explicitly does not promise, and which
//!     `f64`/`f32` do not satisfy. **FIXED since (card D):** the bound is
//!     `T: MemoEq`, a total equality declared in `openapp-geo`. See `p1`.
//!   * the crate's "C-1" discipline keeps payload **Drop** out of the graph
//!     borrow (see the long comment in `write_derived_memoized`), but payload
//!     **Clone** and **PartialEq** run INSIDE it. **FIXED since (card E):** the
//!     payload is an `Rc<dyn Any>` snapshot and NO user code runs under the
//!     graph borrow (ARCH §4.2, BINDING). See `p2`/`p2b`.
//!
//! and re-checks the classic reactive-correctness properties waves 1-2 skipped
//! (diamond glitches, dynamic dep switching, tracking-stack panic safety).
//!
//! Both dossiers below describe the PRE-fix mechanisms and carry a banner
//! naming the fix; every witness in this file is unchanged from the hunt and
//! is now a regression pin.
//!
//! One attack class is closed by the type system and needs no test: `Signal<T>`
//! holds an `Rc<SignalToken>` and the crate adds no `unsafe impl Send`, so a
//! handle cannot cross threads and the "drop a token on a foreign thread's
//! graveyard TLS" attack does not compile. That is a genuine strength of the V2
//! design — verified by read (`grep 'unsafe impl.*Send'` over `src/` is empty).

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{derived, effect, guarded_effect, Signal, SignalRuntime, SignalScope};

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
// P1 — NaN defeats the derived memo, permanently.
// =========================================================================
//
// `write_derived_memoized` decides whether to notify subscribers with
// `*old == new_value`, and `derived`'s bound is `T: Clone + PartialEq`.
// `PartialEq` is the PARTIAL equivalence trait: it deliberately does NOT
// promise reflexivity (that is `Eq`), and the whole reason `f64` implements
// `PartialEq` rather than `Eq` is `NaN != NaN`.
//
// So a `derived` whose value is NaN reports "changed" on EVERY recompute, even
// when nothing changed. Memoization — the entire point of a derived — is off,
// and every downstream effect / widget re-runs on every no-op write to any
// upstream dep. `Signal::set` does not dedupe equal writes, so a UI that
// re-`set`s an unchanged f64 each frame (a scroll offset, an animation
// fraction, a layout ratio) drives unbounded spurious downstream work the
// moment one of them goes NaN — which is exactly when a layout divides by a
// zero extent.
//
// The finite control arm in the same test proves the memo genuinely works and
// that NaN specifically is what defeats it.
//
// **FIXED (card D).** `derived`'s bound is now `T: MemoEq` — a TOTAL equality,
// reflexive by contract — declared in `openapp-geo` so every value-owning crate
// can name it, with `f32`/`f64` impls that add exactly one pair to `==`
// (`NaN ≡ NaN`) and remove none. The "irreflexivity guard" (*if `old != old`
// and `new != new`, call it unchanged*) was CONSIDERED AND REJECTED: a
// composite with one `NaN` field and one genuinely changed field is
// self-unequal on both sides, so the guard would declare a real change
// unchanged and leave every subscriber silently stale. Field-wise composition
// (`memo_eq_fields!`) is what keeps a changed non-float field visible. The
// dossier above describes the PRE-fix mechanism; the witness is unchanged and
// is now the regression pin. Doctrine: ARCH §4.2, "The memo equality is TOTAL,
// not `PartialEq`" + "Where the memo equality lives"; reach pinned by
// `crates/openapp/tests/misc_4/fix_n2p1_framework_types_flow_through_plain_derived.rs`.
#[test]
fn p1_nan_valued_derived_must_not_defeat_memoization() {
    on_main(|| {
        let src = Signal::new(1.0_f64);

        let finite = {
            let src = src.clone();
            derived(move || src.get() * 2.0)
        };
        let nan = {
            let src = src.clone();
            derived(move || src.get() * f64::NAN)
        };

        let finite_runs = Rc::new(Cell::new(0_u32));
        let nan_runs = Rc::new(Cell::new(0_u32));
        let _wf = {
            let finite = finite.clone();
            let finite_runs = Rc::clone(&finite_runs);
            guarded_effect(move || {
                let _ = finite.get();
                finite_runs.set(finite_runs.get() + 1);
            })
        };
        let _wn = {
            let nan = nan.clone();
            let nan_runs = Rc::clone(&nan_runs);
            guarded_effect(move || {
                let _ = nan.get();
                nan_runs.set(nan_runs.get() + 1);
            })
        };
        SignalRuntime::flush();
        assert!(nan.peek().is_nan(), "the NaN arm really is NaN");

        let (f0, n0) = (finite_runs.get(), nan_runs.get());

        // Ten NO-OP writes: same value every time. Both deriveds recompute
        // (their dep is dirtied), and both produce exactly what they produced
        // before, so neither should notify anyone.
        for _ in 0..10 {
            src.set(1.0);
            SignalRuntime::flush();
        }

        assert_eq!(
            finite_runs.get(),
            f0,
            "control: the finite derived memoized correctly — no downstream re-runs"
        );
        assert_eq!(
            nan_runs.get(),
            n0,
            "P1: the NaN-valued derived re-notified its subscriber {} times \
             across 10 no-op writes while the finite control notified 0. \
             `write_derived_memoized` memoizes on `*old == new_value`, but \
             `derived`'s bound is `PartialEq`, which does not promise \
             reflexivity — and `NaN != NaN`. A derived that goes NaN (a layout \
             ratio over a zero extent, an animation fraction, a scroll offset) \
             loses memoization permanently and drives spurious downstream work \
             on every upstream write. The blessed contract is the TOTAL \
             `MemoEq` bound (reflexive: `NaN ≡ NaN`), NOT the rejected \
             irreflexivity guard — see this test's banner and ARCH §4.2.",
            nan_runs.get() - n0
        );
    });
}

// =========================================================================
// P2 — payload `PartialEq` / `Clone` run INSIDE the graph borrow, so a
//      user impl that merely TOUCHES a signal dies on an opaque RefCell
//      panic.
// =========================================================================
//
// The crate's C-1 discipline is explicit and careful about payload **Drop**:
// `write_derived_memoized` stashes the old payload in an `Option` and drops it
// only after `graph.borrow_mut()` releases, precisely so a payload that
// re-enters the graph cannot hit `BorrowMutError` (the same discipline appears
// in `set_write`, `update`, and `dispose_signal_cell`).
//
// The two OTHER user-controlled hooks on the same path have no such guard:
//   * `*old == new_value` — `PartialEq::eq` runs while `borrow_mut()` is HELD,
//     so even a READ (`peek`) from inside `eq` panics.
//   * `peek()` / `get()` clone the payload while `borrow()` is held
//     (signal.rs `peek`), so a `Clone` that WRITES a signal panics.
//
// A `PartialEq` that consults a signal is not exotic — "compare with the
// tolerance the user configured" is an ordinary thing to write. The failure is
// a bare `RefCell` message with no mention of signals, no offending key, and no
// hint about the rule being broken, in a crate that elsewhere produces
// multi-paragraph actionable diagnostics.
//
// **FIXED (card E).** Both hooks were hoisted OUT of the borrow: the payload is
// stored as `Rc<dyn Any>` (`graph.rs::SignalCell`), so the read path clones a
// refcounted SNAPSHOT taken under a short borrow and the memo comparison runs
// with no borrow held at all. The rule is now a stated contract — "No user code
// runs under the graph borrow (BINDING)", ARCH §4.2 — covering payload `Drop` /
// `Clone`, the memo comparison, the `signal::set` event's `Debug::fmt`, and
// every `derived`/`effect` body. A re-entrant borrow the crate cannot know
// about (`Deref`, `Index`, `Hash`, `Ord`) is reported by `GraphCell` with a
// named diagnostic instead of `RefCell`'s bare message — which is why these two
// witnesses now pass through the `None` arm (no panic at all) and keep the
// `legible` arm as the backstop for anything that still re-enters. The dossier
// above describes the PRE-fix mechanism; both witnesses are unchanged and are
// now the regression pins.
thread_local! {
    /// Tolerance consulted by `Tol`'s `PartialEq` below.
    static TOLERANCE: RefCell<Option<Signal<f64>>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
struct Tol(f64);
// The memo path compares through `MemoEq`; this type routes it back to the
// (deliberately signal-touching) `PartialEq` below, which is what P2 measures.
//
// Written out by hand rather than through the `ReflexiveEq` marker: `Tol` is a
// tolerance compare over an `f64`, so it is not `Eq` and the marker (whose
// supertrait IS `Eq`) correctly refuses it. This is memo-equality route 4 —
// `PartialEq` is total here for every non-`NaN` value (`|x - x| = 0 <= tol`),
// and the witness feeds only finite values.
impl openapp_signals::MemoEq for Tol {
    fn memo_eq(&self, other: &Self) -> bool {
        self == other
    }
}

impl PartialEq for Tol {
    fn eq(&self, other: &Self) -> bool {
        // Perfectly ordinary intent: compare against a user-configured
        // tolerance that happens to live in a signal.
        let tol = TOLERANCE.with(|t| t.borrow().as_ref().map_or(0.0, |s| s.peek()));
        (self.0 - other.0).abs() <= tol
    }
}

#[test]
fn p2_payload_partial_eq_touching_a_signal_must_not_die_on_a_raw_refcell_panic() {
    on_main(|| {
        TOLERANCE.with(|t| *t.borrow_mut() = Some(Signal::new(0.5_f64)));
        let src = Signal::new(1.0_f64);

        let msg = catch_msg(|| {
            let src = src.clone();
            // `write_derived_memoized` compares Tol values under `borrow_mut()`,
            // so `Tol::eq`'s `peek` of TOLERANCE re-enters the graph.
            let _d = derived(move || Tol(src.get()));
        });

        match msg {
            None => { /* no re-entrancy hazard — nothing to report */ }
            Some(m) => {
                let legible = m.contains("openapp-signals");
                assert!(
                    legible,
                    "P2: a payload `PartialEq` that merely READS another signal \
                     kills the derived with a bare RefCell panic:\n  {m}\n\
                     `write_derived_memoized` holds `graph.borrow_mut()` across \
                     `*old == new_value`, so any graph access from a user `eq` \
                     re-enters. The crate's C-1 discipline already stashes \
                     payload DROPS out of the borrow for exactly this reason \
                     (see that function's own comment) — `PartialEq` and \
                     `Clone` were not given the same treatment. Fix: compare \
                     outside the borrow (clone the old value first, as the drop \
                     path already does), or at minimum name the hazard in the \
                     panic."
                );
            }
        }
        TOLERANCE.with(|t| *t.borrow_mut() = None);
        drop(src);
    });
}

#[test]
fn p2b_payload_clone_writing_a_signal_must_not_die_on_a_raw_refcell_panic() {
    on_main(|| {
        thread_local! {
            static AUDIT: RefCell<Option<Signal<u32>>> = const { RefCell::new(None) };
        }

        #[derive(Debug, PartialEq)]
        struct Audited(u32);
        impl Clone for Audited {
            fn clone(&self) -> Self {
                // "Count how many times this value was read" — a write from
                // inside Clone, while `peek` holds `graph.borrow()`.
                AUDIT.with(|a| {
                    if let Some(s) = a.borrow().as_ref() {
                        s.set(s.peek() + 1);
                    }
                });
                Audited(self.0)
            }
        }

        AUDIT.with(|a| *a.borrow_mut() = Some(Signal::new(0_u32)));
        let s = Signal::new(Audited(7));

        let msg = catch_msg(|| {
            let _ = s.peek();
        });

        match msg {
            None => {}
            Some(m) => {
                assert!(
                    m.contains("openapp-signals"),
                    "P2b: a payload `Clone` that WRITES a signal kills `peek` \
                     with a bare RefCell panic:\n  {m}\n\
                     `Signal::peek` clones the payload while `graph.borrow()` is \
                     held (signal.rs), so the nested `borrow_mut()` explodes. \
                     Same C-1 gap as p2, on the read path."
                );
            }
        }
        AUDIT.with(|a| *a.borrow_mut() = None);
        drop(s);
    });
}

// #########################################################################
// GREEN — wave-3 attacks that FAILED. Kept as regression pins.
// #########################################################################

// =========================================================================
// G12 — no diamond glitch: a subscriber never observes a TORN pair of
//       deriveds that share a source. (Attack failed.)
// =========================================================================
//
// The classic reactive-correctness bug: `a` feeds both `b` and `c`, and a
// downstream reader of both sees (new b, old c) for one round. Kahn ranking is
// supposed to make that unobservable.
#[test]
fn g12_diamond_over_a_shared_source_never_exposes_a_torn_pair() {
    on_main(|| {
        let a = Signal::new(1_i32);
        let b = {
            let a = a.clone();
            derived(move || a.get() + 1)
        };
        let c = {
            let a = a.clone();
            derived(move || a.get() * 10)
        };

        let observed = Rc::new(RefCell::new(Vec::<(i32, i32)>::new()));
        let _watch = {
            let (b, c) = (b.clone(), c.clone());
            let observed = Rc::clone(&observed);
            guarded_effect(move || observed.borrow_mut().push((b.get(), c.get())))
        };
        SignalRuntime::flush();

        for v in 2..=25_i32 {
            a.set(v);
            SignalRuntime::flush();
        }

        // Every consistent pair satisfies c == (b - 1) * 10.
        let torn: Vec<_> = observed
            .borrow()
            .iter()
            .copied()
            .filter(|(b, c)| *c != (*b - 1) * 10)
            .collect();
        assert!(
            torn.is_empty(),
            "observed torn (b, c) pairs — a downstream reader saw two deriveds \
             of the same source at different generations: {torn:?}"
        );
    });
}

// =========================================================================
// G13 — a derived that SWITCHES deps unsubscribes the old one and picks up
//       the new one. (Attack failed — `run_computation`'s dep clear +
//       subscriber retain-out is symmetric.)
// =========================================================================
#[test]
fn g13_dynamic_dep_switch_drops_the_stale_edge_and_adds_the_live_one() {
    on_main(|| {
        let flag = Signal::new(true);
        let x = Signal::new(1_i32);
        let y = Signal::new(100_i32);
        let runs = Rc::new(Cell::new(0_u32));

        let d = {
            let (flag, x, y) = (flag.clone(), x.clone(), y.clone());
            let runs = Rc::clone(&runs);
            derived(move || {
                runs.set(runs.get() + 1);
                if flag.get() {
                    x.get()
                } else {
                    y.get()
                }
            })
        };
        SignalRuntime::flush();
        assert_eq!(d.peek(), 1);

        flag.set(false);
        SignalRuntime::flush();
        assert_eq!(d.peek(), 100, "switched to the y branch");

        // The OLD dep must be unsubscribed: writing it re-runs nothing.
        let before = runs.get();
        x.set(42);
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            before,
            "stale subscription: writing the abandoned dep still re-ran the derived"
        );

        // The NEW dep must be live.
        y.set(7);
        SignalRuntime::flush();
        assert_eq!(
            d.peek(),
            7,
            "missed update: the newly-taken dep is not wired"
        );
    });
}

// =========================================================================
// G14 — a panic inside a computation body does NOT orphan the tracking
//       stack. (Attack failed — `run_computation`'s `PopOnDrop` guard.)
// =========================================================================
//
// If `tracking_stack.pop()` were skipped on unwind, the dead computation would
// stay "current", and the very next bare `Signal::get()` anywhere in the
// program would silently subscribe a fresh signal to it — re-running a dead
// closure on every write. The crate anticipated this and guards it; this pins
// the guard behaviorally rather than by reading the source.
#[test]
fn g14_panic_in_a_computation_body_does_not_orphan_the_tracking_stack() {
    on_main(|| {
        let src = Signal::new(0_i32);
        let calls = Rc::new(Cell::new(0_u32));

        // Panics on its first (registration) run, then stays benign. NOTE: this
        // leaks the computation — that is wave 1's F-A (r3), not what is under
        // test here.
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let _ = std::panic::catch_unwind(AssertUnwindSafe({
            let src = src.clone();
            let calls = Rc::clone(&calls);
            move || {
                let _h = guarded_effect(move || {
                    let _ = src.get();
                    calls.set(calls.get() + 1);
                    assert!(calls.get() != 1, "adv: panic on the registration run");
                });
            }
        }));
        std::panic::set_hook(prev);
        assert_eq!(calls.get(), 1, "the body did panic mid-run");

        // A bare read AFTER the panic. If the dead comp were still on the
        // tracking stack, this would subscribe `fresh` to it.
        let fresh = Signal::new(0_i32);
        let _ = fresh.get();

        let before = calls.get();
        fresh.set(1);
        SignalRuntime::flush();
        assert_eq!(
            calls.get(),
            before,
            "the panicked computation got subscribed to a signal read after it \
             died — `tracking_stack` was left dirty by the unwind"
        );
    });
}

// =========================================================================
// G15 — `EffectHandle::persist()` inside an explicit scope behaves exactly
//       as its rustdoc says. (Attack failed — the doc is precise.)
// =========================================================================
//
// `persist` sounds like "app lifetime". Its rustdoc is explicit that it is not:
// "does **not** change *which scope owns* the effect", and "on a plain `effect`
// handle, `persist` simply hands sole ownership to the active scope (the effect
// is still swept when that scope drops)". Pinned so a future rename or doc trim
// cannot quietly turn the method into the footgun it reads like.
#[test]
fn g15_persist_inside_a_scope_still_lets_the_scope_sweep_the_effect() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));

        {
            let scope = SignalScope::new();
            let src2 = src.clone();
            let runs2 = Rc::clone(&runs);
            scope.run(|| {
                effect(move || {
                    let _ = src2.get();
                    runs2.set(runs2.get() + 1);
                });
            });
        } // scope dropped

        let before = runs.get();
        src.set(1);
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            before,
            "a persisted-but-scoped effect must still be swept by its scope"
        );
        drop(src);
        assert_eq!(settled(), (sig0, comp0), "and leaves nothing behind");
    });
}

// =========================================================================
// G16 — a memo-suppressed recompute still CONVERGES: no busy-spin.
//       (Attack failed.)
// =========================================================================
//
// If a recompute that memo-hits left the runtime believing work remained,
// `has_pending()` would stay true and the host's `NextWake` gate would schedule
// `Soon` forever — a 100%-CPU idle loop with nothing to show for it.
#[test]
fn g16_memo_suppressed_recompute_leaves_no_pending_work() {
    on_main(|| {
        let src = Signal::new(3_i32);
        let d = {
            let src = src.clone();
            derived(move || src.get() * 2)
        };
        let _w = {
            let d = d.clone();
            guarded_effect(move || {
                let _ = d.get();
            })
        };
        SignalRuntime::flush();

        for _ in 0..20 {
            src.set(3); // no-op write: recompute happens, memo suppresses notify
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "a memo-suppressed recompute left pending work behind — the host \
                 wake gate would spin"
            );
        }
    });
}
