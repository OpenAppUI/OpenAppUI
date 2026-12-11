//! VERIFIER probes for wave-5 surface "borrow-hoist-and-self-observation".
//! Not a witness file — every test here PASSES and prints what it observed.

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

use openapp_geo::WidgetId;
use openapp_signals::leak_check::LeakCheck;
use openapp_signals::leak_sentinel;
use openapp_signals::{
    derived, derived_with_eq, FieldTag, ReadSignal, Signal, SignalRuntime, SignalScope,
};
use openapp_trace::{clear_subscriber, set_subscriber, Subscriber, Trace};

use openapp_test_worker::on_main;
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
                .unwrap_or_else(|| "<non-string>".into()),
        ),
    }
}

/// The armed hook slot: `(trace-name to fire on, the hook to run)`.
type HookSlot = RefCell<Option<(String, Rc<dyn Fn()>)>>;

thread_local! {
    static HOOK: HookSlot = const { RefCell::new(None) };
}
struct HookSub;
impl Subscriber for HookSub {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let name = match trace {
            Trace::Event { name, .. } => name,
            Trace::SpanEnter { name, .. } => name,
            _ => return,
        };
        let hook = HOOK.with(|h| {
            h.borrow()
                .as_ref()
                .filter(|(want, _)| want == name)
                .map(|(_, f)| Rc::clone(f))
        });
        if let Some(f) = hook {
            f();
        }
    }
}
fn arm_hook(on: &str, f: impl Fn() + 'static) {
    HOOK.with(|h| *h.borrow_mut() = Some((on.to_string(), Rc::new(f))));
}
fn install() {
    let _ = set_subscriber(Box::new(HookSub));
}
fn uninstall() {
    let _ = clear_subscriber();
    HOOK.with(|h| *h.borrow_mut() = None);
}

// ---------------------------------------------------------------- V1 probes
// P1a: the `signal::unsubscribe` dispatch, from OUTSIDE the auditor's file.
//
// **REWRITTEN by the W1 fix (card 5).** Pre-fix this probe reproduced the
// re-entrant borrow panic independently of `w1` and recorded the wording of
// the diagnostic it produced (the auditor's "the diagnostic is also wrong"
// sub-claim). `unregister_widget` now COLLECTS the removed pairs under the
// borrow and emits them after it drops, so there is no re-entry to reproduce
// and no diagnostic to quote: the panic-presence assertion would pin the
// defect, not the contract.
//
// It is re-pointed at the contract §4.2 now gives this site, at full strength
// — three properties, each a POSITIVE observable rather than "did not panic":
//
//   * a signal-touching subscriber survives the dispatch AND reads the right
//     payload (7) — the same shape `w1`'s three control arms pin at the other
//     emit sites;
//   * it is dispatched EXACTLY ONCE for the one signal-side removal — the
//     hoist did not turn one removal into two records, nor drop it;
//   * a non-touching subscriber is unaffected (the pre-existing arm).
#[test]
fn p1a_unsubscribe_emit_dispatches_outside_the_borrow_with_the_payload_readable() {
    let (touching, non_touching) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let probe = Signal::new(7_i32);
            let s = Signal::new(0_i32);
            install();

            // (i) a subscriber that TOUCHES a signal
            let seen = Rc::new(Cell::new(-1_i32));
            let touches = Rc::new(Cell::new(0_usize));
            {
                let p = probe.clone();
                let seen = Rc::clone(&seen);
                let touches = Rc::clone(&touches);
                arm_hook("signal::unsubscribe", move || {
                    seen.set(p.peek());
                    touches.set(touches.get() + 1);
                });
            }
            let w1 = WidgetId::from_raw(std::num::NonZeroU64::new(11).unwrap());
            SignalRuntime::subscribe_widget(w1, &s, FieldTag::LayoutAffecting);
            let panicked =
                catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w1));
            let touching = (panicked, seen.get(), touches.get());

            // (ii) a subscriber that does NOT touch a signal (pure counter)
            let hits = Rc::new(Cell::new(0_usize));
            {
                let h = Rc::clone(&hits);
                arm_hook("signal::unsubscribe", move || h.set(h.get() + 1));
            }
            let w2 = WidgetId::from_raw(std::num::NonZeroU64::new(12).unwrap());
            SignalRuntime::subscribe_widget(w2, &s, FieldTag::LayoutAffecting);
            let non_panic =
                catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w2));
            uninstall();
            (touching, (non_panic, hits.get()))
        });
        drop(scope);
        out
    });

    println!("P1a: (panic, payload seen, dispatches) = {touching:?}");
    assert_eq!(
        touching,
        (None, 7, 1),
        "PROBE: a subscriber that PEEKS a signal from the `signal::unsubscribe` \
         dispatch must run cleanly, observe the payload (7), and be dispatched \
         exactly once for the one signal-side removal — §4.2's BINDING \
         no-user-code-under-the-borrow rule reaches this emit site like every \
         other. Got {touching:?}."
    );
    assert_eq!(
        non_touching,
        (None, 1),
        "PROBE: a subscriber that does NOT touch a signal survives the \
         unsubscribe emit and is dispatched exactly once"
    );
}

