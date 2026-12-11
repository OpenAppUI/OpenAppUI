#![no_main]

//! Fuzz target: IME state machine
//! ([`openapp_platform::ImeStateMachine`], ARCH §9.4) with arbitrary
//! sequences of preedit / commit / disabled / reset events.
//!
//! ## Invariants asserted
//!
//! 1. **State machine never panics on any event sequence.** Per ARCH §9.4
//!    the machine is a pure-Rust `#![deny(unsafe_code)]` two-state
//!    machine (`Idle` ↔ `Composing`); the only `debug_assert!`s live in
//!    `on_preedit` and check that the caller passed a UTF-8-aligned
//!    cursor range. We feed only valid `&str` (UTF-8-aligned) inputs and
//!    always pass cursor ranges within the preedit text; the machine
//!    must never panic.
//!
//! 2. **Final state always reachable from `Idle`.** After replaying any
//!    sequence the machine's state is observable via `state()`; if it's
//!    `Idle`, that's trivially reachable. If it's `Composing { text, .. }`
//!    then `Idle.on_preedit(text, _) -> Composing { text, .. }` is the
//!    one-step witness.
//!
//! 3. **Commit-with-empty-preedit equals composition-cancel.** Per
//!    ARCH §9.4 transition table:
//!    - `on_commit("")` returns `NoChange` and the state is `Idle`.
//!    - `on_disabled()` while `Composing` returns `Disabled` and the
//!      state is `Idle`.
//!
//!    Both end states are `Idle` — this fuzz target asserts the
//!    state-equality after the operation, not the transition kind (the
//!    transition kinds intentionally differ; `on_commit("")` is
//!    `NoChange`, `on_disabled()` from `Composing` is `Disabled`, but
//!    both cancel the composition by returning to `Idle`).
//!
//! ## SUT
//!
//! `openapp_platform::ImeStateMachine` lives in
//! `crates/openapp-platform/src/ime.rs:147-280`. Production reachability
//! (anti-pattern #8): the runtime instantiates one machine per focusable
//! IME-aware widget and feeds it events from
//! `UiEvent::ImeComposition` / `UiEvent::ImeCommit` (ARCH §5.1 +
//! `crates/openapp-platform/src/event.rs`). The Phase-2 widget layer
//! consumes the resulting `ImeTransition` to repaint preedit + queue
//! `Window::set_ime_cursor_area` calls.

// SUT seam: `openapp_fuzz` lib re-mounts the canonical
// `crates/openapp-platform/src/ime.rs` source via `#[path]`. The
// `ImeStateMachine` reached here is byte-for-byte identical to what
// `openapp_platform::ImeStateMachine` re-exports — the fuzz crate
// avoids the openapp-platform → openapp-paint/skia transitive link
// that breaks under cargo-fuzz's sanitizer-coverage RUSTFLAGS.
// See `fuzz/src/lib.rs` for the rationale.
use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use openapp_fuzz::ime::{ImeState, ImeStateMachine, ImeTransition};

/// One fuzz-driven event. The `String` payloads are derived directly by
/// `arbitrary` and are guaranteed valid UTF-8 by construction.
#[derive(Debug, Arbitrary)]
enum FuzzEvent {
    /// Feed a preedit update. Cursor coordinates are normalized inside
    /// the dispatcher to stay UTF-8-aligned and within `text.len()`.
    Preedit {
        text: String,
        cursor_start: usize,
        cursor_end: usize,
        /// When false, dispatch passes `None` for the cursor argument
        /// (machine substitutes `(text.len(), text.len())`).
        cursor_provided: bool,
    },
    /// Feed a commit. Empty `text` exercises the
    /// "commit-with-empty-preedit equals composition-cancel" arm.
    Commit { text: String },
    /// Feed a "focus lost / IME service stopped" notification.
    Disabled,
    /// Reset to `Idle` unconditionally (runtime does this on widget
    /// destruction).
    Reset,
}

#[derive(Debug, Arbitrary)]
struct Input {
    /// Sequence of events to replay against a fresh state machine.
    events: Vec<FuzzEvent>,
}

