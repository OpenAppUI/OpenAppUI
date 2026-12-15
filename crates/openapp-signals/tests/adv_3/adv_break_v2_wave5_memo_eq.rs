//! ADVERSARIAL BREAK-IT suite, WAVE 5 — the **memo-equality tier**: `MemoEq` /
//! `ReflexiveEq` / `reflexive_eq!` / `memo_eq_fields!` / `derived_with_eq`
//! (branch `sv2-wave5`, pinned at `c9774c9c5`).
//!
//! Waves 1-4 broke this crate 36 ways. Five fix commits then landed. This wave
//! attacks ONE of them from behind: the total-equality tier that closed wave-3
//! finding **P1** ("NaN defeats the memo because `PartialEq` is not
//! reflexive"), landed by `bbf74479b` and re-homed into `openapp-geo` by
//! `c9774c9c5`. The question is not "does P1 stay fixed" — it does, and `g7`
//! pins it — but what the NEW machinery does when it is handed a
//! hostile-but-legal impl, and whether its own doctrine text is true.
//!
//! The claims under attack, quoted from the crate's and the docs' own text:
//!
//! 1. `derived_with_eq` rustdoc, derived.rs:140-142 — *"Like `eq` inside
//!    `derived`, the comparison runs with **no graph borrow held**, so it may
//!    freely read, write, mint or drop signals (C-1 / P2)."* The same promise
//!    is restated at the call site, signal.rs:1115-1116: *"the memo
//!    comparison, with NO borrow held. `eq` is user code (C-1 / P2): it may
//!    read, write, mint or drop signals."*
//! 2. `docs/ARCHITECTURE.md` §4.2, "Where the memo equality lives, and why"
//!    (**BINDING**) — *"(2) `ReflexiveEq`'s supertrait is `Eq`, so the marker
//!    **cannot be applied to a float-bearing type at all** — `#[derive(Eq)]`
//!    rejects a float field"*. `ReflexiveEq`'s own rustdoc, memo_eq.rs:135-139,
//!    puts it harder: *"That mistake is **not expressible**"*.
//! 3. `MemoEq` rustdoc, memo_eq.rs:160-161 — *"The float impls add exactly one
//!    pair to `==` (`NaN ≡ NaN`) and remove none."*
//! 4. `MemoEq` rustdoc, memo_eq.rs:69-73 + ARCH §4.2 — *"containers (`Option`,
//!    `Result`, `Vec`, `VecDeque`, slices, arrays, `Rc`, tuples, `HashMap`,
//!    `BTreeMap`) forward element-wise"*, under `c9774c9c5`'s stated thesis
//!    that a bound tightening on `derived` *"is only sound if EVERY crate that
//!    owns a public value type can name the trait"* — because *"an application
//!    cannot add the impls (orphan rule)"*.
//!
//! **What wave 5 found.**
//!
//! * `w1` — **DISPLACEMENT of `6ec897697`.** Hoisting the memo comparison out
//!   of the graph borrow turned an atomic compare-and-swap into a
//!   check-then-act split across arbitrary user code. Step 3
//!   (signal.rs:1135-1161) re-validates that the output CELL still exists but
//!   not that the value it compared against is still IN it, so a recompute
//!   that runs during the comparison is silently overwritten by the older
//!   value. A wave-3 `BorrowMutError` panic has become a permanently wrong
//!   derived with `has_pending() == false`. The CONTROL — the identical
//!   comparison minus the nested flush — converges correctly.
//! * `w2` — claim 2 is **false**. `Eq` is an unchecked marker trait: a
//!   hand-written `impl Eq for MyFloatType {}` is legal Rust, so the marker
//!   route admits a float-bearing type after all and P1 re-opens verbatim
//!   (10/10 spurious notifications, vs 0 for both controls). Nothing at
//!   runtime notices. The docs actively tell the developer the compiler is
//!   guarding this.
//! * `w3` — the comparison is promised to be a place where a signal read is
//!   free. It is not: it runs INSIDE the still-open tracking window
//!   (graph.rs:1165 pushes `comp`, and the pop only happens after `f()`
//!   returns at graph.rs:1293), so a signal touched only by `memo_eq`
//!   silently becomes a permanent DEPENDENCY of the derived. Another wave-3
//!   borrow panic displaced into a silent graph rewiring.
//! * `w4` — the container forwarding set carries `Rc<T>` and omits `Arc<T>` —
//!   exactly inverted against `Signal::new`'s own `T: Send` bound, which
//!   REJECTS an `Rc` payload and accepts an `Arc` one. `derived(|| arc)` does
//!   not compile, no application can repair it (orphan rule), and the
//!   `on_unimplemented` note's first suggestion is itself orphan-blocked.
//!
//! Seven green pins record attacks that FAILED — including four on this very
//! fix: the float impls are exactly as advertised across every interesting
//! value (`g1`), field-wise composition keeps a changed sibling visible next
//! to a NaN and suppresses a genuine no-op (`g2`), the comparison really does
//! run outside the borrow — minting, reading, writing and dropping signals
//! from inside `memo_eq` does not panic (`g3`) — and a `memo_eq` that panics
//! leaks neither half of the derived pair (`g4`) and leaves the graph
//! quiescent and self-healing (`g5`).
//!
//! Deliberately NOT re-reported (waves 1-4, still open or already closed):
//! the nested-flush cycle-cap defeat, the partially-applied effect round,
//! panic-mid-`f()` dep-set truncation, ambient-owner stacking, and the
//! widget-subscription owner dimension.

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
    derived, derived_with_eq, guarded_effect, memo_eq_fields, EffectHandle, MemoEq, ReadSignal,
    ReflexiveEq, Signal, SignalRuntime, WeakReadSignal,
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

/// The P1 measurement shape, reusable: build a derived over a tick source,
/// subscribe ONE effect to it, then perform ten **no-op** writes to the tick
/// (source writes are never memoized, so each one re-runs the derived) and
/// return how many times the effect re-fired. A total memo answers 0.
fn spurious_notifications<T, M>(make: M) -> u32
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
    for _ in 0..10 {
        tick.set(0);
        SignalRuntime::flush();
    }
    fires.get()
}

// #########################################################################
// RED WITNESSES
// #########################################################################