// ---------------------------------------------------------------- W2 probes
// P2a: can a widget teardown still strand an edge on a live signal?
//
// **REWRITTEN by the W1+W2 fix (card 5).** Pre-fix this probe reproduced the
// strand (a signal-touching subscriber unwound the scrub mid-walk, leaving
// `s2` carrying a destroyed widget) and measured which repairs worked. Both
// halves of that shape are gone and they are gone for DIFFERENT reasons, so
// the probe pins both:
//
//   * the signal-touching subscriber no longer unwinds anything (W1: the
//     emits are dispatched after the borrow drops), so arm (i) is a clean
//     teardown;
//   * an unwind out of the dispatch no longer strands anything either (W2:
//     the signal-side lists are scrubbed FIRST and the widget-side entry
//     removed LAST, and every dispatch happens after both). Arm (ii) drives
//     that directly with a subscriber that PANICS from `on_trace` — the one
//     user-code unwind vector this call still has — and pins that the index
//     is nonetheless completely scrubbed.
//
// Arm (ii) is the load-bearing one: `w2`'s assertion alone is greened by the
// W1 fix without the ordering ever being repaired (see `p2d` below), so the
// ordering needs a witness that does not depend on the emit re-entering.
#[test]
fn p2a_a_teardown_strands_no_edge_even_when_a_subscriber_unwinds() {
    let (touching, panicking, after_retry) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            // ---- (i) the historic vector: a signal-touching subscriber.
            let probe = Signal::new(7_i32);
            let s1 = Signal::new(1_i32);
            let s2 = Signal::new(2_i32);
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(9101).unwrap());
            SignalRuntime::subscribe_widget(w, &s1, FieldTag::LayoutAffecting);
            SignalRuntime::subscribe_widget(w, &s2, FieldTag::PaintOnly);
            install();
            {
                let p = probe.clone();
                arm_hook("signal::unsubscribe", move || {
                    let _ = p.peek();
                });
            }
            let panicked =
                catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w));
            let touching = (
                panicked.is_none(),
                SignalRuntime::widget_subscription_count(w),
                SignalRuntime::signal_widget_subscriber_count(&s1),
                SignalRuntime::signal_widget_subscriber_count(&s2),
            );

            // ---- (ii) the remaining unwind vector: a subscriber that PANICS
            // out of `on_trace`, on the FIRST record it sees.
            let t1 = Signal::new(1_i32);
            let t2 = Signal::new(2_i32);
            let pw = WidgetId::from_raw(std::num::NonZeroU64::new(9102).unwrap());
            SignalRuntime::subscribe_widget(pw, &t1, FieldTag::LayoutAffecting);
            SignalRuntime::subscribe_widget(pw, &t2, FieldTag::PaintOnly);
            arm_hook("signal::unsubscribe", || {
                panic!("PROBE: subscriber unwinds out of the unsubscribe dispatch")
            });
            let unwound =
                catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, pw));
            uninstall();
            let panicking = (
                unwound.is_some(),
                SignalRuntime::widget_subscription_count(pw),
                SignalRuntime::signal_widget_subscriber_count(&t1),
                SignalRuntime::signal_widget_subscriber_count(&t2),
            );
            // The documented repair call, with nothing installed: a no-op on a
            // fully scrubbed index.
            SignalRuntime::unregister_widget_subscriptions(None, pw);
            let after_retry = (
                SignalRuntime::widget_subscription_count(pw),
                SignalRuntime::signal_widget_subscriber_count(&t1),
                SignalRuntime::signal_widget_subscriber_count(&t2),
            );
            (touching, panicking, after_retry)
        });
        drop(scope);
        out
    });
    println!(
        "P2a: signal-touching subscriber (no panic, w, s1, s2) = {touching:?}; \
         PANICKING subscriber (unwound, w, t1, t2) = {panicking:?}; after retry \
         {after_retry:?}"
    );
    assert_eq!(
        touching,
        (true, 0, 0, 0),
        "PROBE: a signal-touching subscriber must no longer unwind the \
         teardown, and both signal-side lists must be scrubbed"
    );
    assert_eq!(
        panicking,
        (true, 0, 0, 0),
        "PROBE: a subscriber that PANICS out of the `signal::unsubscribe` \
         dispatch must still leave the index COMPLETELY scrubbed — the whole \
         mutation (both signal-side lists AND the widget-side entry) is \
         applied under one borrow before any record is dispatched, so no \
         unwind out of user code can strand a destroyed widget on a live \
         signal. Got {panicking:?}."
    );
    assert_eq!(
        after_retry,
        (0, 0, 0),
        "PROBE: the documented repair call is a clean no-op afterwards"
    );
}

