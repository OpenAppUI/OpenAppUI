//! **Framedump-lockstep IME fuzz** — random IME event sequences drive the
//! dual-harness visual oracle (`ime_lockstep/harness.rs`) so the RENDERED
//! frame is asserted after every event, not just the model.
//!
//! The capstone model fuzz (`openapp-widget/tests/
//! fuzz_ime_e2e_pipeline_invariants.rs`) pins model bytes / caret / machine
//! state across random sequences; the campaign's headline P1 (invisible
//! preedit) proved that layer can be GREEN while the pixels are wrong. This
//! file closes that class combinatorially:
//!
//! * **while composing** (plaintext): the frame must DIFFER from the
//!   committed-only lockstep reference inside the field band — the preedit
//!   is visible ink;
//! * **after every terminal event** (commit / empty-preedit cancel /
//!   `ImeDisabled`): machine `Idle`, model == concatenated commits on both
//!   harnesses, and the WHOLE window pixel-identical to the reference — no
//!   stale preedit glyphs, no leaked underline fragment, no missed repaint,
//!   under ANY event ordering the generator finds;
//! * a final settle terminates every case so quiescence is always reached.
//!
//! The alphabet is IME-only ({preedit, commit, cancel, disabled} × the
//! adversarial-Unicode corpus): focus/keystroke interleavings are the
//! capstone's model-layer territory, and keeping commits the only model
//! mutation is what makes the committed-only reference an exact ground
//! truth for the frame.
//!
//! Run density: `PROPTEST_CASES=…` scales it (repo inner-loop default 32).
//!
//! ## AP#18 revert-replay
//!
//! Neuter `Widget::ime_preedit_notify` → composing frames stop diverging →
//! RED. Re-introduce the Card TD/EM class (stale composition ink after a
//! terminal event) → quiescent pixel-equality RED.
//!
//! ## DO NOT
//! Do NOT `#[ignore]`, shrink the corpus to ASCII, or replace framebuffer
//! asserts with paint-call proxies.

#![forbid(unsafe_code)]

use openapp_platform::UiEvent;
use proptest::prelude::*;

#[path = "../ime_lockstep/harness.rs"]
mod ime_lockstep;
use ime_lockstep::{assert_lockstep_oracle, on_main};

/// Adversarial corpus (the capstone's classes, trimmed to the visually
/// distinct ones — every entry renders real ink except the empty string).
const CORPUS: &[&str] = &[
    "a",
    "ab",
    "\u{3042}",                                                     // あ
    "\u{65e5}\u{672c}\u{8a9e}",                                     // 日本語
    "e\u{301}",                                                     // é (combining)
    "\u{1f389}",                                                    // 🎉 astral
    "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}", // ZWJ family
    "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627}",                     // مرحبا RTL
    "a\u{3042}\u{1f389}b",                                          // mixed
];

#[derive(Clone, Debug)]
enum Op {
    /// Non-empty preedit from the corpus with a raw (possibly hostile) cursor.
    Preedit {
        frag: usize,
        cursor: Option<(usize, usize)>,
    },
    /// Commit from the corpus.
    Commit { frag: usize },
    /// The empty-preedit cancel shape.
    Cancel,
    /// OS context teardown mid-anything.
    Disabled,
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let cursor = prop_oneof![
        1 => Just(None),
        3 => (0usize..30, 0usize..30).prop_map(|(a, b)| Some((a, b))),
    ];
    prop_oneof![
        5 => (0..CORPUS.len(), cursor).prop_map(|(frag, cursor)| Op::Preedit { frag, cursor }),
        3 => (0..CORPUS.len()).prop_map(|frag| Op::Commit { frag }),
        1 => Just(Op::Cancel),
        1 => Just(Op::Disabled),
    ]
}

fn to_event(op: &Op) -> UiEvent {
    match op {
        Op::Preedit { frag, cursor } => UiEvent::ImeComposition {
            preedit: CORPUS[*frag].to_string(),
            cursor: *cursor,
        },
        Op::Commit { frag } => UiEvent::ImeCommit {
            text: CORPUS[*frag].to_string(),
        },
        Op::Cancel => UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        },
        Op::Disabled => UiEvent::ImeDisabled,
    }
}

fn run_case(ops: Vec<Op>) -> Result<(), TestCaseError> {
    let events: Vec<UiEvent> = ops.iter().map(to_event).collect();
    on_main(move || assert_lockstep_oracle("fuzz", &events, false));
    Ok(())
}

proptest! {
    // Default config: `PROPTEST_CASES` scales trial density (inner loop 32).
    #[test]
    fn frames_track_the_composition_under_random_ime_sequences(
        ops in prop::collection::vec(op_strategy(), 1..=8)
    ) {
        run_case(ops)?;
    }
}

/// Pinned regression shapes (exact sequences, run every time regardless of
/// the fuzz seed): henkan-style preedit SWAP then commit; cancel after a wide
/// preedit; teardown mid-composition; commit with no preceding preedit.
#[test]
fn pinned_visual_shapes() {
    for (label, ops) in [
        (
            "henkan swap",
            vec![
                Op::Preedit {
                    frag: 2,
                    cursor: Some((3, 3)),
                },
                Op::Preedit {
                    frag: 3,
                    cursor: Some((9, 9)),
                },
                Op::Commit { frag: 3 },
            ],
        ),
        (
            "cancel wide preedit",
            vec![
                Op::Preedit {
                    frag: 6,
                    cursor: None,
                },
                Op::Cancel,
            ],
        ),
        (
            "teardown mid-composition",
            vec![
                Op::Preedit {
                    frag: 7,
                    cursor: Some((4, 4)),
                },
                Op::Disabled,
            ],
        ),
        ("bare commit", vec![Op::Commit { frag: 5 }]),
    ] {
        run_case(ops).unwrap_or_else(|e| panic!("{label}: {e:?}"));
    }
}