// =========================================================================
// W1 — a recompute that happens DURING the memo comparison is clobbered by
//      the older value the comparison was handed.
// =========================================================================
//
// `6ec897697` moved the memo comparison out from under the graph borrow,
// because a user `PartialEq` that touched a signal died on a bare
// `RefCell` `BorrowMutError` (wave 3). The rewrite (signal.rs:1084-1168) is a
// three-step sequence:
//
//   STEP 1  short borrow: `old_snapshot = Rc::clone(&cell.value)`   (1101-1113)
//   STEP 2  NO borrow:    `unchanged = eq(old, &new_value)`         (1115-1122)
//   STEP 3  re-borrow:    `cell.value = Rc::new(new_value)`         (1135-1161)
//
// STEP 3 carries a RE-VALIDATION, and its comment names exactly one hazard:
// "`eq` ran with the borrow released, so the cell may be GONE". It re-checks
// `g.signals.get_mut(sig)` (1155) — cell EXISTENCE — and then writes
// unconditionally (1158). It never re-checks that the cell still holds the
// value `eq` was shown. That is a check-then-act: the compare and the swap are
// no longer atomic, and everything in between is arbitrary user code.
//
// The window is reachable through two separately-documented affordances used
// together. (a) The comparison "may freely read, WRITE, mint or drop signals"
// (derived.rs:140-142). (b) `flush()` is documented-reentrant — graph.rs:872-882
// says so in as many words ("`flush()` is documented-reentrant, so a cyclic
// computation may call it from its own body") and `3ec60e179` exists to make
// the nested shape behave. A `memo_eq` that writes an upstream source and pumps
// a flush therefore re-enters this very derived: the inner recompute writes the
// CORRECT value (9990) into the cell, the outer STEP 3 then stamps the value it
// computed before the write (20) on top of it, and the derived is left holding
// a number that is not a function of its dependencies.
//
// CONTROL. The identical comparison MINUS the nested flush (it still writes
// the source from inside `memo_eq`) converges correctly: the outer flush loop
// sees the re-dirtied dep and re-runs the derived. Same graph, same hostile
// write, same source values — so this is not "writing from `memo_eq` is
// unsupported", it is specifically the un-revalidated write-back.
//
// Consequence. A derived is the framework's memoized read model; widgets,
// `MaybeSignal` and effects all read one. This leaves it permanently wrong —
// no panic, no diagnostic, `has_pending() == false`, and no self-heal, because
// a derived only recomputes when a DEP is dirty and no dep is dirty any more.
// The downstream observation log below shows the shape at its worst: the
// subscriber is notified of the CORRECT value and then re-notified with the
// stale one, so even a subscriber that latches the newest wake ends up stale.
#[test]
fn w1_a_derived_must_still_equal_the_pure_function_of_its_deps_after_a_reentrant_memo_comparison() {
    on_main(|| {
        let base = settled();

        // ---------------- CONTROL: write from `memo_eq`, no nested flush ---
        let c_src = Signal::new(1_i32);
        W1C_SRC.with(|s| *s.borrow_mut() = Some(c_src.clone()));
        let c_d = {
            let s = c_src.clone();
            derived(move || WritingEq(s.get() * 10))
        };
        SignalRuntime::flush();
        W1C_ARM.with(|a| a.set(true));
        c_src.set(2);
        SignalRuntime::flush();
        let (c_got, c_dep) = (c_d.peek().0, c_src.peek());
        W1C_SRC.with(|s| *s.borrow_mut() = None);
        drop(c_d);
        drop(c_src);
        assert_eq!(
            c_got,
            c_dep * 10,
            "CONTROL BROKEN — a `memo_eq` that only WRITES an upstream source \
             (no nested flush) must still leave the derived converged: the \
             outer flush loop re-runs it on the re-dirtied dep. Got {c_got} \
             for dep {c_dep}. If this arm fails the W1 attack below proves \
             nothing about the write-back."
        );

        // ---------------- ATTACK: write + ONE nested flush -----------------
        let src = Signal::new(1_i32);
        W1_SRC.with(|s| *s.borrow_mut() = Some(src.clone()));
        let d = {
            let s = src.clone();
            derived(move || ReentrantEq(s.get() * 10))
        };
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let _obs: EffectHandle = {
            let d = d.clone();
            let log = Rc::clone(&log);
            guarded_effect(move || log.borrow_mut().push(d.get().0))
        };
        SignalRuntime::flush();
        log.borrow_mut().clear();

        W1_ARM.with(|a| a.set(true)); // fires on the next comparison, once
        src.set(2);
        SignalRuntime::flush();

        let quiescent = !SignalRuntime::has_pending();
        let dep = src.peek();
        let got = d.peek().0;
        let observed: Vec<i32> = log.borrow().clone();

        W1_SRC.with(|s| *s.borrow_mut() = None);
        drop(d);
        drop(_obs);
        drop(src);
        drop(log);
        let after = settled();
        assert_eq!(
            after, base,
            "PRECONDITION — the attack must not leak: base {base:?} vs {after:?}"
        );
        assert!(
            quiescent,
            "PRECONDITION — the flush must have converged before we judge the value"
        );

        assert_eq!(
            got,
            dep * 10,
            "\nA DERIVED IS HOLDING A VALUE THAT IS NOT A FUNCTION OF ITS \
             DEPENDENCIES.\n\
             Its only dep reads {dep}, its closure is `|| dep * 10`, so the \
             only honest value is {}. It holds {got} — the value computed \
             from the PREVIOUS dep reading, written back ON TOP of the \
             correct one.\n\n\
             MECHANISM. `write_derived_memoized` (signal.rs:1084-1168) is a \
             check-then-act since the memo comparison was hoisted out of the \
             graph borrow by `6ec897697`. STEP 1 (signal.rs:1101-1113) snapshots \
             the old payload under a short borrow; STEP 2 (signal.rs:1115-1122) \
             runs the user comparison with NO borrow held; STEP 3 \
             (signal.rs:1135-1161) re-takes the borrow and writes. STEP 3's \
             re-validation checks only that the CELL still exists \
             (`g.signals.get_mut(sig)`, signal.rs:1155) and then overwrites \
             unconditionally (signal.rs:1158) — it never checks that the cell \
             still holds the payload STEP 2 compared against. The comparison \
             here does two documented-legal things (derived.rs:140-142: it \
             \"may freely read, write, mint or drop signals\"; graph.rs:872-882: \
             `flush()` \"is documented-reentrant\"): it writes the upstream \
             source and pumps one nested flush. The nested flush recomputes \
             THIS derived, which correctly stores {}; the outer STEP 3 then \
             stamps {got} over it.\n\n\
             CONSEQUENCE. Permanently wrong, and silent: `has_pending()` is \
             false, nothing panics, and a derived only recomputes when a DEP is \
             dirty — no dep is dirty, so nothing will ever repair it. The \
             downstream observation log is {observed:?}: the subscriber was \
             notified of the CORRECT value and then RE-notified with the stale \
             one, so even a latch-the-latest subscriber ends up stale. This is \
             the wave-2 N2 failure mode (\"a value with no honest provenance, \
             no panic, no diagnostic, no self-healing\") re-entering through the \
             memo instead of through a writable handle.\n\n\
             CONTROL. The identical `memo_eq` MINUS the nested flush converges \
             ({c_got} for dep {c_dep}), so this is not about writing from a \
             comparison — it is the un-revalidated write-back.\n\n\
             SUGGESTED FIX. Make STEP 3 a compare-and-swap, not a blind store: \
             carry the STEP 1 `Rc<dyn Any>` snapshot into the re-borrow and \
             write only if `Rc::ptr_eq(&cell.value, &old_snapshot)` still \
             holds. If it does not, the cell was rewritten by a nested \
             recompute while the comparison ran — the nested value is the \
             newer one, so DROP this write and return `false` (that recompute \
             already enqueued its own notification). The pointer compare is \
             O(1), needs no `T: PartialEq`, and cannot itself re-enter.",
            dep * 10,
            dep * 10
        );

        assert_eq!(
            observed.last().copied(),
            Some(dep * 10),
            "the LAST value the downstream subscriber was notified of must be \
             the converged one; it saw {observed:?} and was left holding the \
             stale tail (same mechanism as the assertion above)"
        );
    });
}