// P2b: does the stranded edge cause UNBOUNDED growth, as the finding claims,
// or a bounded per-write spurious mark that the frame drains?
#[test]
fn p2b_stranded_edge_dirty_mark_growth() {
    let samples = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let probe = Signal::new(7_i32);
            let s1 = Signal::new(1_i32);
            let s2 = Signal::new(2_i32);
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(9202).unwrap());
            SignalRuntime::subscribe_widget(w, &s1, FieldTag::LayoutAffecting);
            SignalRuntime::subscribe_widget(w, &s2, FieldTag::PaintOnly);
            install();
            {
                let p = probe.clone();
                arm_hook("signal::unsubscribe", move || {
                    let _ = p.peek();
                });
            }
            let _ = catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w));
            uninstall();

            let mut samples = Vec::new();
            for i in 0..5 {
                s2.set(100 + i);
                SignalRuntime::flush();
                let taken = SignalRuntime::take_pending_widget_dirty();
                samples.push(taken.len());
            }
            // and once more WITHOUT taking, to see whether it accumulates
            for i in 0..5 {
                s2.set(200 + i);
                SignalRuntime::flush();
            }
            let accumulated = SignalRuntime::take_pending_widget_dirty().len();
            samples.push(accumulated);
            samples
        });
        drop(scope);
        out
    });
    println!("P2b: per-write dirty-mark counts (last entry = 5 writes un-drained): {samples:?}");
}

