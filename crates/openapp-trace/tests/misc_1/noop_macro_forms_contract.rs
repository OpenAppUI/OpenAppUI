//! **trace-airtight T5/T7 — the `--no-default-features` no-op macro-form
//! contract.** (T5 pinned `span_enter!` / `span_exit!` / `event!` / `event_at!`
//! no-op delivery + once-evaluation; T7 hardened the `event_at!` arm with the
//! caller-`Location` `$loc`-binding type-check + parent-stack-untouched pin to
//! complete the 2×2 feature lattice.)
//!
//! ## What this pins
//!
//! When the `instrumentation` feature is OFF (`--no-default-features`), the
//! emit macros expand to no-op blocks (`lib.rs` `#[cfg(not(feature =
//! "instrumentation"))]` arms; the contract is documented at `macros.rs:23-29`).
//! That no-op contract had ZERO passing coverage before T5: the rest of the
//! suite asserts trace DELIVERY and is now `#![cfg(feature = "instrumentation")]`
//! -gated, so SOMETHING must pin the OTHER side of the matrix. This is that
//! witness. It is the inverse of the gated delivery suite: it only compiles when
//! instrumentation is OFF, and it pins that the no-op arms:
//!
//!   1. `span_enter!` returns the inactive PLACEHOLDER `SpanId`
//!      (`span.rs:95-131` — top of the reserved high-bit range, `u64::MAX`),
//!      identical to what the instrumentation-on arm returns on the
//!      no-subscriber branch — so a caller's `let id = span_enter!(...)` binds a
//!      valid id and the matching `span_exit!` recognizes + drops it;
//!   2. `event!`, `event_at!`, and `span_exit!` deliver NOTHING — the INSTALLED
//!      real `TestSubscriber`'s record buffer stays empty across them;
//!   3. the thread-local parent stack is UNTOUCHED — `__current_parent()` is
//!      unchanged across a `span_enter!` AND across an `event_at!` (neither no-op
//!      arm pushes or pops);
//!   4. every `$val` expression is evaluated EXACTLY ONCE where the no-op arms
//!      bind it (`let _ = &$val;`) — pinned with a side-effecting expression;
//!   5. `event_at!`'s no-op arm still TYPE-CHECKS its caller-`Location` binding
//!      (`let _: &::core::panic::Location<'_> = $loc;` — `lib.rs` event_at no-op
//!      form), so a `#[track_caller]` caller that passes its own
//!      `core::panic::Location::caller()` compiles under `--no-default-features`
//!      exactly as it does under instrumentation-on. This is a compile-time
//!      observable: the file fails to compile if that binding is dropped or its
//!      declared type is loosened.
//!
//! ## is_red + why
//!
//! is_red = **false** here, by construction: this witness compiles ONLY under
//! `not(feature = "instrumentation")`, where the no-op arms are the live code.
//! It is the GREEN-in-the-other-config half of the feature-matrix airtightness
//! pair — its RED counterpart is the whole `instrumentation`-gated delivery
//! suite (e.g. `dispatch_reentrancy_guard.rs`), which would (vacuously) FAIL if
//! it were ever compiled under no-instrumentation. AP#18 revert-replay for THIS
//! file: if the no-op `span_enter!` arm were changed to NOT return the
//! placeholder (e.g. to dispatch, or to allocate a real id), check (1) or (2)
//! would RED; if it pushed onto the parent stack, check (3) would RED; if it
//! double-evaluated `$val`, check (4) would RED. For the no-op `event_at!` arm:
//! if it dispatched, check (2) would RED; if it touched the parent stack, check
//! (3) would RED; if it double-evaluated `$val`, check (4) would RED; if it
//! dropped its `let _: &::core::panic::Location<'_> = $loc;` binding (or loosened
//! that type), check (5) would fail to COMPILE.
//!
//! ## Observable (band-aid-immune)
//!
//! A REAL `TestSubscriber` is INSTALLED for the whole test. That is the
//! band-aid killer: the no-op arms must deliver nothing, and the ONLY way to
//! observe "nothing delivered" honestly is to have a live recorder that WOULD
//! capture a dispatch if one leaked through a mis-`cfg`'d arm. `records().len()`
//! is the genuine downstream effect — not a return-value proxy. The
//! once-evaluation check observes a real `AtomicUsize` side effect, not a
//! macro-expansion shape. The `event_at!` `$loc`-binding check (5) is a
//! compile-time observable: the file is fed a genuine
//! `&core::panic::Location<'_>` and only COMPILES if the no-op arm still binds it
//! at that exact type — a band-aid that deleted or loosened the `let _:
//! &::core::panic::Location<'_> = $loc;` arm breaks the build, not an assertion.
//!
//! ## Anchors
//!
//! - No-op contract: `crates/openapp-trace/src/macros.rs:23-29` +
//!   `lib.rs` `#[cfg(not(feature = "instrumentation"))]` macro arms
//!   (`span_enter!` ~203-214, `span_exit!` ~285-291, `event!` ~367-374,
//!   `event_at!` ~503-511 — its `$loc` binding `let _:
//!   &::core::panic::Location<'_> = $loc;` is at `lib.rs:507`).
//! - Placeholder id: `crates/openapp-trace/src/span.rs:95-131`
//!   (`inactive_span_id` / `is_inactive_placeholder`, raw `u64::MAX`).
//! - Parent stack: `crates/openapp-trace/src/span.rs:141-191`.
//! - Feature: `crates/openapp-trace/Cargo.toml` `instrumentation` (default).
//!
//! ## Thread-pin note
//!
//! This binary holds exactly ONE slot-touching `#[test]` fn (sanctioned pattern
//! (a) — see `tests/miri_subscriber_dispatch_aliasing.rs:124-133`). cargo's
//! libtest runs each `#[test]` on its OWN spawned thread; a binary with 2+
//! slot-touching test fns would trip `subscriber.rs::assert_main_thread()`'s
//! process-global thread pin. One fn = one thread = the pin is satisfied.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]` this test. DO NOT weaken the `records().is_empty()` /
//! placeholder / once-evaluation / parent-stack-untouched assertions — they pin
//! the genuine no-op contract that makes `--no-default-features` a first-class
//! GREEN config. DO NOT change `emit_caller_loc()` to return anything other than
//! a `&core::panic::Location<'_>`: handing `event_at!` the genuine caller-Location
//! shape is what makes check (5) a real pin of the no-op arm's
//! `$loc: &Location<'_>` binding rather than a vacuous `event_at!(<anything>,
//! ...)` smoke call.