thread_local! {
    static W1_SRC: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
    static W1_ARM: Cell<bool> = const { Cell::new(false) };
    static W1C_SRC: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
    static W1C_ARM: Cell<bool> = const { Cell::new(false) };
}

/// W1 attack payload. Its `memo_eq` writes an upstream source and pumps ONE
/// nested `flush()` — two separately documented affordances, composed.
#[derive(Clone, Debug)]
struct ReentrantEq(i32);

impl MemoEq for ReentrantEq {
    fn memo_eq(&self, other: &Self) -> bool {
        if W1_ARM.with(|a| a.get()) {
            W1_ARM.with(|a| a.set(false)); // exactly once — no runaway
            W1_SRC.with(|s| {
                if let Some(sig) = s.borrow().as_ref() {
                    sig.set(999);
                }
            });
            SignalRuntime::flush();
        }
        self.0 == other.0
    }
}

/// W1 CONTROL payload: the same hostile write, WITHOUT the nested flush.
#[derive(Clone, Debug)]
struct WritingEq(i32);

impl MemoEq for WritingEq {
    fn memo_eq(&self, other: &Self) -> bool {
        if W1C_ARM.with(|a| a.get()) {
            W1C_ARM.with(|a| a.set(false));
            W1C_SRC.with(|s| {
                if let Some(sig) = s.borrow().as_ref() {
                    sig.set(999);
                }
            });
        }
        self.0 == other.0
    }
}

// =========================================================================
// W2 — the `Eq` supertrait does not make the float-bearing marker mistake
//      "not expressible", and nothing at runtime notices.
// =========================================================================
//
// `c9774c9c5`'s second pillar is a compile-time safety property. ARCH §4.2
// states it as BINDING doctrine: "`ReflexiveEq`'s supertrait is `Eq`, so the
// marker cannot be applied to a float-bearing type at all — `#[derive(Eq)]`
// rejects a float field". `ReflexiveEq`'s rustdoc (memo_eq.rs:130-139) is
// stronger still: "That mistake is **not expressible** … A float-bearing type
// that reaches for this marker gets a compile error", and the commit message
// calls it "a rustdoc footgun warning became a compile error".
//
// It is expressible. `Eq` is a MARKER trait with no methods and no checking:
// `impl Eq for Meters {}` is one line of legal, warning-free Rust for any type
// that is `PartialEq`. Only the DERIVE rejects floats. A developer who writes
// the impl by hand — the ordinary reason being "my values are never NaN" —
// satisfies `ReflexiveEq`, picks up `MemoEq` from the blanket impl
// (memo_eq.rs:217-222), and gets P1 back verbatim the first time a division
// yields NaN. There is no debug assertion, no diagnostic and no telemetry
// anywhere in the memo path: `derived` takes the trait's contract entirely on
// faith (derived.rs:121 `|a, b| a.memo_eq(b)`).
//
// CONTROLS. Two, both in this test. (1) The doctrine's PRESCRIBED route for
// the same data — `memo_eq_fields!` — answers 0. (2) The same lying-`Eq` type
// carrying a FINITE value answers 0. So the measurement is P1's signature, not
// a property of the harness.
//
// Consequence. This is the exact defect P1 reported, restored through the
// route the documentation blesses, in the crate whose docs tell the developer
// the compiler is preventing it. Unbounded spurious downstream work — every
// effect, widget re-layout and repaint under the derived, on every no-op write
// to any upstream dep, forever — at exactly the moment a layout divides by a
// zero extent. `derived_with_eq` has the same hole with a documented warning
// (measured below); the marker route has it with a documented DENIAL.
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
// every observable: CONTROL 1 (`memo_eq_fields!` memoizes a NaN-valued
// derived) and CONTROL 2 (the same marker type with a FINITE value memoizes)
// pin the SANCTIONED route working, have no profile dependence whatever, and
// whole-test gating silently retired both from the profile that ships. The
// RELEASE side of the refusal is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn w2_a_float_bearing_type_must_not_reach_derived_with_an_irreflexive_memo() {
    on_main(|| {
        // CONTROL 1 — the prescribed field-wise route, same NaN payload.
        let field_wise = spurious_notifications(|tick| {
            derived(move || {
                let _ = tick.get();
                MetersOk { v: f64::NAN }
            })
        });
        assert_eq!(
            field_wise, 0,
            "CONTROL BROKEN — `memo_eq_fields!` is the doctrine's prescribed \
             route for a float-bearing struct and must memoize a NaN value; it \
             notified {field_wise}/10 times"
        );

        // CONTROL 2 — the SAME lying-`Eq` type, finite value.
        let finite = spurious_notifications(|tick| {
            derived(move || {
                let _ = tick.get();
                Meters(1.0)
            })
        });
        assert_eq!(
            finite, 0,
            "CONTROL BROKEN — the marker route must memoize a FINITE value; it \
             notified {finite}/10 times"
        );

        // The documented-footgun sibling, measured for the report.
        let hatch = spurious_notifications(|tick| {
            derived_with_eq(
                |a: &f64, b: &f64| a == b, // P1's comparison, verbatim
                move || {
                    let _ = tick.get();
                    f64::NAN
                },
            )
        });

        // ATTACK — the blessed marker route over a hand-written `impl Eq`.
        // Run under a caught panic so that a legitimate "detect and refuse"
        // fix greens this witness just as a "tolerate" fix would.
        let fires = Cell::new(u32::MAX);
        let panic_msg = catch_msg(|| {
            fires.set(spurious_notifications(|tick| {
                derived(move || {
                    let _ = tick.get();
                    Meters(f64::NAN)
                })
            }));
        });
        let detected = panic_msg.as_deref().is_some_and(|m| {
            let m = m.to_ascii_lowercase();
            m.contains("reflex") || m.contains("memo_eq") || m.contains("memoeq")
        });
        let fires = fires.get();

        // DEBUG-ONLY: `detected` reads the `assert_memo_eq_reflexive` refusal,
        // and in release `fires` is the absorbed-comparison count by design.
        #[cfg(not(debug_assertions))]
        let _ = (fires, detected, hatch, &panic_msg);
        #[cfg(debug_assertions)]
        assert!(
            fires == 0 || detected,
            "\nFINDING P1 IS RE-OPENED THROUGH THE ROUTE THE DOCS BLESS, AND \
             THE RUNTIME DOES NOT NOTICE.\n\
             A NaN-valued `derived` whose output type reaches `MemoEq` via \
             `impl Eq` + `impl ReflexiveEq` re-notified every subscriber \
             {fires}/10 times on ten NO-OP writes to its upstream dep. The \
             memo is off, permanently. Panic seen: {panic_msg:?}.\n\n\
             MECHANISM. ARCH §4.2 (BINDING) says \"`ReflexiveEq`'s supertrait \
             is `Eq`, so the marker cannot be applied to a float-bearing type \
             at all\", and memo_eq.rs:130-139 says the mistake is \"not \
             expressible\". Both are false: `Eq` is a method-less marker with \
             no compiler check (`impl Eq for Meters {{}}` — one warning-free \
             line), so only `#[derive(Eq)]` rejects a float field. A \
             hand-written `impl Eq` satisfies `ReflexiveEq: Eq` \
             (memo_eq.rs:149), the blanket impl at memo_eq.rs:217-222 turns it \
             into `MemoEq` via `==`, and `derived` (derived.rs:121) calls it \
             with no verification of any kind.\n\n\
             CONSEQUENCE. Exactly the P1 defect the tier was built to close — \
             unbounded spurious downstream work (every effect, re-layout and \
             repaint under the derived, on every no-op write to any dep, \
             forever), arriving when a layout ratio divides by a zero extent — \
             restored silently, in the crate whose doctrine tells the \
             developer the compiler is preventing it. The escape hatch has the \
             same hole with an honest warning: `derived_with_eq(|a,b| a==b, ..)` \
             measured {hatch}/10 here.\n\n\
             CONTROLS. `memo_eq_fields!` over the same NaN answers \
             {field_wise}/10; the same marker type with a finite value answers \
             {finite}/10.\n\n\
             SUGGESTED FIX (both halves). (a) The `Eq` supertrait is worth \
             keeping but is a speed bump, not a proof — ARCH §4.2 and \
             memo_eq.rs:130-139 must say \"`#[derive(Eq)]` cannot be applied to \
             a float-bearing type\" instead of \"the mistake is not \
             expressible\", and name the hand-written `impl Eq` as the residual \
             hole. (b) Harden the one place that can see it: in \
             `write_derived_memoized` STEP 2 (signal.rs:1115-1122), under \
             `#[cfg(debug_assertions)]` only, verify the comparison is \
             REFLEXIVE on the value in hand — `eq(&new_value, &new_value)` — \
             and panic with a legible message naming the output type and \
             pointing at `memo_eq_fields!` when it is not. One extra call per \
             recompute in debug, zero in release, and it catches all three \
             routes at once: the lying `impl Eq`, a hand-written `MemoEq` that \
             is not reflexive, and a non-reflexive `derived_with_eq` closure."
        );
    });
}