// ---------------------------------------------------------------- W3 probes
// P3a: instrument the hostile `eq` so we can SEE what the nested flush does.
//
// **REWRITTEN by the W4-2 fix (RC-1).** Pre-fix this probe recorded the
// clobber MECHANISM in two measured halves: the nested `flush()` inside the
// comparison recomputed the derived to the current source (`seen_inside ==
// [100]`), and step 3's write-back then clobbered it back to the
// pre-comparison value (`final == (100, 2)`).
//
// The comparison runs in the derived closure's tail (`write_derived_memoized`
// is called by `f`), so a `flush()` from it is now a GUARDED NO-OP: it
// publishes nothing mid-round, which is precisely why there is nothing to
// clobber. Both halves therefore move, and they move in lockstep — that
// lockstep IS the fix, so both are pinned:
//
//   * `seen_inside == [1]` — the nested flush published NOTHING. The derived
//     still holds its pre-round value while its own recompute is in flight,
//     which is the only coherent thing a half-applied round can show.
//   * `final == (100, 100)` — the ENCLOSING flush converges the derived onto
//     the source the comparison wrote, i.e. byte-identical to the
//     no-nested-flush control `p3b_control_no_nested_flush_converges` below.
//     That equality with the control is the strong form of the claim: the
//     nested flush no longer changes the OUTCOME at all, only the (now empty)
//     work it does mid-round.
#[test]
fn p3a_memo_eq_nested_flush_publishes_nothing_and_the_outer_flush_converges() {
    let (seen_inside, final_src, final_derived, pending, compares) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let src = Signal::new(1_i32);
            let armed = Rc::new(Cell::new(false));
            let seen_inside: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let compares = Rc::new(Cell::new(0_usize));
            let stash: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));
            let d = derived_with_eq(
                {
                    let src = src.clone();
                    let armed = Rc::clone(&armed);
                    let seen_inside = Rc::clone(&seen_inside);
                    let compares = Rc::clone(&compares);
                    let stash = Rc::clone(&stash);
                    move |x: &i32, y: &i32| {
                        compares.set(compares.get() + 1);
                        if armed.get() {
                            armed.set(false);
                            src.set(100);
                            SignalRuntime::flush();
                            // What does the derived hold RIGHT NOW, after the
                            // nested flush and before step 3 finalizes?
                            if let Some(h) = stash.borrow().as_ref() {
                                seen_inside.borrow_mut().push(h.peek());
                            }
                        }
                        x == y
                    }
                },
                {
                    let src = src.clone();
                    move || src.get()
                },
            );
            *stash.borrow_mut() = Some(d.clone());
            SignalRuntime::flush();
            armed.set(true);
            src.set(2);
            SignalRuntime::flush();
            SignalRuntime::flush();
            let out = (
                seen_inside.borrow().clone(),
                src.peek(),
                d.peek(),
                SignalRuntime::has_pending(),
                compares.get(),
            );
            stash.borrow_mut().take();
            out
        });
        drop(scope);
        out
    });
    println!(
        "P3a: derived value observed INSIDE eq after the nested flush = \
         {seen_inside:?}; final (src, derived) = ({final_src}, {final_derived}); \
         has_pending = {pending}; compares = {compares}"
    );
    assert_eq!(
        seen_inside,
        vec![1],
        "PIN: a `flush()` from inside a derived recompute is a guarded no-op — \
         it publishes NOTHING, so the derived still reads its pre-round value \
         while its own recompute is in flight. (Pre-fix this read [100]: the \
         nested flush recomputed the derived mid-round, and step 3's \
         write-back then clobbered the fresh value back to 2.)"
    );
    assert_eq!(
        (final_src, final_derived),
        (100, 100),
        "PIN: the ENCLOSING flush converges the derived onto the source the \
         comparison wrote — byte-identical to the no-nested-flush control \
         `p3b_control_no_nested_flush_converges`. The nested flush no longer \
         changes the outcome at all. (Pre-fix this read (100, 2).)"
    );
    assert!(!pending, "PROBE: the graph reports itself quiescent");
}

// P3b: is the same stale write-back reachable WITHOUT `flush()` inside `eq` —
// e.g. by an `eq` that only writes the source (the auditor's own control)?
#[test]
fn p3b_control_no_nested_flush_converges() {
    let (src_v, d_v) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let src = Signal::new(1_i32);
            let armed = Rc::new(Cell::new(false));
            let d = derived_with_eq(
                {
                    let src = src.clone();
                    let armed = Rc::clone(&armed);
                    move |x: &i32, y: &i32| {
                        if armed.get() {
                            armed.set(false);
                            src.set(100);
                        }
                        x == y
                    }
                },
                {
                    let src = src.clone();
                    move || src.get()
                },
            );
            SignalRuntime::flush();
            armed.set(true);
            src.set(2);
            SignalRuntime::flush();
            (src.peek(), d.peek())
        });
        drop(scope);
        out
    });
    println!("P3b: no-nested-flush control = ({src_v}, {d_v})");
    assert_eq!((src_v, d_v), (100, 100));
}

// ---------------------------------------------------------------- W4 probes
// P4a: THE load-bearing severity claim — does a PURE-DERIVED, ACYCLIC pipeline
// trip the iteration cap on THIS tree (post `3ec60e179`)? Wave 4 claimed 17
// links. Test chains of increasing length.
#[test]
fn p4a_does_an_acyclic_pure_derived_chain_trip_the_cap_here() {
    let results = on_main(|| {
        let mut out: Vec<(usize, bool)> = Vec::new();
        for n in [4_usize, 8, 12, 17, 20, 30] {
            let scope = SignalScope::new();
            let tripped = scope.run(|| {
                let src = Signal::new(0_i32);
                let mut chain: Vec<ReadSignal<i32>> = Vec::new();
                let first = derived({
                    let src = src.clone();
                    move || src.get() + 1
                });
                chain.push(first);
                for _ in 1..n {
                    let prev = chain.last().unwrap().clone();
                    chain.push(derived(move || prev.get() + 1));
                }
                // one "summary" derived reading every link (the wave-4 shape)
                let all: Vec<ReadSignal<i32>> = chain.clone();
                let summary = derived(move || all.iter().map(|c| c.get()).sum::<i32>());
                SignalRuntime::flush();
                src.set(1);
                let msg = catch_msg(SignalRuntime::flush);
                let tripped = msg.as_deref().is_some_and(|m| m.contains("cycle detected"));
                drop(summary);
                drop(chain);
                drop(src);
                tripped
            });
            drop(scope);
            SignalRuntime::drain_graveyard();
            out.push((n, tripped));
        }
        out
    });
    println!("P4a: (chain length, cap tripped) = {results:?}");
}

