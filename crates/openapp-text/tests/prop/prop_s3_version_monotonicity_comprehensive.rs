//! §3.5 TextModel — `version()` monotonicity + read/write discrimination.
//!
//! STAGE-2 robustness/breadth coverage. The `version()` counter contract
//! (ARCH §9.1, model.rs:264-274):
//!
//! - MUST bump on EVERY mutation: `replace` (incl. byte-identical
//!   content), `set_composition`, `commit_composition` (when a
//!   composition is active).
//! - MUST NOT bump on ANY read: `len`, `text_slice`, `composition_range`,
//!   `prev_boundary`, `next_boundary`, `caret_pos_to_byte`,
//!   `byte_to_caret_pos`, `is_empty`.
//! - `commit_composition` with NO active composition is a no-op (no bump).
//! - The counter is monotonically NON-DECREASING across any sequence of
//!   operations.
//!
//! Tested against BOTH `GapBuffer` and `EditHistory<GapBuffer>`.
//!
//! The plain model owns its counter: every EFFECTIVE mutation in the
//! random sequence pins a strict bump.

use openapp_text::{BytePos, EditHistory, TextModel};
use proptest::prelude::*;

fn snap_range(text: &str, start: usize, span: usize) -> (usize, usize) {
    let len = text.len();
    let mut start_b = start.min(len);
    while start_b < len && !text.is_char_boundary(start_b) {
        start_b += 1;
    }
    let mut end_b = start_b.saturating_add(span).min(len);
    if end_b < start_b {
        end_b = start_b;
    }
    while end_b < len && !text.is_char_boundary(end_b) {
        end_b += 1;
    }
    (start_b, end_b)
}

/// Clamp `pos` to a char boundary at or before `min(pos, len)`. The
/// boundary walkers (`prev_boundary`/`next_boundary`) require
/// char-boundary-aligned input per the de-facto caller contract
/// (caret.rs:2026-2027).
fn snap_char_boundary(text: &str, pos: usize) -> usize {
    let mut p = pos.min(text.len());
    while p > 0 && !text.is_char_boundary(p) {
        p -= 1;
    }
    p
}

fn unicode_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[\\u0020-\\u007E]{0,50}".prop_map(String::from),
        prop::collection::vec(
            prop_oneof![
                Just("\u{4F60}\u{597D}".to_string()),
                Just("e\u{0301}".to_string()),
                Just("\u{00E9}".to_string()),
                "[a-z]{1,4}".prop_map(String::from),
            ],
            0..6,
        )
        .prop_map(|chunks| chunks.concat()),
    ]
}

/// An abstract operation applied in a random sequence.
#[derive(Debug, Clone)]
enum Op {
    Replace {
        start: usize,
        span: usize,
        with: String,
    },
    SetComposition {
        at: usize,
        text: String,
    },
    Commit,
    // Reads — must NOT bump.
    ReadLen,
    ReadSlice {
        start: usize,
        span: usize,
    },
    ReadCompositionRange,
    ReadPrevBoundary {
        pos: usize,
    },
    ReadNextBoundary {
        pos: usize,
    },
    ReadCaretToByte {
        pos: usize,
    },
    ReadByteToCaret {
        pos: usize,
    },
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0usize..60, 0usize..30, "[a-z]{0,4}").prop_map(|(start, span, with)| Op::Replace {
            start,
            span,
            with
        }),
        (0usize..60, "[a-z\u{4F60}]{0,4}").prop_map(|(at, text)| Op::SetComposition { at, text }),
        Just(Op::Commit),
        Just(Op::ReadLen),
        (0usize..60, 0usize..30).prop_map(|(start, span)| Op::ReadSlice { start, span }),
        Just(Op::ReadCompositionRange),
        (0usize..60).prop_map(|pos| Op::ReadPrevBoundary { pos }),
        (0usize..60).prop_map(|pos| Op::ReadNextBoundary { pos }),
        (0usize..60).prop_map(|pos| Op::ReadCaretToByte { pos }),
        (0usize..60).prop_map(|pos| Op::ReadByteToCaret { pos }),
    ]
}

/// Returns true if the op is a mutation (eligible to bump version).
/// For `Commit`, the bump only happens if a composition is currently
/// active — the caller checks that separately.
fn is_mutation(op: &Op) -> bool {
    matches!(
        op,
        Op::Replace { .. } | Op::SetComposition { .. } | Op::Commit
    )
}

fn run_op<M: TextModel>(model: &mut M, op: &Op) {
    match op {
        Op::Replace { start, span, with } => {
            let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
            let (s, e) = snap_range(&cur, *start, *span);
            let _ = model.replace(BytePos(s)..BytePos(e), with);
        }
        Op::SetComposition { at, text } => {
            // Clamp `at` to an aligned in-bounds position; the impl
            // re-snaps internally but we keep the first-call range sane.
            let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
            let len = cur.len();
            let mut a = (*at).min(len);
            while a < len && !cur.is_char_boundary(a) {
                a += 1;
            }
            model.set_composition(a..a, text);
        }
        Op::Commit => model.commit_composition(),
        Op::ReadLen => {
            let _ = model.len();
        }
        Op::ReadSlice { start, span } => {
            let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
            let (s, e) = snap_range(&cur, *start, *span);
            let _ = model.text_slice(BytePos(s)..BytePos(e));
        }
        Op::ReadCompositionRange => {
            let _ = model.composition_range();
        }
        Op::ReadPrevBoundary { pos } => {
            // `prev_boundary` is undefined for mid-codepoint offsets
            // (caret.rs:2026-2027) — snap to a char boundary first,
            // matching the real caller contract.
            let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
            let p = snap_char_boundary(&cur, *pos);
            let _ = model.prev_boundary(BytePos(p));
        }
        Op::ReadNextBoundary { pos } => {
            let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
            let p = snap_char_boundary(&cur, *pos);
            let _ = model.next_boundary(BytePos(p));
        }
        Op::ReadCaretToByte { pos } => {
            let _ = model.caret_pos_to_byte(openapp_text::CaretPos(*pos));
        }
        Op::ReadByteToCaret { pos } => {
            let _ = model.byte_to_caret_pos(BytePos(*pos));
        }
    }
}

