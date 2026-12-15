//! VERIFY pass over wave-5 surface "derived-unit-ownership" (auditor file
//! `adv_break_v2_wave5_derived_unit.rs`). Default position: the findings are
//! WRONG. These probes try to REFUTE them.
//!
//! Hypotheses under test:
//!
//! * H1 — the "immortal computation" leak the auditor calls a DISPLACEMENT of
//!   BUG #06 is actually PRE-EXISTING and unchanged in magnitude: pre-fix, a
//!   flush-driven mint resolved to the never-disposed DEFAULT scope, which is
//!   equally immortal. If the same leak count reproduces today through a
//!   default-scope-owned body (`root_effect`), the fix did not create the leak.
//! * H2 — what DID change is observability: the default-scope variant is
//!   sentinel-visible, the dropped-scope variant is not.
//! * H3 — the leak requires `persist()`; a retained/ dropped `EffectHandle`
//!   reclaims normally, so the defect is narrower than "any mint".
//! * H4 — realism of w1/w2: they need a `derived` body that registers effects,
//!   which ARCH §4.3 calls impure. w4's shape needs only effects.
//! * H5 — the realistic rebuild idiom (drop old scope, build the replacement
//!   INSIDE a fresh scope) does not leak, so w4's shape is narrower than "the
//!   ordinary rebuild idiom".
//! * H6 — does the dead pinned owner corrupt anything beyond the sweep list
//!   (e.g. `current_scope()` handing out a `ScopeId` for a dropped scope)?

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
    current_scope, derived, effect, guarded_effect, leak_sentinel, root_effect, ReadSignal, Signal,
    SignalRuntime, SignalScope,
};

use openapp_test_worker::on_main;

fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

fn orphaned_derived<F>(body: F) -> ReadSignal<i32>
where
    F: Fn() -> i32 + 'static,
{
    let scope = SignalScope::new();
    scope.run(move || derived(body))
}

// =========================================================================
// H1 — is the leak NEW, or does the pre-fix owner (the DEFAULT scope) leak
//      exactly as much?
// =========================================================================
//
// Pre-fix, `run_computation` did NOT push `ComputationCell::scope`
// (`git show 8a19219ef^:.../graph.rs` has no push), so `current_scope()` was
// `None` inside `flush_graph` and `current_or_default_scope_key` — byte-for-byte
// identical pre- and post-fix — fell through to `rt.default_scope()`. That
// scope is NEVER disposed. So the pre-fix flush-run copies were immortal too.
//
// `root_effect` pins the default scope as its owner, so a `root_effect` whose
// body mints `effect(..).persist()` per re-run reproduces EXACTLY the pre-fix
// ownership of w1's arm. If it leaks the same 64, the leak MAGNITUDE is not
// something `8a19219ef` introduced.
//
// # REWRITTEN once w1/w4 were fixed — and it is a STRONGER pin now
//
// The probe originally asserted BOTH arms leak `WRITES`, which was true and is
// the reason H1 was recorded as "not a new magnitude". `EffectHandle::persist`
// is now TOTAL (W5-DU): it hands sole ownership to the owning scope, and when
// there is no such scope it disposes the effect instead of throwing the last
// owner away. So arm (b) — the DROPPED-scope owner — settles to zero.
//
// Arm (a) deliberately does NOT, and asserting that is the point of keeping
// this probe: `root_effect` homes in the never-disposed DEFAULT scope, which
// is a live, declared owner and the documented app-lifetime escape hatch.
// A "fix" that made `persist` dispose whenever it could not find a droppable
// owner would silently kill every `root_effect(..).persist()` /
// `root_effect_forever` in the framework, and this arm is what catches it.
// The two arms together pin the exact boundary: no owner ⇒ disposed; the
// default scope IS an owner ⇒ immortal, on purpose.
#[test]
fn v1_the_default_scope_owner_leaks_exactly_as_many_immortal_computations() {
    on_main(|| {
        const WRITES: i32 = 64;

        // (a) PRE-FIX-EQUIVALENT ownership: owner = the default scope.
        let (s0, c0) = settled();
        {
            let src = Signal::new(0_i32);
            root_effect({
                let src = src.clone();
                move || {
                    if src.get() > 0 {
                        effect(|| {});
                    }
                }
            });
            for i in 1..=WRITES {
                src.set(i);
                SignalRuntime::flush();
            }
        }
        let (s1, c1) = settled();
        let default_owner_leak = c1 - c0;

        // (b) POST-FIX shape: owner = a DROPPED scope (the auditor's w1 arm).
        let (s2, c2) = settled();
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
            drop(d);
        }
        let (s3, c3) = settled();
        let dead_owner_leak = c3 - c2;

        eprintln!(
            "H1: default-scope owner leaked {default_owner_leak} computations \
             (+{} signals); dead-scope owner leaked {dead_owner_leak} \
             computations (+{} signals)",
            s1 - s0,
            s3 - s2
        );
        assert_eq!(
            default_owner_leak,
            WRITES as usize + 1,
            "the default-scope owner (the PRE-FIX resolution) must leak one \
             persisted effect per re-run plus the root effect itself"
        );
        assert_eq!(
            dead_owner_leak, 0,
            "a mint whose resolved owner scope was ALREADY DROPPED must not \
             leak: `EffectHandle::persist` has no owner to hand the effect to \
             there, so it disposes it (W5-DU). Got +{dead_owner_leak} \
             computations after every handle, scope and derived in the arm was \
             gone — compare arm (a), the never-disposed default scope, which \
             leaks {default_owner_leak} BY DESIGN."
        );
    });
}