/// W2 attack type: a float newtype whose `Eq` is a hand-written LIE. Legal,
/// warning-free Rust — the compiler has nothing to check `Eq` against.
#[derive(Clone, Debug)]
struct Meters(f64);

impl PartialEq for Meters {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl Eq for Meters {}
impl ReflexiveEq for Meters {}

/// W2 CONTROL type: the same data through the doctrine's prescribed route.
#[derive(Clone, Debug, PartialEq)]
struct MetersOk {
    v: f64,
}
memo_eq_fields!(MetersOk { v });

// =========================================================================
// W3 — a signal read by the memo comparison silently becomes a dependency
//      of the derived.
// =========================================================================
//
// Both the API rustdoc (derived.rs:140-142) and the implementation comment
// (signal.rs:1115-1116) tell the developer the comparison is a place where
// signal access is free: it "may freely read, write, mint or drop signals".
// The stated reason is borrow safety, and on that axis the claim holds (`g3`
// pins it). What neither says is that the comparison runs inside the derived's
// still-open TRACKING window, so a read there is recorded as a dependency.
//
// `run_computation` pushes `comp` onto `tracking_stack` (graph.rs:1165) and
// only pops it via `PopOnDrop` after `f()` returns (graph.rs:1293). The memo
// comparison is invoked from INSIDE `f` — the recompute closure calls
// `write_derived_memoized` (derived.rs:224), whose STEP 2 calls `eq` — so
// every `Signal::get` performed by a `MemoEq` impl lands in `record_read` and
// is added to the derived's dep set, next to the reads its closure actually
// made.
//
// CONTROL. An otherwise identical derived over the same source, whose output
// type's `MemoEq` reads nothing, is NOT woken by the same write.
//
// Consequence. The derived's dependency set is no longer "what my closure
// read". An unrelated signal wakes its recompute forever (the framework's own
// route-4 shape — a comparison parameterised by a tolerance / locale / epsilon
// signal — walks straight into it), and because the dep set is what the
// flush's Kahn ranking builds its edges from (graph.rs:997-1007), a
// comparison-only read also injects a false producer→consumer edge into the
// scheduler's graph. It is also the third displacement of one wave-3 finding:
// a read inside the comparison used to be a hard `BorrowMutError`; now it
// silently rewires the graph.
#[test]
fn w3_a_signal_read_only_by_the_memo_comparison_must_not_become_a_dependency() {
    on_main(|| {
        let base = settled();

        let src = Signal::new(1_i32);
        let side = Signal::new(100_i32);
        W3_SIDE.with(|s| *s.borrow_mut() = Some(side.clone()));

        // ATTACK: closure reads `src` only; its `MemoEq` reads `side`.
        let hot_runs = Rc::new(Cell::new(0_u32));
        let hot = {
            let s = src.clone();
            let runs = Rc::clone(&hot_runs);
            derived(move || {
                runs.set(runs.get() + 1);
                EqReadsSignal(s.get())
            })
        };

        // CONTROL: same closure shape, a `MemoEq` that reads nothing.
        let cold_runs = Rc::new(Cell::new(0_u32));
        let cold = {
            let s = src.clone();
            let runs = Rc::clone(&cold_runs);
            derived(move || {
                runs.set(runs.get() + 1);
                EqReadsNothing(s.get())
            })
        };

        SignalRuntime::flush();
        let (hot_before, cold_before) = (hot_runs.get(), cold_runs.get());

        // Write a signal NEITHER closure reads.
        side.set(200);
        SignalRuntime::flush();
        let (hot_after, cold_after) = (hot_runs.get(), cold_runs.get());

        // Sanity: both still track their REAL dep.
        src.set(7);
        SignalRuntime::flush();
        let (hot_val, cold_val) = (hot.peek().0, cold.peek().0);

        W3_SIDE.with(|s| *s.borrow_mut() = None);
        drop(hot);
        drop(cold);
        drop(src);
        drop(side);
        let after = settled();
        assert_eq!(after, base, "PRECONDITION — no leak: {base:?} vs {after:?}");
        assert_eq!(
            (hot_val, cold_val),
            (7, 7),
            "PRECONDITION — both deriveds must still track their real dep"
        );
        assert_eq!(
            cold_after - cold_before,
            0,
            "CONTROL BROKEN — a derived whose closure and comparison both \
             ignore `side` must not re-run when `side` is written; it re-ran \
             {} time(s)",
            cold_after - cold_before
        );

        assert_eq!(
            hot_after - hot_before,
            0,
            "\nA SIGNAL TOUCHED ONLY BY THE MEMO COMPARISON BECAME A \
             DEPENDENCY OF THE DERIVED.\n\
             The derived's closure reads `src` and nothing else. Writing \
             `side` — read only from inside its `MemoEq::memo_eq` — re-ran the \
             closure {} time(s); the CONTROL derived, identical but for a \
             comparison that reads nothing, re-ran 0 times on the same \
             write.\n\n\
             MECHANISM. `run_computation` pushes the computation onto \
             `tracking_stack` (graph.rs:1165) and pops it only after `f()` \
             returns (graph.rs:1293, via `PopOnDrop`). The memo comparison is \
             called from INSIDE `f`: the recompute closure calls \
             `write_derived_memoized` (derived.rs:224), whose STEP 2 \
             (signal.rs:1115-1122) invokes the user comparison. Tracking is \
             therefore still ON, and every `Signal::get` the comparison \
             performs is recorded as a dep of the derived. Both the public \
             rustdoc (derived.rs:140-142) and the call-site comment \
             (signal.rs:1115-1116) invite exactly this — \"it may freely read, \
             write, mint or drop signals\" — and neither mentions that a read \
             there subscribes the derived.\n\n\
             CONSEQUENCE. A derived's dep set stops being \"the signals my \
             closure read\". An unrelated signal wakes its recompute forever, \
             which is precisely the shape memo-equality route 4 (memo_eq.rs:78-85, \
             a comparison parameterised by a tolerance / epsilon / locale) \
             produces; and because `ComputationCell::deps` is what the flush's \
             Kahn ranking builds edges from (graph.rs:997-1007), a \
             comparison-only read also injects a false producer→consumer edge \
             into the scheduler. It is also a displacement of a wave-3 finding: \
             a signal read inside the comparison used to be a loud \
             `BorrowMutError`; `6ec897697` made it silent, and silently \
             load-bearing.\n\n\
             SUGGESTED FIX. Run the comparison outside the tracking window as \
             well as outside the borrow. Either (a) hoist the compare-and-write \
             out of the recompute closure — have the closure return the fresh \
             `T` and let `run_computation` do the memo AFTER `PopOnDrop` has \
             popped `comp` — or (b) wrap the `eq` call in STEP 2 in an \
             untracked guard (the same suppression `peek` uses) so that reads \
             performed by a comparison are inert, which is what both doc sites \
             already promise.",
            hot_after - hot_before
        );
    });
}

thread_local! {
    static W3_SIDE: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
}

/// W3 attack type: a `MemoEq` that reads a signal — documented-legal.
#[derive(Clone, Debug)]
struct EqReadsSignal(i32);

impl MemoEq for EqReadsSignal {
    fn memo_eq(&self, other: &Self) -> bool {
        let _ = W3_SIDE.with(|s| s.borrow().as_ref().map(|sig| sig.get()));
        self.0 == other.0
    }
}

/// W3 CONTROL type: same shape, a comparison that touches no signal.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EqReadsNothing(i32);
impl ReflexiveEq for EqReadsNothing {}

// =========================================================================
// W4 — the container forwarding set reaches `Rc<T>` and not `Arc<T>`, which
//      is exactly inverted against `Signal::new`'s own `T: Send` bound.
// =========================================================================
//
// `c9774c9c5` exists because a bound tightening on `derived` is only sound if
// the types people actually hold can satisfy it: "an application cannot add
// the impls for them (orphan rule)" is the commit's own justification for
// moving the whole tier to `openapp-geo`. That reasoning is right, and it has
// a hole the workspace sweep could not see, because the sweep enumerated each
// CRATE's own types and this gap is in the `std` container block.
//
// `openapp-geo/src/memo_eq.rs` forwards `Option`, `Result`, `Vec`, `VecDeque`,
// `[T]`, `[T; N]`, `Range`, `Rc<T>` (memo_eq.rs:429-434), `HashMap`,
// `BTreeMap` and tuples. `Arc<T>` appears nowhere in the file. Meanwhile
// `Signal::new` requires `T: Send` (signal.rs:407-410) — the cycle-proof
// payload rule — so an `Rc` payload is REJECTED from a source signal and only
// the deliberately-greppable `Signal::new_shared_payload` accepts one. The two
// bounds are exactly inverted:
//
//     Signal::new(Rc::new(v))    -> E0277 `Rc<u32>` cannot be sent between threads
//     derived(move || arc.get()) -> E0277 `Arc<u32>` … it has no `MemoEq` impl
//
// So the shared-payload smart pointer the framework's own bound STEERS you to
// is the one the memo tier cannot reach, and the one it reaches is the one a
// source signal will not hold. An application cannot repair it: `Arc` and
// `MemoEq` are both foreign to it, so `impl MemoEq for Arc<String>` /
// `Arc<Vec<Row>>` / `Arc<[u8]>` is orphan-blocked — the very condition this
// commit was written to eliminate. Worse, the `#[diagnostic::on_unimplemented]`
// note (memo_eq.rs:197-204) answers `Arc<u32>` with "add: `impl
// openapp_signals::ReflexiveEq for Arc<u32> {}`", which is itself
// orphan-blocked; only its third suggestion (`derived_with_eq`) is followable,
// and that opts the value out of the total-equality tier this fix just built.
//
// CONTROLS. Both arms below compile and pass TODAY: `Rc<T>` really is a
// supported, correctly-memoizing `derived` output, and `Arc<T>` really is an
// accepted `Signal::new` payload. The RED arm is the AP#15 source-presence
// check, because for a REACH gap the failing state is a build error in the
// consumer's crate, which a test in this crate cannot express as an assertion.
#[test]
fn w4_the_memo_tier_must_reach_arc_the_shared_payload_a_source_signal_can_hold() {
    // CONTROL A — `Arc<T>` IS an accepted source payload (`T: Send` holds).
    let arc_source_ok = on_main(|| {
        let a = Signal::new(std::sync::Arc::new(5_u32));
        let seen = *a.peek();
        seen == 5
    });
    assert!(
        arc_source_ok,
        "CONTROL BROKEN — `Signal::new(Arc::new(..))` must compile and read back"
    );

    // CONTROL B — `Rc<T>` IS a supported derived output and memoizes properly.
    let rc_spurious = on_main(|| {
        spurious_notifications(|tick| {
            derived(move || {
                let _ = tick.get();
                Rc::new(5_u32)
            })
        })
    });
    assert_eq!(
        rc_spurious, 0,
        "CONTROL BROKEN — the `Rc<T>` forwarding impl (memo_eq.rs:429-434) must \
         memoize element-wise; it notified {rc_spurious}/10 times"
    );

    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp-geo/src/memo_eq.rs"
    ))
    .expect("read openapp-geo/src/memo_eq.rs");

    // CONTROL C — the source-presence probe itself works: `Rc` IS declared.
    assert!(
        src.contains("MemoEq for Rc<"),
        "CONTROL BROKEN — the `Rc<T>` forwarding impl should be findable in \
         openapp-geo/src/memo_eq.rs; the presence probe is mis-aimed"
    );

    let has_arc = src.contains("for Arc<") || src.contains("for std::sync::Arc<");
    assert!(
        has_arc,
        "\nTHE MEMO TIER CANNOT REACH `Arc<T>`, THE ONE SHARED PAYLOAD A \
         SOURCE SIGNAL WILL HOLD.\n\
         `openapp-geo/src/memo_eq.rs` forwards `Option`, `Result`, `Vec`, \
         `VecDeque`, slices, arrays, `Range`, `Rc<T>` (memo_eq.rs:429-434), \
         `HashMap`, `BTreeMap` and tuples. `Arc` does not appear in the file at \
         all, so `derived(move || shared.get())` over an `Arc` payload fails to \
         compile: \"`Arc<u32>` cannot be the output of a `derived` — it has no \
         `MemoEq` impl\".\n\n\
         MECHANISM. The bounds are exactly inverted. `Signal::new` requires \
         `T: Send` (signal.rs:407-410, the cycle-proof payload rule), so \
         `Signal::new(Rc::new(v))` is rejected — E0277, \"`Rc<u32>` cannot be \
         sent between threads safely\" — and `Arc` is the shared payload the \
         framework's own bound steers every app to. The memo tier supports the \
         one a source signal refuses and refuses the one it supports.\n\n\
         CONSEQUENCE. This is the exact failure class `c9774c9c5` was written \
         to eliminate, one layer down: an application CANNOT repair it, because \
         `Arc` and `MemoEq` are both foreign to it and `impl MemoEq for \
         Arc<String>` / `Arc<Vec<Row>>` / `Arc<[u8]>` is orphan-blocked. \
         `Arc<T>` is the standard cheap-clone payload for a big immutable model \
         (a row list, a parsed document, a decoded image), i.e. precisely the \
         value a memoized derived is most worth having. The compiler's own \
         advice makes it worse: the `on_unimplemented` note (memo_eq.rs:197-204) \
         tells the developer to write `impl openapp_signals::ReflexiveEq for \
         Arc<u32> {{}}`, which is ALSO orphan-blocked, so the first thing they \
         try cannot work; the only followable route is `derived_with_eq`, which \
         opts the value straight back out of the total-equality tier.\n\n\
         CONTROLS. `Signal::new(Arc::new(5u32))` compiles and reads back \
         (arm A); `derived(|| Rc::new(5u32))` compiles and memoizes 0/10 \
         spurious notifications (arm B) — so the forwarding SHAPE is right and \
         only the type is missing.\n\n\
         SUGGESTED FIX. Add the sibling forwarding impl next to `Rc`'s in \
         openapp-geo/src/memo_eq.rs:\n\
         `impl<T: MemoEq + ?Sized> MemoEq for std::sync::Arc<T> {{ fn \
         memo_eq(&self, other: &Self) -> bool {{ (**self).memo_eq(&**other) }} }}`\n\
         — three lines, no dependency, and `Arc` is not `#[fundamental]` so it \
         raises none of the coherence problem the file documents for `Box<T>` \
         (memo_eq.rs:421-427). While there, consider `std::sync::Weak` /  \
         `PhantomData` / `SystemTime`, which are absent for the same reason."
    );
}