// P4b — REWRITTEN (open-ledger card 7). Authored as a REPRODUCTION, it asserted
// the defect: `after_panic > after_explicit_drain`, i.e. "the graveyard was NOT
// drained on the cycle-panic unwind path". W4-RD-4's fix makes the reclaim an
// RAII guard (`ReclaimOnExit` in `flush_serving`), so it now runs on the
// debug-cycle-panic unwind exactly as on the normal exit, and that expectation
// is the defect and not the record.
//
// Re-pointed at the FIXED contract in the same construction, and stronger:
// equality alone could be satisfied by a drain that never ran on EITHER path,
// so the probe now also pins that the doomed cell is genuinely gone — the
// reclaim happened, it was not merely consistent.
#[test]
fn p4b_the_cycle_panic_unwind_still_reaches_the_graveyard_drain() {
    let (after_panic, after_explicit_drain) = on_main(|| {
        SignalRuntime::drain_graveyard();
        let base = SignalRuntime::signal_count();
        let scope = SignalScope::new();
        let out = scope.run(|| {
            // mint + drop a handle so a cell is sitting on the graveyard,
            // then trip the cap in the same flush.
            let a = Signal::new(0_i32);
            let e = openapp_signals::guarded_effect({
                let a = a.clone();
                move || {
                    let v = a.get();
                    a.set(v + 1);
                }
            });
            {
                let doomed = Signal::new(99_i32);
                assert_eq!(doomed.peek(), 99);
            } // last handle dropped -> graveyard
            let _ = catch_msg(SignalRuntime::flush);
            let after_panic = SignalRuntime::signal_count();
            SignalRuntime::drain_graveyard();
            let after_drain = SignalRuntime::signal_count();
            drop(e);
            drop(a);
            (after_panic, after_drain)
        });
        drop(scope);
        SignalRuntime::drain_graveyard();
        println!("P4b: base signal_count = {base}");
        out
    });
    println!("P4b: signal_count right after the cycle panic = {after_panic}, after an explicit drain = {after_explicit_drain}");
    assert_eq!(
        after_panic, after_explicit_drain,
        "FIXED CONTRACT (W4-RD-4): the debug cycle panic unwinds out of \
         `flush_serving`, and the reclaim point must still run — an explicit \
         drain afterwards must therefore find nothing left to do. \
         after_panic={after_panic}, after_explicit_drain={after_explicit_drain}. \
         A strict inequality here is the pre-fix signature: the reclaim was a \
         bare trailing statement the unwind jumped past, which also made debug \
         and release DIVERGE on cell count for one cycling flush."
    );
    assert_eq!(
        after_panic, 1,
        "…and the drain genuinely RAN: only the cycling `a` remains. Equality \
         above would be satisfied just as well by a drain that never ran on \
         either path, so the absolute count is what proves the reclaim \
         happened. (`a` and its effect are still held here; `doomed` is the \
         cell that must be gone.)"
    );
}