// =========================================================================
// H2 — the observability delta. Same call, same threshold, two owners.
// =========================================================================
//
// This is the part of the auditor's story that IS specific to `8a19219ef`.
// Pre-fix the flush-run copies landed in the default scope, which the leak
// sentinel watches; post-fix they land in a dropped scope, which it did not.
//
// # REWRITTEN once the sentinel filter was fixed — and it is STRONGER now
//
// The probe originally asserted the dropped-scope owner produces NO warning,
// which is what it measured and what made the observability delta real. The
// sentinel's filter now tests scope EXISTENCE rather than scope IDENTITY
// (W5-DU), so BOTH owners are seen. Asserting "both warn" alone would be
// weaker than the original, so this pins the thing that actually matters: the
// two are DIFFERENT bug reports and must not be collapsed into one message.
// A dropped-scope mint is an ownership mistake ("the scope you registered
// into was already gone"); a default-scope mint is a retained-handle
// judgement call. A fix that widened the filter by reusing the default-scope
// wording would green a "both warn" assertion and still mis-diagnose every
// dropped-scope site — this arm fails it.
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
fn v2_the_sentinel_sees_the_default_scope_owner_and_not_the_dropped_one() {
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

        // (a) owner = default scope (pre-fix resolution).
        leak_sentinel::begin_capture_for_test();
        {
            let src = Signal::new(0_i32);
            root_effect({
                let src = src.clone();
                move || {
                    if src.get() > 0 {
                        effect(|| {});
                    }
                }
            });
            for i in 1..=10 {
                src.set(i);
                SignalRuntime::flush();
            }
        }
        let default_warnings = leak_sentinel::take_captured_warnings_for_test();

        // (b) owner = dropped scope (post-fix resolution).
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
        let dead_warnings = leak_sentinel::take_captured_warnings_for_test();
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

        eprintln!(
            "H2: default-scope owner produced {} warning(s) {:?}; dropped-scope \
             owner produced {} warning(s)",
            default_warnings.len(),
            default_warnings,
            dead_warnings.len()
        );
        assert!(
            !default_warnings.is_empty(),
            "precondition: the sentinel is armed for the default-scope owner"
        );
        assert!(
            !dead_warnings.is_empty(),
            "the dropped-scope owner must be VISIBLE to the sentinel: its \
             declared owner was swept before the mint ran, so the exclusion's \
             premise (\"a mint inside an explicit user scope has a declared \
             owner\") is false exactly there. Got no warning."
        );
        assert!(
            dead_warnings
                .iter()
                .all(|w| w.contains("ALREADY BEEN DROPPED")),
            "a dropped-scope mint must get its OWN diagnosis, not the \
             default-scope one — they are different bug reports with different \
             fixes. Got: {dead_warnings:?}"
        );
        assert!(
            default_warnings
                .iter()
                .all(|w| !w.contains("ALREADY BEEN DROPPED")),
            "and the default-scope diagnosis must not be re-worded into the \
             dropped-scope one. Got: {default_warnings:?}"
        );
    });
}