// #########################################################################
// GREEN PINS — attacks that FAILED. These are the evidence the surface was
// actually attacked, and (for a fix wave) the proof the fix genuinely works.
// #########################################################################

// =========================================================================
// G1 — the float impls add the NaN class and remove NOTHING.
// =========================================================================
//
// `MemoEq` rustdoc, memo_eq.rs:160-161: "The float impls add exactly one pair
// to `==` (`NaN ≡ NaN`) and remove none", and memo_eq.rs:339-346: "`0.0 ==
// -0.0` remains equal … Nothing that compares unequal under `PartialEq` and is
// NOT a NaN pair becomes equal here, so the impl can never suppress a real
// change."
//
// Checked as PROPERTIES rather than by restating the impl, over every
// interesting value: both zeros, both infinities, a subnormal, and four NaN
// bit patterns (quiet, negative-quiet, signalling, payload-carrying). A
// bitwise-equality implementation — the obvious alternative — would separate
// `+0.0` from `-0.0` and so REMOVE a pair; it fails the third property here.
#[test]
fn g1_the_float_memo_adds_the_nan_class_and_removes_no_pair() {
    fn check_f64(vals: &[f64]) {
        for &a in vals {
            assert!(
                a.memo_eq(&a),
                "reflexivity failed for {a:?} ({:x})",
                a.to_bits()
            );
        }
        for &a in vals {
            for &b in vals {
                assert_eq!(
                    a.memo_eq(&b),
                    b.memo_eq(&a),
                    "symmetry failed for {a:?} / {b:?}"
                );
                if a == b {
                    assert!(
                        a.memo_eq(&b),
                        "REMOVED A PAIR — {a:?} == {b:?} under PartialEq but not under MemoEq"
                    );
                }
                if a.memo_eq(&b) && a != b {
                    assert!(
                        a.is_nan() && b.is_nan(),
                        "ADDED A NON-NaN PAIR — {a:?} memo_eq {b:?} but they differ under PartialEq"
                    );
                }
                for &c in vals {
                    if a.memo_eq(&b) && b.memo_eq(&c) {
                        assert!(
                            a.memo_eq(&c),
                            "transitivity failed for {a:?} / {b:?} / {c:?}"
                        );
                    }
                }
            }
        }
    }

    let quiet_nan = f64::NAN;
    let neg_nan = f64::from_bits(0xFFF8_0000_0000_0000);
    let signalling_nan = f64::from_bits(0x7FF0_0000_0000_0001);
    let payload_nan = f64::from_bits(0x7FF8_0000_DEAD_BEEF);
    check_f64(&[
        0.0,
        -0.0,
        1.0,
        -1.0,
        f64::MIN_POSITIVE,
        f64::from_bits(1), // subnormal
        f64::INFINITY,
        f64::NEG_INFINITY,
        quiet_nan,
        neg_nan,
        signalling_nan,
        payload_nan,
    ]);

    // The three headline pairs, spelled out.
    assert!(
        (0.0_f64).memo_eq(&-0.0_f64) && 0.0_f64 == -0.0_f64,
        "`+0.0` and `-0.0` are equal under PartialEq and must stay equal"
    );
    assert!(quiet_nan.memo_eq(&neg_nan) && quiet_nan.memo_eq(&signalling_nan));
    assert!(!f64::INFINITY.memo_eq(&f64::NEG_INFINITY));

    // f32 carries the same impl.
    assert!((0.0_f32).memo_eq(&-0.0_f32));
    assert!(f32::NAN.memo_eq(&f32::from_bits(0xFFC0_0000)));
    assert!(!(1.0_f32).memo_eq(&2.0_f32));
    assert!(!f32::INFINITY.memo_eq(&f32::NAN));
}

