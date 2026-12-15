//! §3.5 TextModel — IME composition range invariants (HIGH-FUZZ focus).
//!
//! STAGE-2 robustness/breadth coverage. A PRIOR fuzz pass on this crate
//! found a REAL composition-range panic (in the then-plain model's
//! `replace` / `set_composition`; `regression_set_composition_stale_range`). These properties push hard on
//! the composition state machine + boundary arithmetic to guard against
//! recurrence and adjacent classes.
//!
//! Invariants under arbitrary set/commit/replace interleavings:
//!
//! - `composition_range()` is ALWAYS `None` OR a valid
//!   `start..end` with `start <= end <= len` and BOTH endpoints on UTF-8
//!   char boundaries.
//! - No operation panics (the whole point — `replace` during an active
//!   composition must clamp the stale marker, never panic the next
//!   `set_composition`).
//! - The second `set_composition` REPLACES the previously-marked range
//!   (not the caller-supplied range), matching Skia/winit/NSTextInput.
//! - `commit_composition` clears the range to `None` and bumps version.
//! - The model stays valid UTF-8 throughout.
//!
//! Tested against BOTH `GapBuffer` and `EditHistory<GapBuffer>`.
//!
//! The plain model owns its marker: the cases run on the proptest
//! thread, and the replace-during-composition property pins the marker's
//! exact values (the first span, the untouched marker, the second-call
//! rule) instead of validity alone.

use openapp_text::{BytePos, EditHistory, TextModel};
use proptest::prelude::*;

fn unicode_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            "[a-z]".prop_map(String::from),
            Just("\u{00E9}".to_string()),  // 2-byte
            Just("\u{4F60}".to_string()),  // 3-byte CJK
            Just("\u{1F600}".to_string()), // 4-byte emoji
            Just("\u{0301}".to_string()),  // combining mark
        ],
        0..24,
    )
    .prop_map(|cs| cs.concat())
}

/// Composition text generator: includes 2-byte/3-byte chars so commit
/// vs preedit byte-length differs (the CJK 2-byte→3-byte panic class).
fn comp_text_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z]{0,5}".prop_map(String::from),
        Just("\u{4F60}\u{597D}".to_string()),
        Just("ni".to_string()),
        Just("\u{4F60}".to_string()),
        Just(String::new()),
    ]
}

/// Assert the composition-range invariant on a model + its current text.
fn assert_comp_invariant<M: TextModel>(model: &M) -> Result<(), TestCaseError> {
    let text = model.text_slice(BytePos(0)..model.len()).into_owned();
    if let Some(r) = model.composition_range() {
        prop_assert!(r.start <= r.end, "composition range inverted: {:?}", r);
        prop_assert!(
            r.end <= text.len(),
            "composition end {} > len {}",
            r.end,
            text.len()
        );
        prop_assert!(
            text.is_char_boundary(r.start),
            "composition start {} not on a char boundary in {:?}",
            r.start,
            text
        );
        prop_assert!(
            text.is_char_boundary(r.end),
            "composition end {} not on a char boundary in {:?}",
            r.end,
            text
        );
    }
    Ok(())
}

#[derive(Debug, Clone)]
enum Op {
    SetComposition {
        at: usize,
        text: String,
    },
    Commit,
    Replace {
        start: usize,
        span: usize,
        with: String,
    },
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0usize..40, comp_text_strategy()).prop_map(|(at, text)| Op::SetComposition { at, text }),
        Just(Op::Commit),
        (0usize..40, 0usize..20, comp_text_strategy())
            .prop_map(|(start, span, with)| Op::Replace { start, span, with }),
    ]
}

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

fn run_op<M: TextModel>(model: &mut M, op: &Op) {
    match op {
        Op::SetComposition { at, text } => {
            // First-call range must be aligned + in-bounds; the impl
            // re-snaps a carried-forward stale range internally.
            let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
            let len = cur.len();
            let mut a = (*at).min(len);
            while a < len && !cur.is_char_boundary(a) {
                a += 1;
            }
            model.set_composition(a..a, text);
        }
        Op::Commit => model.commit_composition(),
        Op::Replace { start, span, with } => {
            let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
            let (s, e) = snap_range(&cur, *start, *span);
            let _ = model.replace(BytePos(s)..BytePos(e), with);
        }
    }
}