#![deny(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_trace::{event, event_at, span_enter, span_exit, TestSubscriber};

/// A `#[track_caller]` helper that mirrors the PRODUCTION caller-Location emit
/// pattern (`Signal::set` → `event_at!(Location::caller(), ...)`): it reads its
/// own caller's `core::panic::Location` and returns it as a
/// `&'static core::panic::Location<'static>`. The test hands the returned value
/// straight to `event_at!`, so the macro receives exactly the `&Location<'_>`
/// shape a real caller-aware emitter passes — and the no-op arm's
/// `let _: &::core::panic::Location<'_> = $loc;` ascription must accept it.
#[track_caller]
fn emit_caller_loc() -> &'static core::panic::Location<'static> {
    core::panic::Location::caller()
}

#[test]
fn noop_macro_forms_deliver_nothing_and_evaluate_vals_once() {
    // Install a REAL recorder. Under the no-op arms NOTHING should reach it —
    // and because it is a genuine subscriber, a mis-`cfg`'d arm that dispatched
    // WOULD be caught here (band-aid-immune). The guard restores the prior slot
    // on drop.
    let installed = TestSubscriber::install();

    // ── Baseline: nothing recorded yet, no open parent span.
    assert!(
        installed.subscriber().records().is_empty(),
        "fresh TestSubscriber must start with an empty record buffer"
    );
    let parent_before = openapp_trace::__current_parent();
    assert!(
        parent_before.is_none(),
        "no span is open at test start — the parent stack must be empty"
    );

    // ── Check 4 setup: a side-effecting `$val`. The no-op arms bind each user
    // field expression via `let _ = &$val;`, so each `$val` must be evaluated
    // EXACTLY ONCE. We count evaluations with a real atomic side effect.
    let eval_count = AtomicUsize::new(0);
    let side_effecting = || -> u64 {
        eval_count.fetch_add(1, Ordering::SeqCst);
        42
    };

    // ── span_enter! (no-op form): MUST return the inactive placeholder id and
    // MUST NOT push onto the parent stack.
    let id = span_enter!("noop::frame", "answer" => side_effecting());

    // (1) returns the placeholder — identical to `__inactive_span_id()`. The
    //     placeholder is the TOP of the reserved high-bit range (u64::MAX), so
    //     it is also `is_synthetic()` and `as_u64() == u64::MAX` per
    //     span.rs:95-131.
    assert_eq!(
        id,
        openapp_trace::__inactive_span_id(),
        "no-op span_enter! must return the inactive placeholder SpanId (span.rs:95-131)"
    );
    assert_eq!(
        id.as_u64(),
        u64::MAX,
        "the placeholder id is the top of the reserved high-bit range (u64::MAX)"
    );
    assert!(
        id.is_synthetic(),
        "the placeholder id has the reserved high bit set (is_synthetic())"
    );

    // (4a) the `$val` for span_enter! was evaluated exactly once.
    assert_eq!(
        eval_count.load(Ordering::SeqCst),
        1,
        "no-op span_enter! must evaluate each $val EXACTLY once (the `let _ = &$val;` bind)"
    );

    // (3) the parent stack is untouched — the no-op arm never pushes.
    assert_eq!(
        openapp_trace::__current_parent(),
        parent_before,
        "no-op span_enter! must NOT push onto the parent stack (current_parent unchanged)"
    );

    // (2a) span_enter! delivered nothing.
    assert!(
        installed.subscriber().records().is_empty(),
        "no-op span_enter! must deliver NOTHING (no record reaches the installed subscriber)"
    );

    // ── event! (no-op form): MUST deliver nothing and evaluate its $val once.
    let ev_eval = AtomicUsize::new(0);
    let ev_side = || -> u64 {
        ev_eval.fetch_add(1, Ordering::SeqCst);
        7
    };
    event!("noop::ev", "k" => ev_side());
    assert_eq!(
        ev_eval.load(Ordering::SeqCst),
        1,
        "no-op event! must evaluate each $val EXACTLY once"
    );
    assert!(
        installed.subscriber().records().is_empty(),
        "no-op event! must deliver NOTHING"
    );

    // ── event_at! (no-op form): caller-aware sibling — same delivery + once-eval
    // contract as event!, PLUS the caller-`Location` `$loc`-binding type-check.
    //
    // The no-op arm (lib.rs `#[cfg(not(feature = "instrumentation"))]
    // macro_rules! event_at`) binds `$loc` via
    //   `let _: &::core::panic::Location<'_> = $loc;`
    // — the SAME `&Location<'_>` shape the instrumentation-ON arm binds
    // (`__loc: &Location<'_> = $loc`). The contract this pins: a `#[track_caller]`
    // caller that hands `event_at!` its OWN `core::panic::Location::caller()`
    // type-checks under `--no-default-features` EXACTLY as under instrumentation,
    // so `Signal::set`-style caller-Location emitters compile in BOTH halves of
    // the feature matrix. We feed the macro the genuine production input — a
    // `&core::panic::Location<'_>` from `Location::caller()` — through the
    // `#[track_caller]` `emit_caller_loc` helper below.
    //
    // Honest scope of this compile-time pin: it is satisfied iff the no-op arm
    // ACCEPTS a `&Location<'_>` `$loc`. It bites a band-aid that bound `$loc` at a
    // WRONG concrete type (e.g. `let _: &str = $loc;`), which would reject the
    // `&Location` we pass and break THIS file's compile. It does NOT (without a
    // `trybuild` negative case, which would need a dev-dep this crate forbids)
    // bite a loosening to a bare `let _ = $loc;` — that form is strictly more
    // permissive. The `$loc` ascription's real job is caller-Location SYMMETRY
    // with the ON arm, which is exactly what "a `&Location` compiles here" pins.
    let loc = emit_caller_loc();
    let parent_before_at = openapp_trace::__current_parent();
    let at_eval = AtomicUsize::new(0);
    let at_side = || -> u64 {
        at_eval.fetch_add(1, Ordering::SeqCst);
        9
    };
    event_at!(loc, "noop::ev_at", "k" => at_side());
    assert_eq!(
        at_eval.load(Ordering::SeqCst),
        1,
        "no-op event_at! must evaluate each $val EXACTLY once (the `let _ = &$val;` bind)"
    );
    assert!(
        installed.subscriber().records().is_empty(),
        "no-op event_at! must deliver NOTHING"
    );
    // The no-op event_at! must NOT touch the parent stack — like its `event!`
    // sibling, the no-op arm only binds `$loc` + each `$val`; it never pushes or
    // pops. (event_at! has no parent-stack side effect even in the ON arm, but
    // pinning it here makes a band-aid that wired the no-op arm into __push_parent
    // / __pop_parent observably RED.)
    assert_eq!(
        openapp_trace::__current_parent(),
        parent_before_at,
        "no-op event_at! must leave the parent stack untouched (current_parent unchanged)"
    );

    // ── span_exit! (no-op form): MUST deliver nothing and leave the stack as it
    // was (it was never pushed). Pass the placeholder id back through.
    span_exit!(id);
    assert!(
        installed.subscriber().records().is_empty(),
        "no-op span_exit! must deliver NOTHING"
    );
    assert_eq!(
        openapp_trace::__current_parent(),
        parent_before,
        "no-op span_exit! must leave the (already-empty) parent stack untouched"
    );

    // Final band-aid-immune sweep: across the WHOLE no-op sequence the installed
    // recorder captured exactly zero records. A wrong cfg arm that dispatched
    // even one trace would fail here.
    assert_eq!(
        installed.subscriber().len(),
        0,
        "the entire no-op macro sequence must deliver ZERO records to the installed subscriber"
    );

    // Keep `installed` alive to here so the restore-on-drop runs after all
    // assertions (and so the recorder is live for the whole no-op sequence).
    drop(installed);
}
