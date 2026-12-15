//! Public-surface **property/fuzz** net over the IME state machine
//! ([`openapp_platform::ImeStateMachine`]) — the `ime.rs` half of the capstone
//! card `F-e2e-ime-stateful-fuzz-capstone`.
//!
//! The true cross-layer differential (`translate` at `event_translate.rs:655`
//! vs `on_preedit` at `ime.rs:306`) lives in the crate's in-module tests
//! (`event_translate.rs` → `mod ime_cross_layer_differential_fuzz`) because
//! `translate` is `pub(crate)` and cannot be reached from an integration test.
//! This file exercises the PUBLIC state-machine contract independently: it
//! drives random `on_preedit` / `on_commit` / `on_disabled` sequences against
//! the adversarial-Unicode corpus (astral emoji / surrogate pairs, ZWJ
//! families, flag pairs, combining marks, CJK, RTL, empty) with arbitrary raw
//! cursors, and asserts the state-machine invariants hold after EVERY call:
//!
//! * the state is always `Idle`, or `Composing { preedit, (c0, c1) }` with
//!   `preedit` non-empty, `preedit.len() <= MAX_IME_COMPOSITION_BYTES`, and
//!   `c0 <= c1 <= preedit.len()` with BOTH endpoints on UTF-8 char boundaries;
//! * an over-cap preedit is truncated to a char boundary and surfaces exactly
//!   one `ImeCompositionTruncated` via `take_truncation_event` (fired iff the
//!   raw preedit exceeded the cap);
//! * composition TERMINATES — after any `on_commit` or `on_disabled`, and after
//!   an empty `on_preedit`, the machine is `Idle`;
//! * the returned `ImeTransition` is consistent with the state change (Commit
//!   carries the exact commit text; a `Composing→Idle` collapse reports
//!   `Disabled`; an idempotent re-feed reports `NoChange`).
//!
//! Run density honours `PROPTEST_CASES` (repo default 32; the hardening run
//! prefixes `PROPTEST_CASES=2048`).

#![forbid(unsafe_code)]

use openapp_platform::ime::MAX_IME_COMPOSITION_BYTES;
use openapp_platform::{ImeState, ImeStateMachine, ImeTransition, UiEvent};
use proptest::prelude::*;

/// Adversarial-Unicode fragments — the historical IME bug triggers.
const FRAGS: &[&str] = &[
    "",                         // empty (candidates-cleared / no-op commit)
    "a",                        // ASCII
    "\u{3042}",                 // あ CJK 3-byte
    "\u{65e5}\u{672c}\u{8a9e}", // 日本語 CJK
    "e\u{301}",                 // e + combining acute
    "a\u{030a}\u{0301}",        // stacked combining marks
    "\u{1f389}",                // 🎉 astral 4-byte
    "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}", // 👨‍👩‍👧‍👦 ZWJ family
    "\u{1f1ef}\u{1f1f5}",       // 🇯🇵 flag pair
    "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}", // 🏳️‍🌈 ZWJ + VS16
    "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627}", // مرحبا Arabic RTL
];

#[derive(Clone, Debug)]
enum SmOp {
    Preedit {
        frag: usize,
        cursor: Option<(usize, usize)>,
    },
    Commit {
        frag: usize,
    },
    Disabled,
}

fn frag_idx() -> impl Strategy<Value = usize> {
    0..FRAGS.len()
}

fn cursor_strategy() -> impl Strategy<Value = Option<(usize, usize)>> {
    prop_oneof![
        1 => Just(None),
        // Raw byte offsets in 0..30 — mid-codepoint, on-boundary, over-range.
        4 => (0usize..30, 0usize..30).prop_map(|(a, b)| Some((a, b))),
    ]
}

fn op_strategy() -> impl Strategy<Value = SmOp> {
    prop_oneof![
        5 => (frag_idx(), cursor_strategy()).prop_map(|(frag, cursor)| SmOp::Preedit { frag, cursor }),
        3 => frag_idx().prop_map(|frag| SmOp::Commit { frag }),
        2 => Just(SmOp::Disabled),
    ]
}