// P4c: what does LeakCheck report when the body has a genuine reactive CYCLE
// vs when the body merely leaks? (isolates "swallowed verdict" from "correct
// cycle report").
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). DEBUG-ONLY BY
// DESIGN: the observable below is the ARCH §4.3 cap/round-budget REPORT, which
// is a `panic!` in debug and a bare `log::error!` + return in release. A
// `catch_msg(flush)` therefore yields `Some(report)` in debug and `None` in
// release by construction, and this arm reads that `Some`. The RELEASE side of
// the same contract — the flush TERMINATES, quarantines, and makes no further
// progress — is pinned by
// `harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs` and by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[cfg(debug_assertions)]
#[test]
fn p4c_leakcheck_message_shapes() {
    let (cyclic, plain) = on_main(|| {
        let held: Rc<RefCell<Vec<Signal<i32>>>> = Rc::new(RefCell::new(Vec::new()));
        let keep: Rc<RefCell<Vec<openapp_signals::EffectHandle>>> =
            Rc::new(RefCell::new(Vec::new()));
        let cyclic = {
            let held = Rc::clone(&held);
            let keep = Rc::clone(&keep);
            catch_msg(move || {
                LeakCheck::around(move || {
                    held.borrow_mut().push(Signal::new(1_i32));
                    let a = Signal::new(0_i32);
                    let e = openapp_signals::guarded_effect({
                        let a = a.clone();
                        move || {
                            let v = a.get();
                            a.set(v + 1);
                        }
                    });
                    keep.borrow_mut().push(e);
                    held.borrow_mut().push(a);
                });
            })
        };
        drop(keep);
        held.borrow_mut().clear();
        let h2: Rc<RefCell<Vec<Signal<i32>>>> = Rc::new(RefCell::new(Vec::new()));
        let plain = {
            let h2 = Rc::clone(&h2);
            catch_msg(move || {
                LeakCheck::around(move || {
                    h2.borrow_mut().push(Signal::new(1_i32));
                });
            })
        };
        drop(h2);
        (cyclic, plain)
    });
    println!("P4c cyclic-body message:\n{cyclic:?}\n");
    println!("P4c plain-leak message:\n{plain:?}\n");
    assert!(cyclic
        .as_deref()
        .is_some_and(|m| m.contains("cycle detected")));
    assert!(plain
        .as_deref()
        .is_some_and(|m| m.contains("LeakCheck detected leaked reactive cells")));
}

// ---------------------------------------------------------------- W5 probes
// P5a: reproduce the sentinel/arena divergence, and check whether the gap is
// exactly the graveyard backlog (i.e. a drain closes it).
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
fn p5a_sentinel_vs_arena_gap_is_the_graveyard() {
    let (cells_before_drain, sentinel_before, cells_after_drain, sentinel_after) = on_main(|| {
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
        leak_sentinel::set_threshold_for_test(1000);
        SignalRuntime::drain_graveyard();
        let src = Signal::new(0_i32);
        for _ in 0..20 {
            let d = derived_with_eq(|a: &i32, b: &i32| a == b, {
                let src = src.clone();
                move || src.get()
            });
            assert_eq!(d.peek(), 0);
        }
        let sum = |()| -> usize {
            leak_sentinel::site_table()
                .iter()
                .filter(|r| matches!(r.kind, leak_sentinel::MintKind::Signal))
                .map(|r| r.live_count)
                .sum()
        };
        let cells_before_drain = SignalRuntime::signal_count();
        let sentinel_before = sum(());
        SignalRuntime::drain_graveyard();
        let cells_after_drain = SignalRuntime::signal_count();
        let sentinel_after = sum(());
        drop(src);
        SignalRuntime::drain_graveyard();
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
        (
            cells_before_drain,
            sentinel_before,
            cells_after_drain,
            sentinel_after,
        )
    });
    println!(
        "P5a: before drain (arena {cells_before_drain}, sentinel {sentinel_before}); \
         after drain (arena {cells_after_drain}, sentinel {sentinel_after})"
    );
    assert_eq!(
        (cells_after_drain, sentinel_after),
        (1, 1),
        "PROBE: after a drain the two numbers agree — the whole gap is the \
         graveyard backlog"
    );
}

// P2c: does the strand cause UNBOUNDED growth of the signal-side list across
// repeated teardowns of DIFFERENT widget ids? (the fair version of the claim)
#[test]
fn p2c_repeated_stranding_grows_the_signal_side_list() {
    let (subs_after, dirty_after) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let probe = Signal::new(7_i32);
            let s1 = Signal::new(1_i32);
            let s2 = Signal::new(2_i32);
            install();
            {
                let p = probe.clone();
                arm_hook("signal::unsubscribe", move || {
                    let _ = p.peek();
                });
            }
            for i in 0..50_u64 {
                let w = WidgetId::from_raw(std::num::NonZeroU64::new(30_000 + i).unwrap());
                SignalRuntime::subscribe_widget(w, &s1, FieldTag::LayoutAffecting);
                SignalRuntime::subscribe_widget(w, &s2, FieldTag::PaintOnly);
                let _ = catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w));
            }
            uninstall();
            SignalRuntime::take_pending_widget_dirty();
            s2.set(999);
            SignalRuntime::flush();
            (
                SignalRuntime::signal_widget_subscriber_count(&s2),
                SignalRuntime::take_pending_widget_dirty().len(),
            )
        });
        drop(scope);
        out
    });
    println!(
        "P2c: after 50 stranded teardowns, s2.widget_subscribers = {subs_after}; \
         dirty marks produced by one write to s2 = {dirty_after}"
    );
}

