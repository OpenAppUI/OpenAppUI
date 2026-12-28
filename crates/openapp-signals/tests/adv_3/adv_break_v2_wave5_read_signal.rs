//! ADVERSARIAL BREAK-IT suite, WAVE 5 (branch `sv2-wave5`, pinned at `c9774c9c5`).
//!
//! **Surface: the brand-new [`ReadSignal<T>`] / [`WeakReadSignal<T>`] handles —
//! `src/read_signal.rs`, 243 lines landed by `bbf74479b`, extended by
//! `c9774c9c5`.**
//!
//! Wave 2's finding **N2** was "a `derived` output is fully writable". The fix
//! is type-level: `derived` now hands back a handle with no mutator on it. The
//! claims that fix makes, quoted verbatim from the code and the doctrine it
//! shipped with:
//!
//! 1. `read_signal.rs:10-14` — *"Same cell, same token, same subscription
//!    behavior as `Signal<T>` […] There is no `set`, no `update`, and no
//!    conversion back to a `Signal<T>`."*
//! 2. `read_signal.rs:36-44` — *"`ReadSignal<T>` is an **owning** handle […]
//!    the LAST handle to drop — `Signal` or `ReadSignal`, they share one strong
//!    count — queues the cell (and, for a derived, its recompute computation)
//!    on the reclaim graveyard. Holding a `ReadSignal` is therefore proof the
//!    cell is alive, exactly as for `Signal`."*
//! 3. `read_signal.rs:46-49` — *"`downgrade` yields a `WeakReadSignal<T>` […]
//!    It deliberately does **not** produce a `WeakSignal<T>`: a weak round-trip
//!    that handed back a writable handle would be a hole straight through the
//!    read-only guarantee."*
//! 4. `bbf74479b`'s message — *"There is no route back: no
//!    `From<ReadSignal<T>> for Signal<T>`, no method that hands out a
//!    `Signal<T>` […] and `WeakReadSignal::upgrade` yields a `ReadSignal`."*
//! 5. `c9774c9c5` §2 — *"READ-ONLY BUILDERS took a bare `Signal<T>`, rejecting a
//!    `derived(..)`. Generalized to `impl Into<ReadSignal<T>>`."*
//! 6. `docs/ARCHITECTURE.md` §4.2, BINDING, added by `c9774c9c5` — *"(2)
//!    `ReflexiveEq`'s supertrait is `Eq`, so the marker **cannot be applied to a
//!    float-bearing type at all** — `#[derive(Eq)]` rejects a float field."*
//!
//! and, because the same commits mint signal CELLS on a new path:
//!
//! 7. `signal.rs:431-437` — *"[`Signal::new_shared_payload`] is the **ONLY**
//!    constructor that can build a payload capable of forming a reference cycle
//!    […] which is why it is a separate, greppable spelling."*
//!
//! # What held — the `g*` pins
//!
//! **The read-only SEAL itself is airtight and I could not falsify it.** There
//! is exactly one `-> Signal<` in the whole crate that is reachable from a
//! `ReadSignal`, and it is the PRIVATE `as_signal` helper; every public method
//! consumes it inside one expression. `WeakReadSignal::upgrade` yields a
//! `ReadSignal`. There is no `Deref` / `AsRef` / `Borrow` / `DerefMut` on the
//! type, no public field, and no `From<ReadSignal<T>> for Signal<T>`. The
//! OWNERSHIP claim (2) also held under every drop order I could build: a
//! `read_only()` view really does keep a source cell alive after the last
//! `Signal<T>` is gone, a derived really is retired as a UNIT (cell **and**
//! recompute) when the last `ReadSignal` clone drops, a whole derived CHAIN
//! cascades out in ONE drain, and the graveyard-window resurrection attack that
//! wave 4 ran against `WeakSignal` fails identically against `WeakReadSignal` —
//! `upgrade()` flips to `None` at the same instant the grave is pushed, from
//! ordinary code AND from inside the reclaimed payload's own `Drop`. A hostile
//! memo comparison that retires the derived from inside its own recompute — a
//! window that only exists because `6ec897697` hoisted the comparison OUT of the
//! graph borrow — unwinds cleanly and leaks nothing. Those are `g1`..`g11`.
//!
//! # What broke — the `w*` witnesses
//!
//! * `w1` — claim 6 is **false**. `Eq` is a marker trait with no methods:
//!   `impl Eq for MyFloatStruct {}` written BY HAND compiles, so
//!   `impl ReflexiveEq for MyFloatStruct {}` compiles, so the blanket
//!   `MemoEq` picks up an irreflexive `==` and **finding P1 is fully
//!   re-opened for that type** — silently, with no panic, no log and no
//!   `debug_assert`. Only `#[derive(Eq)]` performs the field check the
//!   doctrine credits to "the compiler". Measured: 10 spurious downstream
//!   notifications out of 10 no-op upstream writes, against 0 for the
//!   `memo_eq_fields!` control.
//! * `w2` — claim 5 is only half kept. The three PUBLIC widget-subscription
//!   trampolines on `SignalRuntime` (`subscribe_widget`,
//!   `signal_widget_subscriber_count`, `widget_signal_field_tags`) still take
//!   `&Signal<T>`, i.e. they demand the WRITE privilege to declare or inspect a
//!   pure READ edge. A `derived(..)` output — and every widget field
//!   `c9774c9c5` just converted to store `ReadSignal<T>` — is structurally
//!   locked out of the §12.3 dirty-tracking index's explicit entry point.
//! * `w3` — claim 7 is false. `derived_with_eq<T: Clone + 'static>` is NEW in
//!   `bbf74479b` and allocates a signal cell with **no `Send` bound**, so a
//!   derived's own payload can own a `ReadSignal` to its own cell: the pair,
//!   plus every dep the closure captured, is permanently un-reclaimable. The
//!   greppable-spelling audit story `new_shared_payload` rests on does not
//!   cover it.
//!
//! Deliberately NOT re-reported (waves 1-4 own them): the writable derived
//! output itself, the orphaned-derived stale read, the registration leak, the
//! nested-flush cap defeat, the un-capped graveyard drain, the graveyard's
//! invisibility to `has_pending`, the non-atomic derived-pair dispose, the
//! owner-less widget subscription index.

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
    derived, derived_with_eq, guarded_effect, memo_eq_fields, EffectHandle, ReadSignal,
    ReflexiveEq, Signal, SignalRuntime, SignalScope,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain. Every count