// =========================================================================
// G2 — field-wise composition keeps a changed sibling visible next to a NaN,
//      and still suppresses a genuine no-op.
// =========================================================================
//
// This is the doctrine's load-bearing claim about composition (ARCH §4.2:
// "Field-wise composition is what keeps a changed non-float field visible"),
// and the reason the "irreflexivity guard" was rejected. Pinned BEHAVIOURALLY
// through a live derived — both directions — plus the pure-comparison shapes
// the macro has to get right: nested composites, a generic struct, and a
// struct of forwarded containers (`Option` / `Vec` / array / tuple).
#[test]
fn g2_field_wise_composition_sees_a_changed_sibling_and_suppresses_a_no_op() {
    // --- behavioural: a NaN float field beside a live String field ---
    let (no_op_fires, real_fires) = on_main(|| {
        let label = Signal::new("a".to_string());
        let d = {
            let label = label.clone();
            derived(move || Leaf {
                w: f32::NAN,
                label: label.get(),
            })
        };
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
        for _ in 0..10 {
            label.set("a".to_string()); // no-op writes to the SOURCE
            SignalRuntime::flush();
        }
        let no_op = fires.get();

        fires.set(0);
        label.set("b".to_string()); // a genuine change, NaN still present
        SignalRuntime::flush();
        (no_op, fires.get())
    });
    assert_eq!(
        no_op_fires, 0,
        "a NaN field must not defeat the memo of the whole composite"
    );
    assert_eq!(
        real_fires, 1,
        "a CHANGED sibling field must still notify even with a NaN field \
         present — this is the arm that goes RED if anyone adopts the rejected \
         irreflexivity guard"
    );

    // --- pure comparison shapes ---
    let a = Leaf {
        w: f32::NAN,
        label: "a".into(),
    };
    let b = Leaf {
        w: f32::NAN,
        label: "b".into(),
    };
    assert!(a.memo_eq(&a) && !a.memo_eq(&b));

    let n1 = Nested {
        leaf: a.clone(),
        tag: 1,
    };
    let n2 = Nested {
        leaf: a.clone(),
        tag: 2,
    };
    let n3 = Nested {
        leaf: b.clone(),
        tag: 1,
    };
    assert!(n1.memo_eq(&n1), "nested composite must be reflexive");
    assert!(!n1.memo_eq(&n2), "changed OUTER field must be seen");
    assert!(!n1.memo_eq(&n3), "changed INNER field must be seen");

    let p1 = Pair {
        a: f64::NAN,
        b: 1_u32,
    };
    let p2 = Pair {
        a: f64::NAN,
        b: 2_u32,
    };
    assert!(p1.memo_eq(&p1) && !p1.memo_eq(&p2), "generic form");

    let c1 = Containers {
        maybe: Some(f64::NAN),
        list: vec![f32::NAN, 1.0],
        arr: [f32::NAN, 0.0],
        tup: (f32::NAN, "x".into()),
    };
    let mut c2 = c1.clone();
    c2.tup.1 = "y".into();
    let mut c3 = c1.clone();
    c3.list[1] = 2.0;
    assert!(
        c1.memo_eq(&c1),
        "container forwarding must be reflexive on NaN"
    );
    assert!(!c1.memo_eq(&c2), "a changed tuple tail must be seen");
    assert!(!c1.memo_eq(&c3), "a changed Vec element must be seen");
}