fn version_monotone_and_discriminating<M, F>(
    seed: String,
    ops: Vec<Op>,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let mut model = wrap(seed);
    let mut last = model.version();
    for op in &ops {
        // Snapshot whether a composition is active BEFORE the op (relevant
        // for the Commit no-op-when-inactive rule).
        let comp_active_before = model.composition_range().is_some();
        run_op(&mut model, op);
        let now = model.version();
        // (1) Monotone non-decreasing — ALWAYS.
        prop_assert!(
            now >= last,
            "version regressed: {} -> {} after {:?}",
            last,
            now,
            op
        );
        // (2) Reads must NOT bump.
        if !is_mutation(op) {
            prop_assert_eq!(
                now,
                last,
                "read op {:?} bumped version {}->{}",
                op,
                last,
                now
            );
        }
        // (3) commit_composition with no active composition is a no-op.
        if matches!(op, Op::Commit) && !comp_active_before {
            prop_assert_eq!(
                now,
                last,
                "commit_composition with no active composition must not bump"
            );
        }
        // (4) Every effective mutation bumps: the snapped replace is always
        // accepted, set_composition always splices, and commit clears an
        // active composition.
        let effective = matches!(op, Op::Replace { .. } | Op::SetComposition { .. })
            || (matches!(op, Op::Commit) && comp_active_before);
        if effective {
            prop_assert!(
                now > last,
                "effective mutation {:?} did not bump version {}",
                op,
                last
            );
        }
        last = now;
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_version_monotone_and_discriminating_string(
        seed in unicode_strategy(),
        ops in prop::collection::vec(op_strategy(), 0..40),
    ) {
        version_monotone_and_discriminating(seed, ops, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_version_monotone_and_discriminating_edithistory(
        seed in unicode_strategy(),
        ops in prop::collection::vec(op_strategy(), 0..40),
    ) {
        version_monotone_and_discriminating(seed, ops, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Focused properties: every individual mutation bumps exactly.
// =====================================================================

proptest! {
    /// `replace` ALWAYS bumps on success — including a byte-identical
    /// replacement (the distinguishing property vs a hash-of-content
    /// design; gap_buffer.rs `replace` bumps unconditionally + the existing
    /// unit test `version_bumps_on_same_content_replace`).
    #[test]
    fn prop_replace_always_bumps_string(
        seed in unicode_strategy(),
        sp in (0usize..50, 0usize..25),
        with in "[a-z]{0,8}",
    ) {
        let (s, e) = snap_range(&seed, sp.0, sp.1);
        let mut model = openapp_text::GapBuffer::from(seed);
        let v0 = <openapp_text::GapBuffer as TextModel>::version(&model);
        let r = <openapp_text::GapBuffer as TextModel>::replace(&mut model, BytePos(s)..BytePos(e), &with);
        prop_assume!(r.is_ok());
        prop_assert!(
            <openapp_text::GapBuffer as TextModel>::version(&model) > v0,
            "successful replace must bump version"
        );
    }

    /// `set_composition` ALWAYS bumps.
    #[test]
    fn prop_set_composition_always_bumps_edithistory(
        seed in unicode_strategy(),
        at in 0usize..50,
        text in "[a-z]{0,6}",
    ) {
        let mut model = EditHistory::new(openapp_text::GapBuffer::from(seed.clone()));
        let len = seed.len();
        let mut a = at.min(len);
        while a < len && !seed.is_char_boundary(a) {
            a += 1;
        }
        let v0 = model.version();
        model.set_composition(a..a, &text);
        prop_assert!(model.version() > v0, "set_composition must bump version");
    }
}

// =====================================================================
// Unit: rejected replace must NOT bump (no mutation occurred).
// =====================================================================

#[test]
fn rejected_replace_does_not_bump_string() {
    let mut s = openapp_text::GapBuffer::from("abc");
    let v0 = <openapp_text::GapBuffer as TextModel>::version(&s);
    // end > len → rejected.
    let _ = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(99), "x");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::version(&s),
        v0,
        "a rejected replace performed no mutation, so version must not bump"
    );
}

#[test]
fn rejected_replace_does_not_bump_edithistory() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    let v0 = m.version();
    let _ = m.replace(BytePos(2)..BytePos(1), "x"); // inverted → rejected
    assert_eq!(m.version(), v0);
}

#[test]
fn commit_without_active_composition_does_not_bump() {
    let mut s = openapp_text::GapBuffer::from("hello");
    let v0 = <openapp_text::GapBuffer as TextModel>::version(&s);
    <openapp_text::GapBuffer as TextModel>::commit_composition(&mut s);
    assert_eq!(<openapp_text::GapBuffer as TextModel>::version(&s), v0);
}