/// assertion in this file is a DELTA against a baseline taken at the top of the
/// test body, because the worker thread is shared across tests in this file.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Counts WITHOUT draining — the graveyard window itself.
fn raw_counts() -> (usize, usize) {
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f` with the panic hook silenced, returning its value or `None` if it
/// panicked. The quiet-hook half matters: the shapes measured here are
/// EXPECTED to panic once the runtime reports them, and an unsilenced hook
/// would bury the real assertion output under a stack trace.
fn catch_unwind_quiet<R, F: FnOnce() -> R>(f: F) -> Option<R> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.ok()
}

fn expect_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

/// The crate's own `src/` directory, for the AP#15 source-presence pins.
fn src_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn read_src(name: &str) -> String {
    let p = src_dir().join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

/// Drop comment delimiters (the one lexer, `openapp_test_source::walk`, keeps each
/// comment's prose) and collapse every whitespace run, so a source-presence
/// probe matches a claim regardless of where the author's line wrapping happens
/// to fall.
fn flattened(name: &str) -> String {
    openapp_test_source::walk::lex(&read_src(name))
        .expect("source-presence input must lex")
        .without_delimiters()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// =========================================================================
// w1 — the `Eq` supertrait is a PAPER seal.
// =========================================================================

/// A float-bearing value type whose author hand-wrote `impl Eq`.
///
/// This is not exotic: `Eq` is a marker trait with no methods and no
/// compiler-enforced obligation outside `#[derive(Eq)]`, and hand-writing it
/// next to a hand-written or derived `PartialEq` is everyday Rust. The moment
/// it exists, `impl ReflexiveEq` is accepted and the blanket
/// `impl<T: ReflexiveEq> MemoEq for T { self == other }` (openapp-geo
/// `memo_eq.rs:217`) hands `derived` the very `PartialEq` finding P1 condemned.
#[derive(Clone, Debug, PartialEq)]
struct BlessedRatio {
    w: f64,
    tag: u32,
}
// The whole finding in two lines. `#[derive(Eq)]` would REJECT this type (the
// `f64` field has no `Eq`); the hand-written impl is accepted verbatim.
impl Eq for BlessedRatio {}
impl ReflexiveEq for BlessedRatio {}

/// The CONTROL: the same shape, declared the way ARCH §4.2 says a
/// float-bearing type must be declared.
#[derive(Clone, Debug, PartialEq)]
struct FieldwiseRatio {
    w: f64,
    tag: u32,
}
memo_eq_fields!(FieldwiseRatio { w, tag });

// =========================================================================

// w1 — ARCH §4.2 (BINDING, added by `c9774c9c5`) states that `ReflexiveEq`'s
// `Eq` supertrait means the marker "cannot be applied to a float-bearing type
// at all". It can: `impl Eq for T {}` is a hand-writable marker. This test
// drives the exact P1 measurement (ten NO-OP upstream writes, count the
// downstream notifications) through such a type, and asserts the framework
// REPORTS the irreflexive comparison instead of silently degrading. The CONTROL
// arm is the `memo_eq_fields!` sibling, which memoizes perfectly.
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
// every observable: the CONTROL (`memo_eq_fields!` memoizes a NaN-valued
// derived perfectly — 0 notifications for 10 no-op upstream writes) pins the
// SANCTIONED route working, has no profile dependence whatever, and whole-test
// gating silently retired it from the profile that ships. The RELEASE side of
// the refusal is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[test]
fn w1_an_irreflexive_memo_equality_must_not_be_silently_accepted() {
    let (blessed_notifies, control_notifies, diagnosed) = on_main(|| {
        // ---- CONTROL: `memo_eq_fields!`, the sanctioned route. ------------
        let control_notifies = {
            let src = Signal::new(0.0_f64);
            let d = derived({
                let src = src.clone();
                // A layout ratio over a zero extent — P1's canonical shape
                // (`0.0 / 0.0` is NaN, not an infinity).
                move || {
                    let x = src.get();
                    FieldwiseRatio { w: x / x, tag: 7 }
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
            assert!(d.peek().w.is_nan(), "control setup: value must be NaN");
            let before = runs.get();
            for _ in 0..10 {
                src.set(0.0); // NO-OP write: same value, source writes never memoize
                SignalRuntime::flush();
            }
            let after = runs.get();
            drop(h);
            after - before
        };

        // ---- ATTACK: the hand-written `impl Eq` route. --------------------
        //
        // HARNESS REPAIR (open-ledger card 7). This measurement is now run
        // under a caught panic, exactly as `adv_break_v2_wave5_memo_eq.rs::w2`
        // already does for the identical shape, and for the reason that witness
        // states in its own comment: "Run under a caught panic so that a
        // legitimate 'detect and refuse' fix greens this witness just as a
        // 'tolerate' fix would." This file's arm was not, so the very fix its
        // own `diagnosed` assertion below DEMANDS — a panic naming the broken
        // reflexivity contract — made the test abort HERE, before reaching that
        // assertion. That is an authoring defect in the harness, not a change
        // to what the witness pins: `diagnosed` is untouched and still requires
        // the framework to REPORT, not absorb. `blessed_notifies` becomes
        // `None` when the runtime refuses, which is the outcome being measured.
        let blessed_notifies: Option<usize> = catch_unwind_quiet(|| {
            let src = Signal::new(0.0_f64);
            let d = derived({
                let src = src.clone();
                move || {
                    let x = src.get();
                    BlessedRatio { w: x / x, tag: 7 }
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
            assert!(d.peek().w.is_nan(), "attack setup: value must be NaN");
            let before = runs.get();
            for _ in 0..10 {
                src.set(0.0);
                SignalRuntime::flush();
            }
            let after = runs.get();
            drop(h);
            after - before
        });

        // ---- Does the framework SAY anything? -----------------------------
        // The whole ask: an irreflexive memo comparison is a broken invariant,
        // and a broken invariant must be reported, not absorbed.
        let diagnosed = expect_panic(|| {
            let src = Signal::new(0.0_f64);
            let d = derived({
                let src = src.clone();
                move || {
                    let x = src.get();
                    BlessedRatio { w: x / x, tag: 7 }
                }
            });
            SignalRuntime::flush();
            src.set(0.0);
            SignalRuntime::flush();
            let _ = d.peek();
        });
        SignalRuntime::drain_graveyard();

        (blessed_notifies, control_notifies, diagnosed)
    });

    assert_eq!(
        control_notifies, 0,
        "CONTROL BROKEN — the `memo_eq_fields!` route must memoize a NaN-valued \
         derived perfectly (0 downstream notifications for 10 no-op upstream \
         writes); measured {control_notifies}. If this arm fails the whole \
         comparison is meaningless."
    );

    #[cfg(not(debug_assertions))]
    let _ = (diagnosed, blessed_notifies);
    // DEBUG-ONLY: the diagnosis IS `assert_memo_eq_reflexive`.
    #[cfg(debug_assertions)]
    assert!(
        diagnosed,
        "An IRREFLEXIVE `MemoEq` comparison is silently accepted, and finding P1 \
         is fully re-opened for any float-bearing type whose author hand-wrote \
         `impl Eq`.\n\
         \n\
         MEASURED: {blessed_notifies:?} spurious downstream notifications for 10 \
         NO-OP upstream writes (control, via `memo_eq_fields!`: \
         {control_notifies}). Memoization is permanently OFF for this derived — \
         the exact P1 signature, at the exact P1 moment (a layout ratio divided \
         by a zero extent).\n\
         \n\
         MECHANISM. `docs/ARCHITECTURE.md` §4.2 states as BINDING doctrine that \
         \"`ReflexiveEq`'s supertrait is `Eq`, so the marker cannot be applied to \
         a float-bearing type at all — `#[derive(Eq)]` rejects a float field\", \
         and `c9774c9c5`'s message says the mistake is \"now INEXPRESSIBLE […] a \
         rustdoc footgun warning became a compile error\". That is false. `Eq` \
         (`core::cmp::Eq`) is a MARKER trait with no methods; only the DERIVE \
         macro emits the `AssertParamIsEq` field check. A hand-written `impl Eq \
         for BlessedRatio {{}}` — three tokens, no `unsafe`, and mandatory for \
         any type with a hand-written `PartialEq` — compiles, so \
         `impl ReflexiveEq for BlessedRatio {{}}` compiles, so \
         openapp-geo `memo_eq.rs:217`'s blanket `impl<T: ReflexiveEq> MemoEq for \
         T {{ self == other }}` hands `signal.rs:1121`'s \
         `eq(old, &new_value)` the irreflexive `PartialEq` the P1 fix existed to \
         remove. Nothing anywhere checks reflexivity at runtime.\n\
         \n\
         CONSEQUENCE. Silent, unbounded spurious downstream work: every effect \
         and every widget subscribed to the derived re-runs on every write to \
         every upstream dep, forever, with `has_pending()` reporting nothing \
         unusual and no diagnostic naming the type. This is a REGRESSION HOLE in \
         the P1 fix, not the original P1: the fix's own seal is what is claimed \
         to close it.\n\
         \n\
         SUGGESTED FIX (cheap, and it is what this assertion asks for): in \
         `write_derived_memoized` (signal.rs:1117-1122), under \
         `#[cfg(debug_assertions)]` only, verify the supplied comparison is \
         reflexive before trusting it —\n\
         \n    debug_assert!(\n\
         \x20       eq(&new_value, &new_value),\n\
         \x20       \"openapp-signals: the MemoEq impl for {{}} is NOT reflexive \
         (v.memo_eq(&v) == false). Finding P1 is re-opened for this derived: \
         memoization is permanently off. If the type carries an f32/f64, declare \
         it with memo_eq_fields! instead of impl ReflexiveEq.\", \
         std::any::type_name::<T>()\n\
         \x20   );\n\
         \n\
         and correct the ARCH §4.2 sentence to say the `Eq` supertrait blocks \
         `#[derive(Eq)]`, not that it makes the mistake inexpressible. \
         (`memo_eq.rs`'s own \"route 4\" paragraph already concedes there is a \
         route the supertrait cannot police — the BINDING doctrine two files away \
         does not.)"
    );
}

// =========================================================================
// w2 — the read-only conversion stops at the crate boundary.
// =========================================================================

// w2 — `c9774c9c5` §2 generalized the read-only WIDGET BUILDERS to
// `impl Into<ReadSignal<T>>` so a `derived(..)` output is a valid argument.
// The three PUBLIC widget-subscription trampolines on `SignalRuntime` — the
// §12.3 dirty-tracking index's own entry points, and the purest read edges in
// the crate — were not converted and still demand `&Signal<T>`. This test pins
// the source-level shape (AP#15 source-presence idiom) with the CONTROL that
// the read-only conversion DID reach `derived`'s own return type.
#[test]
fn w2_the_widget_subscription_trampolines_must_accept_a_read_only_handle() {
    let runtime_src = read_src("runtime.rs");

    // CONTROL — the conversion demonstrably landed where the fix looked.
    let derived_src = read_src("derived.rs");
    assert!(
        derived_src.contains("-> ReadSignal<T>"),
        "CONTROL BROKEN — `derived` should return `ReadSignal<T>` at this commit; \
         the read-only fix is not present in derived.rs at all."
    );
    assert!(
        read_src("read_signal.rs").contains("impl<T: 'static> From<Signal<T>> for ReadSignal<T>"),
        "CONTROL BROKEN — the `From<Signal<T>> for ReadSignal<T>` narrowing that \
         makes `impl Into<ReadSignal<T>>` accept both handle kinds is missing."
    );

    // The three trampolines, by their exact current parameter spelling.
    let writable_only: Vec<&str> = [
        "signal: &crate::Signal<T>,\n        tag: FieldTag,", // subscribe_widget
        "pub fn signal_widget_subscriber_count<T: 'static>(signal: &crate::Signal<T>)",
        "signal: &crate::Signal<T>,\n    ) -> Vec<FieldTag>", // widget_signal_field_tags
    ]
    .into_iter()
    .filter(|needle| runtime_src.contains(needle))
    .collect();
    let n_writable = writable_only.len();

    assert!(
        writable_only.is_empty(),
        "The §12.3 widget-subscription trampolines still demand the WRITE \
         privilege to declare or inspect a pure READ edge. {n_writable} of 3 still \
         take a bare `&Signal<T>`: {writable_only:?}\n\
         \n\
         MECHANISM. runtime.rs:807 `SignalRuntime::subscribe_widget<T>(widget_id, \
         signal: &crate::Signal<T>, tag)`, runtime.rs:838 \
         `signal_widget_subscriber_count<T>(signal: &crate::Signal<T>)` and \
         runtime.rs:1178 `widget_signal_field_tags<T>(widget_id, signal: \
         &crate::Signal<T>)` are all `pub` (NOT test-support-gated) and all reach \
         the cell through `Signal::signal_key_pub()`. `ReadSignal<T>` has no \
         `signal_key_pub`, no `Deref` to `Signal<T>`, and no conversion into one \
         — by design (finding N2). So there is NO expressible call.\n\
         \n\
         CONSEQUENCE. Since `bbf74479b` every `derived(..)` output is a \
         `ReadSignal<T>`, and `c9774c9c5` converted `SelectableRow::selected`, \
         `Combobox::options`, `CommandPalette::items`, `WidgetApp::theme` and \
         `WidgetApp::accessibility_preferences` to STORE `ReadSignal<T>`. A \
         widget holding one of those fields cannot register an explicit \
         `(widget, signal, FieldTag::LayoutAffecting)` edge, and no code — \
         devtools, a ship-gate, the wave-4 widget-index work — can ask \"how many \
         widgets subscribe to this derived?\" or \"with which FieldTag?\". The \
         implicit `record_widget_read` path inside `paint()`/`layout()` still \
         works, so the gap is silent: it removes the EXPLICIT declaration and \
         ALL introspection for exactly the cell class (derived outputs) the \
         read-only fix just made ubiquitous.\n\
         \n\
         SUGGESTED FIX. Take `impl Into<ReadSignal<T>>` (or `&ReadSignal<T>`) on \
         all three and resolve the key through the read-only handle — the same \
         one-line generalization `c9774c9c5` §2 applied to the widget builders. \
         `subscribe_widget` writes only the INDEX, never the cell, so nothing \
         about N2 is weakened by accepting a read-only handle there."
    );
}

// =========================================================================
// GREEN PINS — attacks that FAILED. These are the evidence the seal holds.
// =========================================================================

// g1 — read_signal.rs:36-44 claims a `ReadSignal` co-owns the cell on the SAME
// strong count as `Signal`, so a `read_only()` view keeps a source alive after
// the last writable handle is gone, and the cell retires when IT drops. Both
// drop orders, count-pinned on BOTH counters.
#[test]
fn g1_a_read_only_view_co_owns_its_source_cell_in_both_drop_orders() {
    on_main(|| {
        // Order A: drop the writable handle first.
        let base = settled();
        let s = Signal::new(7_i32);
        let r = s.read_only();
        assert_eq!(r.id(), s.id(), "one cell, two handles");
        drop(s);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            r.peek(),
            7,
            "the read-only view must keep the cell alive and readable"
        );
        assert_eq!(
            SignalRuntime::signal_count() - base.0,
            1,
            "exactly one cell still resident"
        );
        drop(r);
        assert_eq!(settled(), base, "last handle drop retires the cell");

        // Order B: drop the read-only view first.
        let base = settled();
        let s = Signal::new(11_i32);
        let r = s.read_only();
        drop(r);
        SignalRuntime::drain_graveyard();
        assert_eq!(s.peek(), 11, "the writable handle still owns the cell");
        s.set(12);
        SignalRuntime::flush();
        assert_eq!(s.peek(), 12);
        drop(s);
        assert_eq!(settled(), base, "last handle drop retires the cell");
    });
}

// g2 — derived.rs:60-66 + read_signal.rs:36-44: a `derived` is a UNIT (output
// cell + recompute) owned by its handle, and the LAST ReadSignal clone retires
// BOTH halves. Attack: drop the ORIGINAL handle, keep a clone, and prove the
// derived is still live reactive machinery (not a frozen survivor) by driving
// it through a value sequence — then count-pin the unit retirement.
#[test]
fn g2_the_derived_unit_retires_when_the_last_read_signal_clone_drops() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let d = derived({
            let src = src.clone();
            move || src.get() * 2
        });
        SignalRuntime::flush();

        let d2 = d.clone();
        drop(d); // the ORIGINAL is gone; only the clone owns the unit now.

        // A frozen cell cannot pass this: the sequence repeats and returns.
        for v in [5_i32, 5, 2, 9, 2] {
            src.set(v);
            SignalRuntime::flush();
            assert_eq!(
                d2.peek(),
                v * 2,
                "clone-owned derived must keep recomputing"
            );
        }

        assert_eq!(
            (
                SignalRuntime::signal_count() - base.0,
                SignalRuntime::computation_count() - base.1
            ),
            (2, 1),
            "source cell + derived output cell + one recompute"
        );

        drop(d2);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            (
                SignalRuntime::signal_count() - base.0,
                SignalRuntime::computation_count() - base.1
            ),
            (1, 0),
            "the PAIR retires together — output cell AND recompute"
        );
        drop(src);
        assert_eq!(settled(), base);
    });
}

// g3 — the wave-4 graveyard-window attack, re-run against the NEW weak type.
// `WeakReadSignal::upgrade` must flip to `None` at the same instant the grave
// is pushed — before any drain — or the resurrection window wave 4 could not
// find on `WeakSignal` would exist on its read-only twin.
#[test]
fn g3_weak_read_signal_never_resurrects_a_queued_cell() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(3_i32);
        let d = derived({
            let src = src.clone();
            move || src.get() + 100
        });
        SignalRuntime::flush();
        let w = d.downgrade();
        assert!(w.upgrade().is_some(), "live handle ⇒ upgrade succeeds");

        let before_drop = raw_counts();
        drop(d);
        // THE WINDOW: grave pushed, drain NOT yet run — the cell is still
        // physically resident in the slotmap.
        assert_eq!(
            raw_counts(),
            before_drop,
            "setup: the cell must still be resident (this IS the window)"
        );
        assert!(
            w.upgrade().is_none(),
            "a WeakReadSignal must NOT hand out an owner for a cell that is \
             already queued for reclaim"
        );
        SignalRuntime::drain_graveyard();
        assert!(w.upgrade().is_none(), "and still none after the drain");

        drop(src);
        assert_eq!(settled(), base);
        drop(w);
    });
}