/// Assert the state-machine state is well-formed. Returns `Err` on violation.
fn assert_state_valid(sm: &ImeStateMachine, ctx: &str) -> Result<(), TestCaseError> {
    match sm.state() {
        ImeState::Idle => Ok(()),
        ImeState::Composing {
            preedit_text,
            cursor_range: (c0, c1),
        } => {
            prop_assert!(
                !preedit_text.is_empty(),
                "{}: Composing with empty preedit",
                ctx
            );
            prop_assert!(
                preedit_text.len() <= MAX_IME_COMPOSITION_BYTES,
                "{}: Composing preedit exceeds the cap",
                ctx
            );
            prop_assert!(
                c0 <= c1 && *c1 <= preedit_text.len(),
                "{}: cursor ({},{}) out of order/range for {:?}",
                ctx,
                c0,
                c1,
                preedit_text
            );
            prop_assert!(
                preedit_text.is_char_boundary(*c0) && preedit_text.is_char_boundary(*c1),
                "{}: cursor ({},{}) not on char boundaries in {:?}",
                ctx,
                c0,
                c1,
                preedit_text
            );
            Ok(())
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::default())]

    /// **`ime_state_machine_invariants`** — the state-machine invariants hold
    /// after EVERY op for random `on_preedit`/`on_commit`/`on_disabled`
    /// sequences over the adversarial corpus.
    #[test]
    fn ime_state_machine_invariants(ops in prop::collection::vec(op_strategy(), 1..=16)) {
        let mut sm = ImeStateMachine::new();
        assert_state_valid(&sm, "init")?;

        for (i, op) in ops.iter().enumerate() {
            match op {
                SmOp::Preedit { frag, cursor } => {
                    let text = FRAGS[*frag];
                    let was_composing = matches!(sm.state(), ImeState::Composing { .. });
                    let t = sm.on_preedit(text, *cursor);
                    assert_state_valid(&sm, &format!("step {i} Preedit"))?;
                    // No corpus fragment is over-cap, so no truncation ever.
                    prop_assert!(
                        sm.take_truncation_event().is_none(),
                        "step {}: in-cap preedit must not surface a truncation event",
                        i
                    );
                    if text.is_empty() {
                        // Empty preedit → Idle; Disabled iff we were composing.
                        prop_assert_eq!(sm.state(), &ImeState::Idle, "step {}: empty preedit → Idle", i);
                        let expect = if was_composing { ImeTransition::Disabled } else { ImeTransition::NoChange };
                        prop_assert_eq!(t, expect, "step {}: empty-preedit transition", i);
                    } else {
                        prop_assert!(
                            matches!(sm.state(), ImeState::Composing { .. }),
                            "step {}: non-empty preedit → Composing",
                            i
                        );
                        prop_assert!(
                            matches!(t, ImeTransition::PreeditChanged | ImeTransition::NoChange),
                            "step {}: non-empty preedit transition must be PreeditChanged/NoChange, got {:?}",
                            i, t
                        );
                    }
                }
                SmOp::Commit { frag } => {
                    let text = FRAGS[*frag];
                    let t = sm.on_commit(text);
                    // Commit ALWAYS terminates composition.
                    prop_assert_eq!(sm.state(), &ImeState::Idle, "step {}: commit → Idle", i);
                    if text.is_empty() {
                        prop_assert_eq!(t, ImeTransition::NoChange, "step {}: empty commit → NoChange", i);
                    } else {
                        match t {
                            ImeTransition::Commit { text: got } => {
                                prop_assert_eq!(&got, text, "step {}: commit carries the exact text", i);
                            }
                            other => {
                                return Err(TestCaseError::fail(format!("step {i}: non-empty commit → {other:?}")));
                            }
                        }
                    }
                }
                SmOp::Disabled => {
                    let was_composing = matches!(sm.state(), ImeState::Composing { .. });
                    let t = sm.on_disabled();
                    prop_assert_eq!(sm.state(), &ImeState::Idle, "step {}: disabled → Idle", i);
                    let expect = if was_composing { ImeTransition::Disabled } else { ImeTransition::NoChange };
                    prop_assert_eq!(t, expect, "step {}: disabled transition", i);
                }
            }
        }
    }

    /// **Over-cap truncation invariant.** An over-cap preedit (multibyte, cap
    /// mid-codepoint) is truncated to a char boundary `<= MAX`, surfaces exactly
    /// one `ImeCompositionTruncated` reporting `(original_len, truncated_len)`,
    /// and leaves a valid `Composing` state with the cursor snapped in-bounds.
    #[test]
    fn over_cap_preedit_truncates_to_boundary_and_surfaces_event(
        extra in 0usize..96,
        a in 0usize..(MAX_IME_COMPOSITION_BYTES + 8),
        b in 0usize..(MAX_IME_COMPOSITION_BYTES + 8),
    ) {
        // 'あ' 3 bytes; cap is not a multiple of 3 → mid-codepoint boundary.
        let text = "\u{3042}".repeat(MAX_IME_COMPOSITION_BYTES / 3 + 4 + extra);
        prop_assume!(text.len() > MAX_IME_COMPOSITION_BYTES);

        let mut sm = ImeStateMachine::new();
        let t = sm.on_preedit(&text, Some((a, b)));
        prop_assert_eq!(t, ImeTransition::PreeditChanged);

        // Exactly one truncation event, reporting the original + capped lengths.
        match sm.take_truncation_event() {
            Some(UiEvent::ImeCompositionTruncated { original_len, truncated_len }) => {
                prop_assert_eq!(original_len, text.len(), "reports the original length");
                prop_assert!(truncated_len <= MAX_IME_COMPOSITION_BYTES, "capped");
                prop_assert!(text.is_char_boundary(truncated_len), "cap on a char boundary");
            }
            other => {
                return Err(TestCaseError::fail(format!("expected truncation event, got {other:?}")));
            }
        }
        // Draining again yields nothing (single-shot).
        prop_assert!(sm.take_truncation_event().is_none(), "truncation event drains once");

        // Stored state: capped preedit, cursor snapped in-bounds on boundaries.
        assert_state_valid(&sm, "over-cap")?;
        match sm.state() {
            ImeState::Composing { preedit_text, .. } => {
                prop_assert!(preedit_text.len() <= MAX_IME_COMPOSITION_BYTES, "stored preedit capped");
            }
            other => {
                return Err(TestCaseError::fail(format!("expected Composing, got {other:?}")));
            }
        }
    }
}