#[derive(Clone, Debug, PartialEq)]
struct Leaf {
    w: f32,
    label: String,
}
memo_eq_fields!(Leaf { w, label });

#[derive(Clone, Debug, PartialEq)]
struct Nested {
    leaf: Leaf,
    tag: u32,
}
memo_eq_fields!(Nested { leaf, tag });

#[derive(Clone, Debug, PartialEq)]
struct Pair<A, B> {
    a: A,
    b: B,
}
memo_eq_fields!(Pair<A, B> { a, b });

#[derive(Clone, Debug, PartialEq)]
struct Containers {
    maybe: Option<f64>,
    list: Vec<f32>,
    arr: [f32; 2],
    tup: (f32, String),
}
memo_eq_fields!(Containers {
    maybe,
    list,
    arr,
    tup
});

// =========================================================================
// G3 — the memo comparison really does run outside the graph borrow.
// =========================================================================
//
// Wave 3 found that a user `PartialEq` which touched a signal died on a bare
// `RefCell` `BorrowMutError`; `6ec897697` claims to have hoisted all such user
// code out of the borrow. This verifies the claim for `MemoEq` specifically,
// with a comparison that does all four of the documented-legal things at once
// — MINT a signal, READ one, WRITE one, DROP one — on every single call.
// It holds: no panic, the derived converges, and nothing leaks.
//
// (The tracking-side hole in the same promise is W3's finding; this pin is
// about the borrow, which is what `6ec897697` actually claimed.)
#[test]
fn g3_a_memo_eq_that_mints_reads_writes_and_drops_signals_does_not_panic() {
    on_main(|| {
        let base = settled();
        let side = Signal::new(100_i32);
        G3_SIDE.with(|s| *s.borrow_mut() = Some(side.clone()));
        let src = Signal::new(1_i32);
        let d = {
            let s = src.clone();
            derived(move || Reenterer(s.get() * 3))
        };
        SignalRuntime::flush();

        let msg = catch_msg(|| {
            for n in 2..8 {
                src.set(n);
                SignalRuntime::flush();
            }
        });
        assert_eq!(
            msg, None,
            "a `MemoEq` that mints / reads / writes / drops signals must not \
             panic — `6ec897697` hoisted the comparison out of the graph borrow"
        );
        assert_eq!(d.peek().0, 7 * 3, "and the derived must still converge");
        assert!(
            G3_CALLS.with(|c| c.get()) > 0,
            "the hostile comparison must actually have run"
        );

        G3_SIDE.with(|s| *s.borrow_mut() = None);
        drop(d);
        drop(src);
        drop(side);
        assert_eq!(
            settled(),
            base,
            "the signals minted INSIDE the comparison must be reclaimed too"
        );
    });
}

thread_local! {
    static G3_SIDE: RefCell<Option<Signal<i32>>> = const { RefCell::new(None) };
    static G3_CALLS: Cell<u32> = const { Cell::new(0) };
}

#[derive(Clone, Debug)]
struct Reenterer(i32);

impl MemoEq for Reenterer {
    fn memo_eq(&self, other: &Self) -> bool {
        G3_CALLS.with(|c| c.set(c.get() + 1));
        let fresh = Signal::new(0_i32); // mint
        let seen = G3_SIDE.with(|s| s.borrow().as_ref().map_or(0, |sig| sig.get())); // read
        fresh.set(seen + 1); // write
        drop(fresh); // drop
        self.0 == other.0
    }
}

// =========================================================================
// G4 — a `memo_eq` that panics during REGISTRATION leaks neither half.
// =========================================================================
//
// `derived_core`'s owner-first ordering (F-A, derived.rs:266-292) mints the
// owning `ReadSignal` BEFORE the tracked registration run, so a panic in that
// run unwinds through a live owner. `bbf74479b` added a NEW user-code call
// site inside that same window — the memo comparison of the registration's
// no-op write-back — and this pins that the two compose: five panicking
// registrations in a row leave the cell and computation counts exactly flat.
#[test]
fn g4_a_memo_eq_that_panics_at_registration_leaks_neither_half_of_the_pair() {
    on_main(|| {
        let base = settled();
        G4_BOOM.with(|b| b.set(true));
        for i in 0..5 {
            let msg = catch_msg(|| {
                let src = Signal::new(1_i32);
                let d = derived(move || BoomAtRegistration(src.get()));
                drop(d);
            });
            assert!(
                msg.is_some(),
                "iteration {i}: the panicking comparison must propagate to the caller"
            );
        }
        G4_BOOM.with(|b| b.set(false));
        let after = settled();
        assert_eq!(
            after, base,
            "five panicking `derived` registrations must strand nothing: \
             base {base:?} vs {after:?}"
        );
    });
}