// g4 — the converse of g3: an upgrade taken WHILE a strong handle survives must
// be a genuine co-owner that defers the whole reclaim, recompute included,
// across both a `flush()` and an explicit `drain_graveyard()`.
#[test]
fn g4_a_weak_read_signal_upgrade_is_a_genuine_co_owner() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(4_i32);
        let d = derived({
            let src = src.clone();
            move || src.get() * 3
        });
        SignalRuntime::flush();
        let w = d.downgrade();
        let up = w.upgrade().expect("live handle");
        drop(d); // `up` is now the sole owner.

        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        assert_eq!(up.peek(), 12, "the upgraded handle deferred the reclaim");

        src.set(10);
        SignalRuntime::flush();
        assert_eq!(
            up.peek(),
            30,
            "and the RECOMPUTE half survived too — not just the cell"
        );
        assert!(
            w.upgrade().is_some(),
            "the weak still upgrades while `up` lives"
        );

        drop(up);
        SignalRuntime::drain_graveyard();
        assert!(w.upgrade().is_none());
        drop(src);
        assert_eq!(settled(), base);
        drop(w);
    });
}

// g5 — scope.rs:26-33 + derived.rs:63-72 (fix `8a19219ef`, finding F-B): a
// derived is NOT swept by the scope it was registered in. Attack: mint it in a
// transient scope, keep ONLY the ReadSignal, tear the scope down, then drive
// the derived through a repeating sequence — a frozen cell cannot pass — and
// count-pin that the unit still retires cleanly afterwards.
#[test]
fn g5_a_read_signal_held_derived_survives_its_registering_scope() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let d: ReadSignal<i32> = {
            let scope = SignalScope::new();
            let d = scope.run(|| {
                derived({
                    let src = src.clone();
                    move || src.get() * 7
                })
            });
            SignalRuntime::flush();
            d
        }; // scope dropped HERE

        for v in [3_i32, 3, 8, 3] {
            src.set(v);
            SignalRuntime::flush();
            assert_eq!(
                d.peek(),
                v * 7,
                "the derived must keep tracking after its registering scope died"
            );
        }
        drop(d);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::computation_count() - base.1,
            0,
            "the orphaned-scope derived still retires its recompute"
        );
        drop(src);
        assert_eq!(settled(), base);
    });
}