// P3c: is the SAME stale write-back reachable from a DERIVED BODY that drives
// a nested flush? The body has ALWAYS run outside the borrow (`run_computation`
// releases before it calls user code), so if this reproduces, the defect
// PREDATES `6ec897697` and is not a displacement caused by the hoist.
#[test]
fn p3c_stale_writeback_from_a_derived_body_nested_flush() {
    let (src_v, d_v, pending) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let src = Signal::new(1_i32);
            let armed = Rc::new(Cell::new(false));
            let d = derived({
                let src = src.clone();
                let armed = Rc::clone(&armed);
                move || {
                    let v = src.get();
                    if armed.get() {
                        armed.set(false);
                        src.set(100);
                        SignalRuntime::flush();
                    }
                    v
                }
            });
            SignalRuntime::flush();
            armed.set(true);
            src.set(2);
            SignalRuntime::flush();
            SignalRuntime::flush();
            (src.peek(), d.peek(), SignalRuntime::has_pending())
        });
        drop(scope);
        out
    });
    println!("P3c: derived-BODY nested flush -> (src {src_v}, derived {d_v}), pending {pending}");
}

// P3d: and the plain `Signal::update` analogue — a closure that drives a nested
// flush. `update` clones out / runs outside / writes back, exactly the shape
// `write_derived_memoized` was refactored INTO, and it predates this wave.
#[test]
fn p3d_update_closure_nested_flush_writeback() {
    let (a_v, d_v) = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let a = Signal::new(1_i32);
            let d = derived({
                let a = a.clone();
                move || a.get() * 10
            });
            SignalRuntime::flush();
            a.update({
                let a2 = a.clone();
                move |v| {
                    *v = 5;
                    a2.set(50);
                    SignalRuntime::flush();
                }
            });
            SignalRuntime::flush();
            (a.peek(), d.peek())
        });
        drop(scope);
        out
    });
    println!("P3d: update-closure nested flush -> (a {a_v}, derived {d_v})");
}

// P2d: WITNESS-QUALITY probe. If W1 is fixed (the emit hoisted out of the
// borrow) the loop no longer unwinds, so `w2`'s attack arm reaches (0,0,0)
// and `w2` turns GREEN — even though the non-atomic ordering it names is
// untouched. Simulated here by a subscriber that is dispatched but does not
// re-enter: the teardown completes and every list is scrubbed.
#[test]
fn p2d_w2_is_greened_by_the_w1_fix_alone() {
    let counts = on_main(|| {
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let s1 = Signal::new(1_i32);
            let s2 = Signal::new(2_i32);
            let w = WidgetId::from_raw(std::num::NonZeroU64::new(40_001).unwrap());
            SignalRuntime::subscribe_widget(w, &s1, FieldTag::LayoutAffecting);
            SignalRuntime::subscribe_widget(w, &s2, FieldTag::PaintOnly);
            install();
            let hits = Rc::new(Cell::new(0_usize));
            {
                let h = Rc::clone(&hits);
                arm_hook("signal::unsubscribe", move || h.set(h.get() + 1));
            }
            let panicked =
                catch_msg(move || SignalRuntime::unregister_widget_subscriptions(None, w));
            uninstall();
            (
                panicked.is_none(),
                hits.get(),
                SignalRuntime::widget_subscription_count(w),
                SignalRuntime::signal_widget_subscriber_count(&s1),
                SignalRuntime::signal_widget_subscriber_count(&s2),
            )
        });
        drop(scope);
        out
    });
    println!(
        "P2d: (no panic, subscriber hits, widget_count, s1, s2) = {counts:?} — \
         a dispatched-but-non-reentrant subscriber leaves w2's assertion \
         SATISFIED, so w2 flips green on the W1 fix alone"
    );
    assert_eq!(counts, (true, 2, 0, 0, 0));
}