thread_local! {
    static G4_BOOM: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Debug)]
struct BoomAtRegistration(i32);

impl MemoEq for BoomAtRegistration {
    fn memo_eq(&self, other: &Self) -> bool {
        if G4_BOOM.with(|b| b.get()) {
            panic!("hostile memo_eq: panic at registration");
        }
        self.0 == other.0
    }
}

// =========================================================================
// G5 — a `memo_eq` that panics mid-flush leaves the graph quiescent and
//      self-healing.
// =========================================================================
//
// The comparison runs after `f()` has returned, so unlike wave-4's `w4`
// (a panic mid-`f()` truncating the dep set) the dep set is fully recorded
// before the panic. Checked: the panic propagates (it is not swallowed), no
// dirty bit is stranded (`has_pending()` is false), the cap is not tripped,
// and the very next write to the dep converges and reaches the subscriber.
//
// NOTE — the round the panic aborted IS lost: the observation log skips the
// value that write would have produced. That is the general "a panic mid-flush
// leaves the round partially applied" shape wave 4 already owns, not a
// memo-tier finding, so it is recorded here rather than filed again.
#[test]
fn g5_a_memo_eq_that_panics_mid_flush_leaves_the_graph_quiescent_and_self_healing() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let d = {
            let s = src.clone();
            derived(move || BoomMidFlush(s.get() * 10))
        };
        let log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let _obs: EffectHandle = {
            let d = d.clone();
            let log = Rc::clone(&log);
            guarded_effect(move || log.borrow_mut().push(d.get().0))
        };
        SignalRuntime::flush();

        G5_BOOM.with(|b| b.set(true));
        src.set(2);
        let msg = catch_msg(SignalRuntime::flush);
        assert!(
            msg.is_some(),
            "the panic must propagate to the flush caller, not be swallowed"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "no dirty bit may be stranded by the aborted round"
        );

        // Self-heal: the next dep write must converge and be observed.
        src.set(3);
        let msg2 = catch_msg(SignalRuntime::flush);
        assert_eq!(msg2, None, "the graph must not re-trip on the next flush");
        assert_eq!(
            d.peek().0,
            30,
            "the derived must converge on the next write"
        );
        assert_eq!(
            log.borrow().last().copied(),
            Some(30),
            "and its subscriber must be notified — the dep set survived the panic"
        );

        drop(d);
        drop(_obs);
        drop(src);
        drop(log);
        assert_eq!(settled(), base, "and nothing leaked");
    });
}

thread_local! {
    static G5_BOOM: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Debug)]
struct BoomMidFlush(i32);

impl MemoEq for BoomMidFlush {
    fn memo_eq(&self, other: &Self) -> bool {
        if G5_BOOM.with(|b| b.get()) {
            G5_BOOM.with(|b| b.set(false));
            panic!("hostile memo_eq: panic mid-flush");
        }
        self.0 == other.0
    }
}

// =========================================================================
// G6 — a `memo_eq` that reads the derived's OWN output still converges.
// =========================================================================
//
// The sharpest re-entrancy available to a comparison: read the very cell the
// comparison is deciding whether to write, from inside the tracked run, i.e. a
// dynamic self-edge minted by the memo itself. It does not deadlock, does not
// trip `FLUSH_ITER_CAP`, and converges to the honest value.
#[test]
fn g6_a_memo_eq_that_reads_the_deriveds_own_output_still_converges() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let d = {
            let s = src.clone();
            derived(move || SelfReader(s.get() * 10))
        };
        G6_SELF.with(|s| *s.borrow_mut() = Some(d.downgrade()));
        SignalRuntime::flush();

        let msg = catch_msg(|| {
            for n in 2..6 {
                src.set(n);
                SignalRuntime::flush();
            }
        });
        assert_eq!(
            msg, None,
            "a self-reading comparison must not panic or trip the cap"
        );
        assert_eq!(d.peek().0, 50, "and the derived must converge");
        assert!(!SignalRuntime::has_pending(), "and leave nothing pending");

        G6_SELF.with(|s| *s.borrow_mut() = None);
        drop(d);
        drop(src);
        assert_eq!(settled(), base, "and nothing leaked");
    });
}

thread_local! {
    static G6_SELF: RefCell<Option<WeakReadSignal<SelfReader>>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
struct SelfReader(i32);

impl MemoEq for SelfReader {
    fn memo_eq(&self, other: &Self) -> bool {
        let _ = G6_SELF.with(|s| {
            s.borrow()
                .as_ref()
                .and_then(|w| w.upgrade())
                .map(|h| h.get())
        });
        self.0 == other.0
    }
}

// =========================================================================
// G7 — finding P1 itself stays closed on the blessed routes.
// =========================================================================
//
// The direct regression pin for the fix this wave is auditing: a NaN-valued
// `derived` must notify ZERO times across ten no-op writes to its upstream
// dep, on every sanctioned route (bare `f64`, `Option<f64>` forwarding, a
// `memo_eq_fields!` composite, a geo primitive). The counter-control is a
// derived that genuinely changes on each write — it must notify all ten
// times, so the measurement cannot pass by simply being deaf.
#[test]
fn g7_a_nan_valued_derived_notifies_zero_times_on_every_blessed_route() {
    on_main(|| {
        let scalar = spurious_notifications(|tick| {
            derived(move || {
                let _ = tick.get();
                f64::NAN
            })
        });
        assert_eq!(scalar, 0, "bare `f64` route notified {scalar}/10");

        let optional = spurious_notifications(|tick| {
            derived(move || {
                let _ = tick.get();
                Some(f32::NAN)
            })
        });
        assert_eq!(
            optional, 0,
            "`Option<f32>` forwarding notified {optional}/10"
        );

        let composite = spurious_notifications(|tick| {
            derived(move || Leaf {
                w: f32::NAN,
                label: format!("{}", tick.get()),
            })
        });
        assert_eq!(
            composite, 0,
            "`memo_eq_fields!` composite notified {composite}/10"
        );

        let geo = spurious_notifications(|tick| {
            derived(move || {
                let _ = tick.get();
                openapp_geo::Size {
                    width: f32::NAN,
                    height: f32::NAN,
                }
            })
        });
        assert_eq!(geo, 0, "`openapp_geo::Size` notified {geo}/10");

        // COUNTER-CONTROL: a derived that really changes must notify 10/10.
        let changing = {
            let n = Rc::new(Cell::new(0_i32));
            spurious_notifications(|tick| {
                let n = Rc::clone(&n);
                derived(move || {
                    let _ = tick.get();
                    n.set(n.get() + 1);
                    n.get()
                })
            })
        };
        assert_eq!(
            changing, 10,
            "COUNTER-CONTROL BROKEN — a genuinely changing derived must notify \
             on all ten writes, or the zeros above prove nothing; got {changing}"
        );
    });
}