// g6 — the SEAL, AP#15 source-presence (the house idiom; no trybuild here).
// Every route from a `ReadSignal` back to a writable `Signal` must be ABSENT.
// This is deliberately stronger than the existing
// `spec_spec-surface_derived_returns_read_signal_no_memo.rs` pin: it scans the
// WHOLE `src/` tree, not just `read_signal.rs`, so a helper added in any other
// module cannot open the hole unseen.
#[test]
fn g6_no_public_route_leads_from_a_read_signal_back_to_a_writable_signal() {
    let ro = read_src("read_signal.rs");

    // (a) No mutator on the type, under any spelling.
    for banned in [
        "fn set(",
        "fn update(",
        "fn set_write(",
        "fn downgrade_writable",
    ] {
        assert!(
            !ro.contains(banned),
            "read_signal.rs must not carry `{banned}` — that IS finding N2"
        );
    }

    // (b) `as_signal` is the ONE `-> Signal<` in the file, and it is PRIVATE.
    let sig_returns: Vec<&str> = ro
        .lines()
        .filter(|l| l.contains("-> Signal<"))
        .map(|l| l.trim())
        .collect();
    assert_eq!(
        sig_returns,
        vec!["fn as_signal(&self) -> Signal<T> {"],
        "the only `-> Signal<` in read_signal.rs must be the PRIVATE as_signal \
         helper (no `pub`), or a writable handle is reachable"
    );

    // (c) The weak round-trip is read-only.
    assert!(
        ro.contains("pub fn upgrade(&self) -> Option<ReadSignal<T>> {"),
        "WeakReadSignal::upgrade must yield a ReadSignal, never a Signal"
    );

    // (d) One-way conversion only, and no smuggling trait impl on the type.
    assert!(ro.contains("impl<T: 'static> From<Signal<T>> for ReadSignal<T>"));
    assert!(
        !ro.contains("for Signal<T> {") || !ro.contains("From<ReadSignal"),
        "there must be no `From<ReadSignal<T>> for Signal<T>`"
    );
    for banned in [
        "impl<T: 'static> std::ops::Deref for ReadSignal",
        "impl<T: 'static> Deref for ReadSignal",
        "AsRef<Signal<T>> for ReadSignal",
        "Borrow<Signal<T>> for ReadSignal",
    ] {
        assert!(!ro.contains(banned), "`{banned}` would defeat the seal");
    }

    // (e) Nothing ELSE in the crate hands a `Signal<T>` out of a raw key or a
    //     read-only handle. The whole-tree scan.
    let mut offenders: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(src_dir()).expect("read src dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let body = std::fs::read_to_string(&path).expect("read src file");
        for (i, line) in body.lines().enumerate() {
            let t = line.trim();
            if !t.starts_with("pub fn ") && !t.starts_with("pub(crate) fn ") {
                continue;
            }
            if t.contains("-> Signal<") || t.contains("-> Option<Signal<") {
                // Identity is (file, signature) — deliberately NOT the line
                // number. See the note below.
                offenders.push(format!("{name}: {t}"));
                let _ = i;
            }
        }
    }
    // AP#18 REPAIR (2026-07-27). This assertion used to carry the line number
    // (`signal.rs:1229: pub fn upgrade…`). A pure-docs commit shifted that
    // function to :1312 and the pin went RED with the seal completely intact —
    // a false alarm that then hid inside 47 intended RED witnesses, where
    // nothing in the run output distinguished it. A regression pin must fail
    // ONLY when the property it guards fails; keying on a line number makes
    // every edit above the function a false positive. The property is "exactly
    // one function in the crate hands out a writable handle, and it is
    // `WeakSignal::upgrade`" — that is (file, signature), so it is what we
    // compare.
    assert_eq!(
        offenders,
        vec!["signal.rs: pub fn upgrade(&self) -> Option<Signal<T>> {".to_string()],
        "the ONLY function in the crate that hands out a writable `Signal<T>` \
         must be `WeakSignal::upgrade` (reachable only from `Signal::downgrade`, \
         i.e. only from something that already had the write privilege). Any \
         other entry here is a hole through the N2 fix."
    );
}

