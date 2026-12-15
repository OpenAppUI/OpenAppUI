//! Card D-edithistory-composition-transaction-parity — RED-first witnesses.
//!
//! Defect: `EditHistory::commit_composition` pushed the committed-composition
//! `Edit` DIRECTLY onto `self.undo_stack`, bypassing `push_edit` (the ONLY
//! path that respects an open explicit transaction, `open_txn`). When a
//! composition commits BETWEEN `begin_transaction` and `commit_transaction`
//! alongside other edits, the composition-commit edit is extracted into its
//! OWN undo-stack transaction instead of collapsing into the open one. The
//! remaining transaction's edits then carry byte ranges that assume the
//! composition insertion is part of the same reverse-replay — so undo-to-
//! exhaustion never restores the seed (one undo hits a mid-codepoint range
//! whose `replace` Err is silently swallowed) and the transaction fails to
//! collapse (undo_depth = 2 instead of 1).
//!
//! `StyledString` collapses the identical op stream correctly (its snapshot
//! transaction model truncates back to the pre-transaction floor regardless
//! of how many intermediate snapshots — including composition commits — were
//! recorded). These witnesses pin EditHistory to that behavior.
//!
//! Observables asserted (band-aid-immune — never source strings):
//!   - model CONTENT via `text_slice`/`full_text`,
//!   - the collapsed undo depth via `EditHistory::undo_depth()`,
//!   - the undo TRAJECTORY (Some/None step count) of both models in lockstep.

use openapp_text::{BytePos, EditHistory, RichStyle, StyledString, TextModel, UndoableTextModel};
use proptest::prelude::*;

// ─────────────────────────────────────────────────────────────────────────
// Small helpers
// ─────────────────────────────────────────────────────────────────────────

fn full<M: TextModel>(m: &M) -> String {
    m.text_slice(BytePos(0)..m.len()).into_owned()
}

/// Snap `[at, at+span)` to char boundaries against `text`, returning a valid
/// `(start, end)` with `start <= end <= text.len()`.
fn snap(text: &str, at: usize, span: usize) -> (usize, usize) {
    let len = text.len();
    let mut s = at.min(len);
    while s < len && !text.is_char_boundary(s) {
        s += 1;
    }
    let mut e = (s + span).min(len);
    while e < len && !text.is_char_boundary(e) {
        e += 1;
    }
    (s, e)
}

// ─────────────────────────────────────────────────────────────────────────
// EXACT hunt repro — EditHistory only.
// begin; replace(0..3,"AB"); set_composition(2..2,"你"); commit_composition;
// replace(0..2,"好好"); commit; undo-to-exhaustion → seed "你好", depth == 1.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn transaction_composition_undo_recovers_seed_exact_repro() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("你好"));

    h.begin_transaction();
    h.replace(BytePos(0)..BytePos(3), "AB").unwrap(); // "你好" → "AB好"
    h.set_composition(2..2, "你"); // "AB好" → "AB你好"
    h.commit_composition();
    h.replace(BytePos(0)..BytePos(2), "好好").unwrap(); // "AB你好" → "好好你好"
    h.commit_transaction();

    assert_eq!(full(&h), "好好你好", "forward content sanity");
    // The whole bracketed action is ONE user transaction: it must collapse to
    // a single undoable step. (RED at HEAD: the composition-commit escaped
    // into its own undo-stack entry → depth == 2.)
    assert_eq!(
        h.undo_depth(),
        1,
        "composition committed inside the transaction must collapse into it"
    );

    // Undo to exhaustion → back to the seed.
    let mut steps = 0;
    while h.undo().is_some() {
        steps += 1;
        assert!(steps <= 8, "undo did not terminate");
    }
    assert_eq!(
        full(&h),
        "你好",
        "undo-to-exhaustion must restore the seed content"
    );
    assert_eq!(
        steps, 1,
        "one collapsed transaction → exactly one undo step"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// DIFFERENTIAL exact repro — EditHistory<openapp_text::GapBuffer> vs StyledString identical
// undo trajectory + identical content on the exact hunt op stream.
// ─────────────────────────────────────────────────────────────────────────

fn drive_exact_repro<M: TextModel + UndoableTextModel>(m: &mut M) {
    m.begin_transaction();
    m.replace(BytePos(0)..BytePos(3), "AB").unwrap();
    m.set_composition(2..2, "你");
    m.commit_composition();
    m.replace(BytePos(0)..BytePos(2), "好好").unwrap();
    m.commit_transaction();
}

#[test]
fn differential_exact_repro_identical_undo_trajectory() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("你好"));
    let mut s = StyledString::with_text("你好", RichStyle::plain());

    // Drive both through the identical op stream.
    drive_exact_repro(&mut h);
    drive_exact_repro(&mut s);

    assert_eq!(full(&h), full(&s), "forward content must match");
    assert_eq!(full(&h), "好好你好");

    // Undo both in lockstep — identical trajectory + identical content.
    let mut steps = 0;
    loop {
        let a = h.undo();
        let b = s.undo();
        assert_eq!(
            a.is_some(),
            b.is_some(),
            "undo trajectory length must match (step {steps})"
        );
        if a.is_none() {
            break;
        }
        steps += 1;
        assert_eq!(
            full(&h),
            full(&s),
            "content must match at undo step {steps}"
        );
        assert!(steps <= 8, "undo did not terminate");
    }
    assert_eq!(steps, 1, "both collapse to exactly one undo step");
    assert_eq!(full(&h), "你好", "EditHistory back to seed");
    assert_eq!(full(&s), "你好", "StyledString back to seed");
}