// =========================================================================
// H3 — does the leak need `persist()`?
// =========================================================================
//
// If a merely-dropped `EffectHandle` also leaked, the defect would be far
// broader. It does not: `EffectHandle::drop` disposes directly by key and never
// consults the scope, so the dead pinned owner is irrelevant to it.
#[test]
fn v3_an_orphan_body_that_does_not_persist_leaks_nothing() {
    on_main(|| {
        let (s0, c0) = settled();
        {
            let src = Signal::new(0_i32);
            let d = orphaned_derived({
                let src = src.clone();
                move || {
                    let v = src.get();
                    if v > 0 {
                        let _h = guarded_effect(|| {}); // handle dropped at end of block
                    }
                    v
                }
            });
            for i in 1..=32 {
                src.set(i);
                SignalRuntime::flush();
            }
            drop(d);
        }
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (0, 0),
            "an effect whose handle is dropped is reclaimed by the handle, not \
             by the sweep — the dead pinned owner cannot strand it"
        );

        // …and a nested `derived` minted from an orphan body is handle-owned
        // too, so it is likewise immune.
        let (s2, c2) = settled();
        {
            let src = Signal::new(0_i32);
            let kept: Rc<RefCell<Vec<ReadSignal<i32>>>> = Rc::new(RefCell::new(Vec::new()));
            let d = orphaned_derived({
                let (src, kept) = (src.clone(), Rc::clone(&kept));
                move || {
                    let v = src.get();
                    if v > 0 {
                        let inner = derived(move || 1_i32);
                        kept.borrow_mut().push(inner);
                    }
                    v
                }
            });
            for i in 1..=8 {
                src.set(i);
                SignalRuntime::flush();
            }
            drop(d);
            kept.borrow_mut().clear();
        }
        let (s3, c3) = settled();
        assert_eq!(
            (s3 - s2, c3 - c2),
            (0, 0),
            "a nested derived minted from an orphan body retires with its handle"
        );
    });
}

// =========================================================================
// H5 — how narrow is w4's "ordinary rebuild idiom" claim?
// =========================================================================
//
// The idiom ARCH §12 actually describes is: drop the old child `SignalScope`
// AND build the replacement under a FRESH one. That does not leak. The leaking
// variant is specifically "drop my scope, then mint with no scope active".
#[test]
fn v4_the_rebuild_idiom_that_uses_a_fresh_scope_does_not_leak() {
    on_main(|| {
        let (s0, c0) = settled();
        {
            let src = Signal::new(0_i32);
            let old: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));
            let new: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));
            let outer = SignalScope::new();
            outer.run({
                let (src, old, new) = (src.clone(), Rc::clone(&old), Rc::clone(&new));
                move || {
                    effect(move || {
                        if src.get() > 0 {
                            old.borrow_mut().take(); // tear the old subtree down
                            let fresh = SignalScope::new(); // …and build the new one
                            fresh.run(|| effect(|| {})); //    under a fresh scope
                            *new.borrow_mut() = Some(fresh);
                        }
                    });
                }
            });
            *old.borrow_mut() = Some(SignalScope::new());
            src.set(1);
            SignalRuntime::flush();
            new.borrow_mut().take();
            drop(outer);
        }
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (0, 0),
            "the ARCH §12 rebuild idiom — drop the old child scope, build the \
             replacement INSIDE a fresh one — is unaffected by the dead pinned \
             owner"
        );
    });
}