// g7 — the NEW hazard window opened by `6ec897697`: the memo comparison now
// runs with NO graph borrow held, so it is arbitrary user code that may retire
// the very derived it is comparing for. Attack: a comparison that drops the
// derived's LAST handle and drains the graveyard, from inside its own
// recompute, mid-flush. Must not panic, must not leak, must not corrupt the
// flush.
#[test]
fn g7_a_memo_compare_that_retires_its_own_derived_is_clean() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let slot: Rc<RefCell<Option<ReadSignal<i32>>>> = Rc::new(RefCell::new(None));
        let armed = Rc::new(Cell::new(false));

        let d = derived_with_eq(
            {
                let slot = Rc::clone(&slot);
                let armed = Rc::clone(&armed);
                move |a: &i32, b: &i32| {
                    if armed.get() {
                        armed.set(false);
                        // Retire the derived from inside its own memo compare.
                        slot.borrow_mut().take();
                        SignalRuntime::drain_graveyard();
                    }
                    a == b
                }
            },
            {
                let src = src.clone();
                move || src.get() * 2
            },
        );
        SignalRuntime::flush();
        *slot.borrow_mut() = Some(d.clone());
        drop(d); // `slot` now holds the LAST handle.

        armed.set(true);
        src.set(5);
        SignalRuntime::flush(); // recompute → eq → self-retire → write-back

        // Nothing stranded: both halves gone, the flush converged, and the
        // graph is quiescent.
        SignalRuntime::drain_graveyard();
        assert!(
            slot.borrow().is_none(),
            "the memo compare really did retire the handle"
        );
        assert!(
            !SignalRuntime::has_pending(),
            "the graph must be quiescent after a self-retiring recompute"
        );
        assert_eq!(
            (
                SignalRuntime::signal_count() - base.0,
                SignalRuntime::computation_count() - base.1
            ),
            (1, 0),
            "only the source survives; the derived PAIR is fully reclaimed"
        );

        // The graph is still usable afterwards.
        src.set(6);
        SignalRuntime::flush();
        assert_eq!(src.peek(), 6);
        drop(src);
        assert_eq!(settled(), base);
    });
}