// ─────────────────────────────────────────────────────────────────────────
// Pinned shrink-candidates (adversarial Unicode variants of the repro).
// ─────────────────────────────────────────────────────────────────────────

/// Astral emoji (surrogate-pair) committed inside a transaction.
#[test]
fn astral_emoji_composition_in_transaction_recovers_seed() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("ab"));
    h.begin_transaction();
    h.replace(BytePos(0)..BytePos(1), "XY").unwrap(); // "ab" → "XYb"
    h.set_composition(2..2, "\u{1F600}"); // insert 😀 (4 bytes) → "XY😀b"
    h.commit_composition();
    h.replace(BytePos(0)..BytePos(2), "Z").unwrap(); // "XY😀b" → "Z😀b"
    h.commit_transaction();
    assert_eq!(h.undo_depth(), 1);
    while h.undo().is_some() {}
    assert_eq!(full(&h), "ab", "astral-emoji session must undo to the seed");
}

/// ZWJ family grapheme committed inside a transaction.
#[test]
fn zwj_family_composition_in_transaction_recovers_seed() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"; // 👨‍👩‍👧
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("你好"));
    h.begin_transaction();
    h.replace(BytePos(0)..BytePos(3), "A").unwrap(); // "你好" → "A好"
    h.set_composition(1..1, family);
    h.commit_composition();
    h.replace(BytePos(0)..BytePos(1), "BB").unwrap();
    h.commit_transaction();
    assert_eq!(h.undo_depth(), 1);
    while h.undo().is_some() {}
    assert_eq!(full(&h), "你好", "ZWJ-family session must undo to the seed");
}

/// Two composition sessions inside ONE transaction, straddling a replace.
#[test]
fn two_compositions_in_one_transaction_recover_seed() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("café")); // é = 2 bytes
    h.begin_transaction();
    h.set_composition(0..0, "你"); // "你café"
    h.commit_composition();
    h.replace(BytePos(3)..BytePos(3), "好").unwrap(); // insert after 你 (3 bytes)
    h.set_composition(0..0, "AB"); // second session
    h.commit_composition();
    h.commit_transaction();
    assert_eq!(h.undo_depth(), 1, "whole transaction collapses to one step");
    while h.undo().is_some() {}
    assert_eq!(
        full(&h),
        "café",
        "multi-session transaction restores the seed"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Property harness — action model + shadow-driven lockstep driver.
// ─────────────────────────────────────────────────────────────────────────

/// One high-level, well-bracketed action. `Txn` nests (bounded depth); a
/// `Compose` is an atomic composition session (>=1 `set_composition`, then a
/// `commit_composition`).
#[derive(Clone, Debug)]
enum Action {
    Replace {
        at: usize,
        span: usize,
        with: String,
    },
    Compose {
        at: usize,
        span: usize,
        segments: Vec<String>,
    },
    Txn(Vec<Action>),
}

/// Adversarial Unicode atoms: ascii, CJK, precomposed + combining, astral
/// emoji, ZWJ family, Hebrew RTL.
fn uni_atom() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z ]".prop_map(String::from),
        Just("\u{4F60}".to_string()),  // 你 (CJK)
        Just("\u{00E9}".to_string()),  // é precomposed
        Just("e\u{0301}".to_string()), // e + combining acute
        Just("\u{1F600}".to_string()), // 😀 astral
        Just("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}".to_string()), // 👨‍👩‍👧 ZWJ
        Just("\u{05D0}\u{05D1}".to_string()), // אב Hebrew RTL
    ]
}

fn uni_text(max: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(uni_atom(), 0..max).prop_map(|v| v.concat())
}