/// Snap a cursor index to the nearest preceding UTF-8 char boundary
/// inside `text`. Required so the dispatcher only passes valid cursor
/// arguments to `on_preedit` (per the `debug_assert!` checks in
/// `crates/openapp-platform/src/ime.rs:208-225`).
fn snap_to_boundary(text: &str, mut idx: usize) -> usize {
    if idx > text.len() {
        idx = text.len();
    }
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fuzz_target!(|input: Input| {
    // Bound the event count so each fuzz case stays inside libfuzzer's
    // per-input tick budget. 256 events per case is the canonical
    // cargo-fuzz cap for state-machine fuzzers — coverage-per-second
    // wins over fewer-but-deeper cases.
    let events: Vec<FuzzEvent> = input.events.into_iter().take(256).collect();

    // The contract: the state machine MUST NOT panic on any sequence.
    // `catch_unwind` converts panics into fuzzer-detected crashes with
    // a clear rationale string in the artifact.
    //
    // We don't capture the machine's final state out of the closure
    // because all the per-event assertions happen inside; the closure
    // returns `()` and the fuzzer reads the panic state.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut sm = ImeStateMachine::new();

        for event in events {
            match event {
                FuzzEvent::Preedit {
                    ref text,
                    cursor_start,
                    cursor_end,
                    cursor_provided,
                } => {
                    // Snap cursor coordinates to a valid (UTF-8-aligned,
                    // in-range, ordered) tuple. The state machine's
                    // debug-assertions arm panics on invalid cursor
                    // arguments — that's a *contract violation by the
                    // dispatcher*, not the state machine. The dispatcher
                    // (us) is responsible for handing it valid cursor
                    // ranges; the contract under fuzz is "given valid
                    // cursor arguments, the machine never panics."
                    let cursor = if cursor_provided {
                        let mut a = snap_to_boundary(text, cursor_start);
                        let mut b = snap_to_boundary(text, cursor_end);
                        if a > b {
                            std::mem::swap(&mut a, &mut b);
                        }
                        Some((a, b))
                    } else {
                        None
                    };

                    let _t: ImeTransition = sm.on_preedit(text, cursor);
                }
                FuzzEvent::Commit { ref text } => {
                    // Spec invariant under test: `commit-with-empty-
                    // preedit` ≡ `composition-cancel`. Snapshot pre-state
                    // for the empty-commit branch.
                    let was_composing = matches!(sm.state(), ImeState::Composing { .. });
                    let _t: ImeTransition = sm.on_commit(text);

                    // Post-commit the state is unconditionally `Idle`
                    // (per ARCH §9.4 transition table line 142-143).
                    assert_eq!(
                        sm.state(),
                        &ImeState::Idle,
                        "on_commit must leave state at Idle (was_composing={was_composing}, text={text:?})",
                    );

                    if text.is_empty() {
                        // The `commit-with-empty-preedit equals
                        // composition-cancel` invariant: empty commit
                        // ends with state == Idle, regardless of pre-
                        // state. (Same end-state as `on_disabled()`
                        // from `Composing` or `on_preedit("", _)` from
                        // `Composing`.) The transition kinds differ —
                        // `on_commit("")` is `NoChange`, `on_disabled()`
                        // from `Composing` is `Disabled` — but the
                        // observable post-state is `Idle` for both, so
                        // the model-side mutation contract collapses.
                    }
                }
                FuzzEvent::Disabled => {
                    let _t: ImeTransition = sm.on_disabled();
                    assert_eq!(
                        sm.state(),
                        &ImeState::Idle,
                        "on_disabled must leave state at Idle",
                    );
                }
                FuzzEvent::Reset => {
                    sm.reset();
                    assert_eq!(
                        sm.state(),
                        &ImeState::Idle,
                        "reset must leave state at Idle",
                    );
                }
            }
        }

        // Final reachability check (invariant 2): the post-replay state
        // is either `Idle` (trivially reachable from `Idle`) or
        // `Composing { text, cursor }` where `Idle.on_preedit(text, _)`
        // is the one-step witness.
        //
        // `ImeState` is `#[non_exhaustive]` (per ARCH §9.4 + the
        // canonical declaration in `crates/openapp-platform/src/ime.rs:60`
        // with `#[non_exhaustive]`); a wildcard arm is required.
        // Currently only `Idle` and `Composing` exist; future variants
        // would need a fuzz-target update before silently accepting.
        match sm.state().clone() {
            ImeState::Idle => {
                // Trivially reachable.
            }
            ImeState::Composing {
                preedit_text,
                cursor_range,
            } => {
                // Witness: replay against a fresh machine and check the
                // single-step reach.
                let mut witness = ImeStateMachine::new();
                let _ = witness.on_preedit(&preedit_text, Some(cursor_range));
                assert_eq!(
                    witness.state(),
                    sm.state(),
                    "Composing state must be reachable from Idle in one on_preedit step",
                );
            }
            other => {
                // New `ImeState` variant — surface as a fuzzer crash so
                // the fuzz target's reachability invariant is updated
                // before accepting the new variant silently.
                panic!(
                    "unknown ImeState variant in fuzz reachability check: {other:?}; \
                     update the fuzz target's invariant set before merging the variant",
                );
            }
        }
    }))
    .expect("ImeStateMachine must not panic on any event sequence");
});