// g8 — read_signal.rs:10-12 claims "same subscription behavior as `Signal<T>`".
// Attack: prove `ReadSignal::get` really subscribes the active computation and
// `ReadSignal::peek` really does not, through a read-only VIEW of a source (the
// access-control half) — the shape a module publishing state actually ships.
#[test]
fn g8_read_signal_get_subscribes_and_peek_does_not_exactly_like_signal() {
    on_main(|| {
        let base = settled();
        let owner = Signal::new(0_i32);
        let published: ReadSignal<i32> = owner.read_only();
        let other = Signal::new(0_i32);

        let tracked = Rc::new(Cell::new(0usize));
        let untracked = Rc::new(Cell::new(0usize));

        let h1: EffectHandle = guarded_effect({
            let p = published.clone();
            let n = Rc::clone(&tracked);
            move || {
                let _ = p.get(); // SUBSCRIBES
                n.set(n.get() + 1);
            }
        });
        let h2: EffectHandle = guarded_effect({
            let p = published.clone();
            let o = other.clone();
            let n = Rc::clone(&untracked);
            move || {
                let _ = o.get(); // the only tracked dep
                let _ = p.peek(); // must NOT subscribe
                n.set(n.get() + 1);
            }
        });
        SignalRuntime::flush();
        let (t0, u0) = (tracked.get(), untracked.get());

        owner.set(1);
        SignalRuntime::flush();
        assert_eq!(
            tracked.get(),
            t0 + 1,
            "get() through a ReadSignal subscribes"
        );
        assert_eq!(untracked.get(), u0, "peek() through a ReadSignal does not");

        // And the access-control claim: the owner's write IS visible.
        assert_eq!(published.peek(), 1);

        drop(h1);
        drop(h2);
        drop(published);
        drop(owner);
        drop(other);
        assert_eq!(settled(), base);
    });
}

// g9 — the CASCADE. A derived's recompute closure captures the ReadSignal of
// the derived it reads, so a chain is owned tail-first. Dropping ONLY the tail
// handle must retire the whole chain — signal.rs:278-283 promises the drain
// "loops until quiescent" precisely because disposing one cell releases the
// last handle to others. A single-pass drain would strand N-1 deriveds per
// chain, permanently, running user code on every source write.
#[test]
fn g9_dropping_the_tail_handle_retires_a_whole_derived_chain_in_one_drain() {
    on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let a = derived({
            let src = src.clone();
            move || src.get() + 1
        });
        let b = derived({
            let a = a.clone();
            move || a.get() * 2
        });
        let c = derived({
            let b = b.clone();
            move || b.get() - 3
        });
        SignalRuntime::flush();
        assert_eq!(c.peek(), (1 + 1) * 2 - 3);

        // Release every handle EXCEPT the tail; the chain is now held solely
        // through the recompute closures.
        drop(a);
        drop(b);
        src.set(4);
        SignalRuntime::flush();
        assert_eq!(
            c.peek(),
            (4 + 1) * 2 - 3,
            "the chain is intact via the tail"
        );
        assert_eq!(
            (
                SignalRuntime::signal_count() - base.0,
                SignalRuntime::computation_count() - base.1
            ),
            (4, 3),
            "source + three derived outputs; three recomputes"
        );

        drop(c);
        SignalRuntime::drain_graveyard(); // ONE drain
        assert_eq!(
            (
                SignalRuntime::signal_count() - base.0,
                SignalRuntime::computation_count() - base.1
            ),
            (1, 0),
            "ONE drain retires the ENTIRE chain — no stranded middle links"
        );
        drop(src);
        assert_eq!(settled(), base);
    });
}

// g10 — no resurrection from inside your own reclaim. The cell's payload `Drop`
// runs during `dispose_signal_cell`, OUTSIDE the graph borrow, and is arbitrary
// user code. If it holds a `WeakReadSignal` to the very cell being reclaimed,
// `upgrade()` must return `None` — otherwise the drain would hand out an owning
// handle to a cell it is in the middle of deleting.
#[test]
fn g10_a_weak_read_signal_cannot_resurrect_a_cell_from_its_own_payload_drop() {
    #[derive(Clone)]
    struct Tomb {
        back: Rc<RefCell<Option<openapp_signals::WeakReadSignal<Tomb>>>>,
        upgraded: Rc<Cell<Option<bool>>>,
    }
    impl Drop for Tomb {
        fn drop(&mut self) {
            if let Some(w) = self.back.borrow().as_ref() {
                self.upgraded.set(Some(w.upgrade().is_some()));
            }
        }
    }

    on_main(|| {
        let base = settled();
        let back: Rc<RefCell<Option<openapp_signals::WeakReadSignal<Tomb>>>> =
            Rc::new(RefCell::new(None));
        let upgraded = Rc::new(Cell::new(None));

        let s = Signal::new_shared_payload(Tomb {
            back: Rc::clone(&back),
            upgraded: Rc::clone(&upgraded),
        });
        let r = s.read_only();
        *back.borrow_mut() = Some(r.downgrade());
        drop(r);
        drop(s);
        SignalRuntime::drain_graveyard();

        assert_eq!(
            upgraded.get(),
            Some(false),
            "the payload Drop ran during reclaim and its WeakReadSignal::upgrade \
             must have returned None"
        );
        *back.borrow_mut() = None;
        assert_eq!(settled(), base);
    });
}