fn action_strategy() -> impl Strategy<Value = Action> {
    let leaf = prop_oneof![
        (0usize..24, 0usize..12, uni_text(3)).prop_map(|(at, span, with)| Action::Replace {
            at,
            span,
            with,
        }),
        (
            0usize..24,
            0usize..8,
            prop::collection::vec(uni_atom(), 1..4)
        )
            .prop_map(|(at, span, segments)| Action::Compose { at, span, segments }),
    ];
    // Recurse: transactions may wrap 0..4 sub-actions, bounded depth 3.
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop::collection::vec(inner, 0..4).prop_map(Action::Txn)
    })
}

/// Mirrors document text so concrete byte ranges are computed once and
/// replayed identically on every driven model. Replaces run only OUTSIDE a
/// composition session (`Compose` is atomic), so no composition marker needs
/// tracking here.
struct Shadow {
    text: String,
}

fn apply_action<M: TextModel + UndoableTextModel>(m: &mut M, shadow: &mut Shadow, a: &Action) {
    match a {
        Action::Replace { at, span, with } => {
            let (s, e) = snap(&shadow.text, *at, *span);
            if s == e && with.is_empty() {
                return; // skip no-op edits (kept identical across models)
            }
            m.replace(BytePos(s)..BytePos(e), with).unwrap();
            shadow.text.replace_range(s..e, with);
        }
        Action::Compose { at, span, segments } => {
            let (s, e) = snap(&shadow.text, *at, *span);
            // First set_composition uses the caller range.
            let seg0 = &segments[0];
            m.set_composition(s..e, seg0);
            shadow.text.replace_range(s..e, seg0);
            let mut marked = s..(s + seg0.len());
            // Subsequent set_composition calls replace the MARKED range.
            for seg in &segments[1..] {
                m.set_composition(marked.clone(), seg);
                shadow.text.replace_range(marked.clone(), seg);
                marked = marked.start..(marked.start + seg.len());
            }
            m.commit_composition();
        }
        Action::Txn(children) => {
            m.begin_transaction();
            for c in children {
                apply_action(m, shadow, c);
            }
            m.commit_transaction();
        }
    }
}

// ── transaction_composition_undo_recovers_seed — EditHistory-only.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn transaction_composition_undo_recovers_seed(
        seed in uni_text(6),
        actions in prop::collection::vec(action_strategy(), 0..8),
    ) {
        let mut h = EditHistory::new(openapp_text::GapBuffer::from(seed.clone()));
        let mut shadow = Shadow { text: seed.clone() };
        for a in &actions {
            apply_action(&mut h, &mut shadow, a);
        }
        // Forward content mirrors the shadow exactly.
        prop_assert_eq!(full(&h), shadow.text.clone(), "forward content lockstep");

        // Undo to exhaustion → back to the seed content, unconditionally.
        let mut steps = 0usize;
        while h.undo().is_some() {
            steps += 1;
            prop_assert!(steps <= 4096, "undo did not terminate");
        }
        prop_assert_eq!(
            full(&h),
            seed.clone(),
            "any bracketed txn/composition interleaving must undo to the seed"
        );
    }
}

// ── edithistory_vs_styledstring_undo_parity — differential lockstep.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn edithistory_vs_styledstring_undo_parity(
        seed in uni_text(6),
        actions in prop::collection::vec(action_strategy(), 0..8),
    ) {
        let mut h = EditHistory::new(openapp_text::GapBuffer::from(seed.clone()));
        let mut ss = StyledString::with_text(seed.clone(), RichStyle::plain());

        // Two independent shadows drive each model through the identical
        // concrete op stream.
        let mut sh_h = Shadow { text: seed.clone() };
        let mut sh_s = Shadow { text: seed.clone() };
        for a in &actions {
            apply_action(&mut h, &mut sh_h, a);
            apply_action(&mut ss, &mut sh_s, a);
        }
        prop_assert_eq!(full(&h), full(&ss), "forward content must match");

        // Undo both in lockstep: identical trajectory + identical content.
        let mut steps = 0usize;
        loop {
            let a = h.undo();
            let b = ss.undo();
            prop_assert_eq!(
                a.is_some(),
                b.is_some(),
                "undo trajectory must match at step {}", steps
            );
            if a.is_none() {
                break;
            }
            steps += 1;
            prop_assert_eq!(
                full(&h),
                full(&ss),
                "content must match at undo step {}", steps
            );
            prop_assert!(steps <= 4096, "undo did not terminate");
        }
        // Both return to the seed after exhaustion.
        prop_assert_eq!(full(&h), seed.clone(), "EditHistory back to seed");
        prop_assert_eq!(full(&ss), seed.clone(), "StyledString back to seed");
    }
}