/// The per-case body, generic over the impl.
fn composition_invariants_under_random_ops<M, F>(
    seed: String,
    ops: Vec<Op>,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let mut model = wrap(seed);
    assert_comp_invariant(&model)?;
    for op in &ops {
        run_op(&mut model, op);
        // After EVERY op, the invariant holds (no panic + valid range).
        assert_comp_invariant(&model)?;
        // Full-document slice must never panic (valid UTF-8 throughout).
        let _ = model.text_slice(BytePos(0)..model.len()).into_owned();
        // After a commit, the composition is always cleared.
        if matches!(op, Op::Commit) {
            prop_assert!(
                model.composition_range().is_none(),
                "commit_composition must clear the composition range"
            );
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn prop_composition_invariants_random_ops_gap_buffer(
        seed in unicode_strategy(),
        ops in prop::collection::vec(op_strategy(), 0..40),
    ) {
        composition_invariants_under_random_ops(seed, ops, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_composition_invariants_random_ops_edithistory(
        seed in unicode_strategy(),
        ops in prop::collection::vec(op_strategy(), 0..40),
    ) {
        composition_invariants_under_random_ops(
            seed, ops, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)),
        )?;
    }
}

// =====================================================================
// Property: replace during an ACTIVE composition keeps the marker valid
// (the prior fuzz-found panic class).
// =====================================================================

/// Per-case body, generic over the impl.
#[allow(clippy::too_many_arguments)]
fn replace_during_composition_keeps_marker_valid<M, F>(
    seed: String,
    comp_at: usize,
    comp_text: String,
    rep: (usize, usize),
    rep_with: String,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let mut model = wrap(seed);
    // Mark a composition first.
    let cur = model.text_slice(BytePos(0)..model.len()).into_owned();
    let len = cur.len();
    let mut a = comp_at.min(len);
    while a < len && !cur.is_char_boundary(a) {
        a += 1;
    }
    model.set_composition(a..a, &comp_text);
    assert_comp_invariant(&model)?;
    // The first call marks exactly the inserted text.
    prop_assert_eq!(model.composition_range(), Some(a..a + comp_text.len()));
    let marked = a..a + comp_text.len();

    // Now a (possibly shrinking/shifting) replace that mutates content
    // out from under the marked range.
    let cur2 = model.text_slice(BytePos(0)..model.len()).into_owned();
    let (s, e) = snap_range(&cur2, rep.0, rep.1);
    let _ = model.replace(BytePos(s)..BytePos(e), &rep_with);
    // The stored composition marker must still be valid (clamped, not
    // out-of-bounds, not mid-codepoint) and still set — a replace never
    // clears it.
    assert_comp_invariant(&model)?;
    let after = model.composition_range();
    prop_assert!(
        after.is_some(),
        "a replace must not clear the composition marker"
    );
    // A replace wholly after the marker leaves it exactly as it was.
    if s >= marked.end {
        prop_assert_eq!(after.clone(), Some(marked.clone()));
    }

    // A SUBSEQUENT set_composition must not panic (this is the exact
    // crash the prior fuzz pass found: replace_range on a stale,
    // mid-codepoint composition start) and replaces the PREVIOUSLY MARKED
    // range, not the caller's `0..0`.
    let previous = after.unwrap();
    model.set_composition(0..0, &comp_text);
    assert_comp_invariant(&model)?;
    prop_assert_eq!(
        model.composition_range(),
        Some(previous.start..previous.start + comp_text.len())
    );
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn prop_replace_during_composition_keeps_marker_valid_gap_buffer(
        seed in unicode_strategy(),
        comp_at in 0usize..40,
        comp_text in comp_text_strategy(),
        rep in (0usize..40, 0usize..20),
        rep_with in comp_text_strategy(),
    ) {
        replace_during_composition_keeps_marker_valid(
            seed, comp_at, comp_text, rep, rep_with, openapp_text::GapBuffer::from,
        )?;
    }

    #[test]
    fn prop_replace_during_composition_keeps_marker_valid_edithistory(
        seed in unicode_strategy(),
        comp_at in 0usize..40,
        comp_text in comp_text_strategy(),
        rep in (0usize..40, 0usize..20),
        rep_with in comp_text_strategy(),
    ) {
        replace_during_composition_keeps_marker_valid(
            seed, comp_at, comp_text, rep, rep_with, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)),
        )?;
    }
}

// =====================================================================
// Unit: second set_composition replaces the previously-marked range.
// =====================================================================

#[test]
fn second_set_composition_replaces_prior_range_string() {
    let mut s = openapp_text::GapBuffer::from("hello");
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 2..2, "ni");
    assert_eq!(s, "henillo");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(2..4)
    );
    // Second call passes 2..2 but REPLACES the prior 2..4 ("ni") with 你好.
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 2..2, "\u{4F60}\u{597D}");
    assert_eq!(s, "he\u{4F60}\u{597D}llo");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(2..(2 + "\u{4F60}\u{597D}".len()))
    );
}

#[test]
fn cjk_commit_after_replace_does_not_panic_edithistory() {
    // The P2.11 ship-gate class: preedit "ni" (2 bytes) replaced by 你
    // (3 bytes) then commit — must not panic on a stale marker.
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    m.set_composition(2..2, "ni"); // "henillo", marker 2..4
                                   // External replace simulating ime_replace (preedit -> commit text).
    let _ = m.replace(BytePos(2)..BytePos(4), "\u{4F60}"); // 你 is 3 bytes
                                                           // Marker is now stale; commit must skip the stale-marker push safely.
    m.commit_composition();
    assert_eq!(m.composition_range(), None);
    // Model still valid UTF-8.
    let _ = m.text_slice(BytePos(0)..m.len()).into_owned();
}

#[test]
fn set_composition_into_empty_model_string() {
    let mut s = openapp_text::GapBuffer::new();
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 0..0, "ab");
    assert_eq!(s, "ab");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(0..2)
    );
}

#[test]
fn set_composition_empty_text_marks_empty_range_string() {
    let mut s = openapp_text::GapBuffer::from("xy");
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 1..1, "");
    assert_eq!(s, "xy");
    // Empty composition text → empty range marked at insertion point.
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(1..1)
    );
}

#[test]
fn commit_then_set_starts_fresh_session_string() {
    let mut s = openapp_text::GapBuffer::from("hi");
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 1..1, "X");
    <openapp_text::GapBuffer as TextModel>::commit_composition(&mut s);
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        None
    );
    // A fresh set after commit uses the caller-supplied range (no prior
    // marker to carry forward).
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 0..0, "Y");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(0..1)
    );
}