// g11 — the widget REVERSE edge. `ReadSignal::get` inside a widget body
// registers a `(widget, derived-output-cell, tag)` edge in the §12.3 index just
// as `Signal::get` does. When the derived's last handle drops, the drain's
// `dispose_signal_cell` must scrub that edge — a surviving edge would point at
// a reclaimed cell and grow the per-widget index without bound. (This is also
// the ONLY introspection route left open to a derived output; see `w2`.)
#[test]
fn g11_retiring_a_derived_scrubs_its_widget_reverse_edge() {
    use openapp_geo::WidgetId;
    use openapp_signals::FieldTag;
    use std::num::NonZeroU64;

    on_main(|| {
        let base = settled();
        let w = WidgetId::from_raw(NonZeroU64::new(0x5EED_0001).unwrap());
        let src = Signal::new(1_i32);
        let d = derived({
            let src = src.clone();
            move || src.get() * 2
        });
        SignalRuntime::flush();
        {
            let _g = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
            let _ = d.get(); // read through the READ-ONLY handle
        }
        assert_eq!(
            SignalRuntime::widget_subscription_count(w),
            1,
            "ReadSignal::get inside a widget body must register the §12.3 edge"
        );

        drop(d);
        SignalRuntime::drain_graveyard();
        assert_eq!(
            SignalRuntime::widget_subscription_count(w),
            0,
            "retiring the derived must scrub its widget reverse-edge"
        );
        drop(src);
        assert_eq!(settled(), base);
    });
}

// =========================================================================
// w3 — the payload gate that `Signal::new` enforces has no counterpart on
// the `derived` path.
// =========================================================================

/// A `derived` output payload that owns an OWNING handle to its own cell.
///
/// `Signal::new` makes this shape unrepresentable — its `T: Send` bound rejects
/// a `!Send` handle-bearing payload at the call site, which signal.rs's own
/// doctest (signal.rs:400-405) calls *"the compile-time face of the
/// no-payload-cycles rule"*. `derived_with_eq<T: Clone + 'static>` — brand new
/// in `bbf74479b` — carries no such bound.
#[derive(Clone, Default)]
struct SelfOwning(Option<ReadSignal<SelfOwning>>);

impl SelfOwning {
    fn is_armed(&self) -> bool {
        self.0.is_some()
    }
}

/// The CONTROL: the identical shape holding the NON-owning handle instead.
#[derive(Clone, Default)]
struct WeakOwning(Option<openapp_signals::WeakReadSignal<WeakOwning>>);

impl WeakOwning {
    fn is_armed(&self) -> bool {
        self.0.is_some()
    }
}