// =========================================================================
// H5b — but the leaking variant DOES scale per rebuild.
// =========================================================================
//
// w4 shows one leaked computation. Confirm it is genuinely per-rebuild
// unbounded rather than a one-shot.
//
// # REWRITTEN once w4 was fixed
//
// The probe's job was to establish SCALE: is w4's single leaked computation a
// one-shot, or one per rebuild? It measured 25/25 — per rebuild, unbounded.
// The pin is inverted rather than deleted, because the scale question survives
// the fix and is the only arm in this file that asks it: a repair that only
// handled the FIRST occurrence (say, by re-homing a scope once at teardown
// instead of answering the ownership question at every `persist`) would leave
// 24 of these behind, and w4 — which rebuilds exactly once — would not notice.
#[test]
fn v5_the_w4_shape_leaks_one_computation_per_rebuild() {
    on_main(|| {
        const REBUILDS: usize = 25;
        let (s0, c0) = settled();
        for _ in 0..REBUILDS {
            let src = Signal::new(0_i32);
            let slot: Rc<RefCell<Option<SignalScope>>> = Rc::new(RefCell::new(None));
            let scope = SignalScope::new();
            scope.run({
                let (src, slot) = (src.clone(), Rc::clone(&slot));
                move || {
                    effect(move || {
                        if src.get() > 0 {
                            slot.borrow_mut().take();
                            effect(|| {});
                        }
                    });
                }
            });
            *slot.borrow_mut() = Some(scope);
            src.set(1);
            SignalRuntime::flush();
        }
        let (s1, c1) = settled();
        eprintln!(
            "H5b: {REBUILDS} rebuilds left +{} computations, +{} signals",
            c1 - c0,
            s1 - s0
        );
        assert_eq!(
            c1 - c0,
            0,
            "EVERY rebuild must settle, not just the first: {REBUILDS} \
             tear-down-then-mint cycles left +{} computations. `persist` \
             answers the ownership question at each call (W5-DU), so the \
             count must be flat in the number of rebuilds — a repair that \
             handles only the first occurrence fails here while w4, which \
             rebuilds once, still passes.",
            c1 - c0
        );
    });
}