// w3 — `signal.rs:431-437` states that `Signal::new_shared_payload` is "the
// ONLY constructor that can build a payload capable of forming a reference
// cycle […] which is why it is a separate, greppable spelling". `bbf74479b`
// added a second one. This test builds the cycle through the ordinary
// `derived_with_eq` spelling, measures the permanent leak, contrasts it with
// the `WeakReadSignal` control, and then asserts the crate no longer makes a
// greppability claim it cannot keep.
#[test]
fn w3_the_derived_payload_must_honour_the_no_payload_cycles_gate() {
    let (leaked, control, residue) = on_main(|| {
        let base = settled();

        // ---- ATTACK: an OWNING self-handle in the derived's own payload. ---
        let src = Signal::new(0_i32);
        let slot: Rc<RefCell<SelfOwning>> = Rc::new(RefCell::new(SelfOwning(None)));
        let d = derived_with_eq(|_a: &SelfOwning, _b: &SelfOwning| false, {
            let slot = Rc::clone(&slot);
            let src = src.clone();
            move || {
                let _ = src.get();
                slot.borrow().clone()
            }
        });
        SignalRuntime::flush();
        *slot.borrow_mut() = SelfOwning(Some(d.clone()));
        src.set(1);
        SignalRuntime::flush(); // the self-handle lands IN the cell's payload
        assert!(
            d.peek().is_armed(),
            "setup: the derived's own payload must now hold a ReadSignal to its \
             own cell — that IS the cycle under test"
        );
        *slot.borrow_mut() = SelfOwning(None); // release every external handle
        drop(d);
        SignalRuntime::drain_graveyard();
        SignalRuntime::flush();
        SignalRuntime::drain_graveyard();
        let leaked = (
            SignalRuntime::signal_count() - base.0,
            SignalRuntime::computation_count() - base.1,
        );

        // ---- CONTROL: the same shape with a WeakReadSignal payload. --------
        let base2 = settled();
        let src2 = Signal::new(0_i32);
        let slot2: Rc<RefCell<WeakOwning>> = Rc::new(RefCell::new(WeakOwning(None)));
        let d2 = derived_with_eq(|_a: &WeakOwning, _b: &WeakOwning| false, {
            let slot2 = Rc::clone(&slot2);
            let src2 = src2.clone();
            move || {
                let _ = src2.get();
                slot2.borrow().clone()
            }
        });
        SignalRuntime::flush();
        *slot2.borrow_mut() = WeakOwning(Some(d2.downgrade()));
        src2.set(1);
        SignalRuntime::flush();
        assert!(
            d2.peek().is_armed(),
            "control setup: the payload must hold the WEAK self-handle"
        );
        *slot2.borrow_mut() = WeakOwning(None);
        drop(d2);
        SignalRuntime::drain_graveyard();
        let control = (
            SignalRuntime::signal_count() - base2.0,
            SignalRuntime::computation_count() - base2.1,
        );

        // Everything the caller can still reach is now gone.
        drop(src2);
        drop(src);
        SignalRuntime::drain_graveyard();
        let residue = (
            SignalRuntime::signal_count() as i64 - base.0 as i64,
            SignalRuntime::computation_count() as i64 - base.1 as i64,
        );
        (leaked, control, residue)
    });

    assert_eq!(
        control,
        (1, 0),
        "CONTROL BROKEN — the documented `WeakReadSignal` remedy must let the \
         same shape retire cleanly (only the source cell left); measured \
         {control:?}."
    );

    let signal_src = flattened("signal.rs");
    let derived_src = flattened("derived.rs");

    // RE-DERIVED (open-ledger card 7), exactly as this witness's own CONTROL
    // message instructed ("signal.rs no longer carries the exclusivity claim
    // this witness is written against; re-derive the probe").
    //
    // The old control searched for one verbatim sentence and went RED the
    // moment that sentence was reworded — a needle, not a property, and
    // `adv_break_v2_wave6_meta.rs::w2` filed it as a witness defect. It is
    // replaced by the two properties the witness actually rests on, both keyed
    // on behaviour-bearing source rather than on prose:
    //
    //   (i)  the HATCH still exists and is still ungated — that is what makes
    //        the leak measured above reachable at all; and
    //   (ii) `signal.rs` still documents `new_shared_payload` as the greppable
    //        SOURCE-path escape — so this witness is still aimed at a live
    //        doctrine and not at deleted text.
    let hatch_is_ungated = derived_src.contains("pub fn derived_with_eq<T: Clone + 'static>(")
        && derived_src.contains("pub fn derived<T: Clone + MemoEq + 'static>(");
    let hatch_names_hazard =
        derived_src.contains("new_shared_payload") || derived_src.contains("reference cycle");
    assert!(
        hatch_is_ungated,
        "CONTROL BROKEN — `derived_with_eq<T: Clone + 'static>` / \
         `derived<T: Clone + MemoEq + 'static>` are the ungated cell-minting \
         paths this witness attacks. If they are gone or newly bounded, the \
         leak measured above is unreachable and the probe must be re-derived."
    );
    assert!(
        signal_src.contains("new_shared_payload"),
        "CONTROL BROKEN — signal.rs no longer documents the greppable \
         SOURCE-path escape at all, so there is no doctrine left for this \
         witness to hold to account."
    );

    // The FIXED CONTRACT, both halves of the finding's fix (a). Stated
    // positively — the old form was a triple negation over a rotted needle.
    let claims_exclusive_over_derived = signal_src
        .contains("This is the ONLY constructor that can build a payload capable of forming")
        || signal_src.contains("This is the only constructor that can build a **payload capable");
    assert!(
        !claims_exclusive_over_derived,
        "signal.rs still claims `new_shared_payload` is the ONLY constructor \
         that can build a cycle-capable payload. `derived_with_eq` is bounded \
         `T: Clone + 'static` — no `Send`, no separate spelling — and mints its \
         output cell through the same `allocate_signal_cell`, so a derived's \
         OUTPUT VALUE can own a handle to its own cell. The leak measured above \
         is that shape. An audit of `new_shared_payload` call sites is \
         exhaustive for SOURCE cells and for nothing else, and the rustdoc must \
         say so."
    );

    assert!(
        hatch_names_hazard,
        "The no-payload-cycles gate is enforced on `Signal::new` and ABSENT on the \
         `derived` path, while the doctrine claims the gate is exhaustive.\n\
         \n\
         MEASURED. Through the ordinary `derived_with_eq` spelling, with the last \
         user-reachable handle dropped and the graveyard drained twice: \
         {leaked:?} (signals, computations) still resident; after dropping the \
         source handle too, residue = {residue:?}. The derived output CELL, its \
         RECOMPUTE, and every dep its closure captured are PERMANENTLY immortal. \
         The `WeakReadSignal` control retires to {control:?}.\n\
         \n\
         MECHANISM. `Signal::new` is bounded `T: Send` and signal.rs:400-405's \
         own doctest calls that \"the compile-time face of the no-payload-cycles \
         rule\": a `Signal<T>`/`ReadSignal<T>` is `!Send`, so a handle-bearing \
         payload is rejected at the call site. `Signal::new_shared_payload` is \
         the deliberate escape, and signal.rs:434-437 says of it: \"This is the \
         ONLY constructor that can build a payload capable of forming a reference \
         cycle (a value that transitively owns a handle to its own cell never \
         reaches zero strong count and is never reclaimed) — which is why it is a \
         separate, GREPPABLE spelling\". `bbf74479b` added \
         `derived_with_eq<T: Clone + 'static>` (derived.rs:163-169), which \
         allocates a signal cell via `allocate_signal_cell::<T>` with NO `Send` \
         bound, NO `MemoEq` bound and NO separate spelling — so `T` may be, and \
         here is, a struct owning a `ReadSignal<T>` to that very cell. (Plain \
         `derived` reaches the same place with one extra hand-written `MemoEq`.) \
         The greppability the doctrine rests on is therefore false: an audit of \
         `new_shared_payload` call sites misses every handle-bearing derived \
         payload in the codebase.\n\
         \n\
         CONSEQUENCE. A permanently un-reclaimable derived UNIT — output cell + \
         recompute + every signal the closure captured — with no panic, no \
         `has_pending()` signal, and nothing on the public surface that reports \
         it. The one voice the framework has is `leak_sentinel::site_table()`, \
         which is DEBUG-ONLY and whose warning threshold is \
         `DEFAULT_THRESHOLD = 100` live cells per site, so a handful of these \
         never warns at all. This is exactly the leak-by-losing-track class the \
         V2 token model was built to retire, re-opened by the new hatch.\n\
         \n\
         SUGGESTED FIX, cheapest first: (a) name the hazard AT the hatch — \
         `derived_with_eq`'s rustdoc must carry the `new_shared_payload` \
         cross-reference and the cycle warning, and signal.rs:434-437 must stop \
         claiming exclusivity (this assertion greens on either); (b) better, \
         mirror the source API exactly — bound `derived`/`derived_with_eq` on \
         `T: Send` and add a greppable `derived_shared_payload` / \
         `derived_with_eq_shared_payload` escape carrying the same \
         `#[track_caller]` mint-site record, so the compile-time gate and the \
         audit story are identical on both cell-minting paths."
    );
}