// =========================================================================
// H7 — WITNESS QUALITY: would the auditor's own suggested fix GREEN w1/w2/w4?
// =========================================================================
//
// The primary suggested repair is: "have `current_or_default_scope_key` fall
// through to `rt.default_scope()` when the stack top no longer resolves".
// `root_effect` IS that fallback expressed through public API — it homes the
// registration in the never-disposed default scope. If the mint still leaks
// under that ownership, then w1/w2/w4 — which assert (0, 0) — stay RED after
// the fix they ask for, i.e. they are un-greenable as written.
//
// There is also no public API to dispose the default scope
// (`SignalRuntime` exposes only `scope_count()`), so nothing downstream can
// reclaim it either.
#[test]
fn v7_the_suggested_default_scope_fallback_would_leave_w1_red() {
    on_main(|| {
        const WRITES: i32 = 64;
        let (s0, c0) = settled();
        {
            let src = Signal::new(0_i32);
            let d = orphaned_derived({
                let src = src.clone();
                move || {
                    let v = src.get();
                    if v > 0 {
                        // Exactly what "fall through to rt.default_scope()"
                        // would produce at this mint site.
                        root_effect(|| {});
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
        let (s1, c1) = settled();
        eprintln!(
            "H7: with the mint explicitly homed in the DEFAULT scope, \
             +{} computations, +{} signals remain",
            c1 - c0,
            s1 - s0
        );
        assert_eq!(
            c1 - c0,
            WRITES as usize,
            "the recommended repair re-homes the mint into a scope that is \
             never disposed — the computations are still immortal, so w1's \
             `(0, 0)` assertion cannot go green under it"
        );
    });
}

// =========================================================================
// H8 — new-hazard probe the auditor did not run: a PANIC out of an orphaned
//      derived's body must not corrupt the pinned-owner stack.
// =========================================================================
//
// `run_computation` pushes the owner and pops it in `PopOnDrop`, with a
// `debug_assert_eq!(popped_scope, Some(self.owner))`. If an unwind out of a
// body whose pinned owner is DEAD could desynchronise that stack, a later mint
// would resolve to an arbitrary scope. Try to drive it.
#[test]
fn v8_a_panic_out_of_an_orphan_body_leaves_the_owner_stack_balanced() {
    on_main(|| {
        let src = Signal::new(0_i32);
        let boom = Rc::new(Cell::new(false));
        let d = orphaned_derived({
            let (src, boom) = (src.clone(), Rc::clone(&boom));
            move || {
                let v = src.get();
                if boom.get() {
                    panic!("orphan body exploded");
                }
                v
            }
        });
        boom.set(true);
        src.set(1);
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let r = std::panic::catch_unwind(AssertUnwindSafe(SignalRuntime::flush));
        std::panic::set_hook(prev);
        assert!(r.is_err(), "precondition: the flush unwound");

        // After the unwind, a top-level mint must resolve to the DEFAULT scope
        // (an empty explicit stack), not to a stranded dangling owner.
        assert!(
            current_scope().is_none(),
            "the pinned owner must have been popped by `PopOnDrop` — a \
             stranded entry would make every later top-level mint resolve to a \
             dead scope"
        );
        let (s0, c0) = settled();
        {
            let scope = SignalScope::new();
            scope.run(|| effect(|| {}));
        }
        let (s1, c1) = settled();
        assert_eq!(
            (s1 - s0, c1 - c0),
            (0, 0),
            "a scoped effect minted after the unwind must still be swept by \
             its own scope"
        );
        boom.set(false);
        drop(d);
        drop(src);
    });
}

// =========================================================================
// H6 — does the dangling key escape into the PUBLIC `current_scope()`?
// =========================================================================
//
// `current_scope()` is public and documented to return the active explicit
// scope. During an orphaned derived's re-run it used to return the pinned owner
// — a `ScopeId` naming a scope that was dropped.
//
// RE-POLARISED (open-ledger card 7). This probe pinned that behaviour as the
// record; wave 6's `w2` asserted the opposite polarity on the SAME observable,
// so the corpus could not be green in any source state (that conflict is itself
// a finding — `wave6_doctrine_verify::w1`, which offers two resolutions and
// asserts nothing about which is right). Resolution (b) was taken: the liveness
// filter landed in `scope::current_scope`, and this pin is re-polarised in the
// same commit.
//
// Why (b) and not "withdraw wave 6's w2": a `ScopeId` for a scope that no
// longer exists names nothing, and is indistinguishable from a live one to any
// consumer that keys on it. `None` is the honest answer, and it is what the
// accessor's own rustdoc already promises ("the active explicit scope").
// The pin is kept at full strength — the build-time id is still captured and
// still asserted non-`None`, so a filter that simply returned `None` always
// would NOT pass this test.
#[test]
fn v6_current_scope_does_not_hand_out_an_id_for_an_already_dropped_scope() {
    on_main(|| {
        let src = Signal::new(0_i32);
        let seen: Rc<RefCell<Vec<Option<openapp_signals::ScopeId>>>> =
            Rc::new(RefCell::new(Vec::new()));
        let outside_before = current_scope();

        let scope_id_at_build: Rc<Cell<Option<openapp_signals::ScopeId>>> =
            Rc::new(Cell::new(None));
        let d = {
            let scope = SignalScope::new();
            let sid = Rc::clone(&scope_id_at_build);
            scope.run({
                let (src, seen) = (src.clone(), Rc::clone(&seen));
                move || {
                    sid.set(current_scope());
                    derived(move || {
                        seen.borrow_mut().push(current_scope());
                        src.get()
                    })
                }
            })
        };
        src.set(1);
        SignalRuntime::flush();
        let during_rerun = *seen.borrow().last().unwrap();

        eprintln!(
            "H6: outside={outside_before:?} at-build={:?} during-orphan-rerun={during_rerun:?} \
             live scope_count={}",
            scope_id_at_build.get(),
            SignalRuntime::scope_count()
        );
        assert!(
            outside_before.is_none(),
            "precondition: no explicit scope outside"
        );
        // The accessor genuinely reports a LIVE explicit scope — otherwise
        // `during_rerun == None` below would be satisfied by an accessor that
        // had simply stopped working.
        assert!(
            scope_id_at_build.get().is_some(),
            "CONTROL: inside a live `SignalScope::run`, `current_scope()` must \
             report that scope. Without this arm the assertion below passes for \
             an accessor that returns `None` unconditionally."
        );
        assert_eq!(
            during_rerun,
            None,
            "FIXED CONTRACT (W6-D3): `current_scope()` inside an ORPHANED \
             derived's re-run must NOT hand out the pinned registration owner. \
             That scope has been dropped — only the default scope remains live \
             (asserted below) — so the `ScopeId` it used to return named \
             nothing, while being indistinguishable from a live one. \
             `graph::run_computation` still pushes the registration scope (N4 \
             ownership determinism depends on it); the filter is on this \
             REPORTING accessor only. Observed {during_rerun:?}, build-time id \
             {:?}.",
            scope_id_at_build.get()
        );
        assert_eq!(
            SignalRuntime::scope_count(),
            1,
            "…and the only live scope is the never-disposed default one"
        );
        drop(d);
        drop(src);
    });
}
