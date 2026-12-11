//! §3.5 TextModel — `replace` return-value + bounds-validation properties.
//!
//! STAGE-2 robustness/breadth coverage (NOT gap-pinning; RED gaps are
//! filed separately in PR #14 `arch_s3_*`). Every test here asserts a
//! property that holds UNIVERSALLY for the `replace` contract (ARCH §9.1):
//!
//! - On any aligned, in-bounds range, `replace` succeeds and returns
//!   `Ok(BytePos(range.start.0 + with.len()))` (the post-insert end).
//! - `replace` is TOTAL on snapped/aligned ranges (never `Err`).
//! - `replace` REJECTS every malformed range (`start > end`, `end > len`,
//!   or an endpoint mid-codepoint) with `Err(TextError::InvalidByteRange)`
//!   and leaves the model BYTE-FOR-BYTE unchanged.
//! - The returned span `[start, new_end)` delimits exactly `with`.
//! - The model stays valid UTF-8 after any successful replace.
//!
//! Run against BOTH `String` (reference impl) AND `EditHistory<openapp_text::GapBuffer>`
//! (the delegating undo wrapper), so a single property body validates
//! both `TextModel::replace` impls.

use openapp_text::{BytePos, EditHistory, TextError, TextModel};
use proptest::prelude::*;

// ---------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------

/// Snap a raw `(start, span)` pair to UTF-8 codepoint boundaries so the
/// resulting `start..end` is guaranteed valid for `replace`.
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

/// Boundary-edge-case unicode generator (ASCII, combining marks, emoji
/// ZWJ, regional-indicator pairs, CJK).
fn unicode_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[\\u0020-\\u007E]{0,60}".prop_map(String::from),
        prop::collection::vec(
            prop_oneof![
                Just("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}".to_string()),
                Just("e\u{0301}".to_string()),
                Just("\u{1F1FA}\u{1F1F8}".to_string()),
                Just("\u{4F60}\u{597D}".to_string()),
                Just("a\u{0301}b\u{0302}c".to_string()),
                Just("\u{00E9}".to_string()),
                "[a-z]{1,4}".prop_map(String::from),
            ],
            0..6,
        )
        .prop_map(|chunks| chunks.concat()),
    ]
}

// =====================================================================
// Property: replace on an aligned range returns start + with.len()
// =====================================================================

fn replace_returns_start_plus_with_len<M, F>(
    seed: String,
    sp: (usize, usize),
    with: String,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let (start_b, end_b) = snap_range(&seed, sp.0, sp.1);
    let mut model = wrap(seed);
    let res = model.replace(BytePos(start_b)..BytePos(end_b), &with);
    let new_end = res.expect("replace on a snapped/aligned range must succeed");
    prop_assert_eq!(
        new_end,
        BytePos(start_b + with.len()),
        "replace must return range.start + with.len()"
    );
    // The returned span [start, new_end) must equal the inserted text.
    prop_assert_eq!(
        model.text_slice(BytePos(start_b)..new_end).into_owned(),
        with,
        "returned span [start,new_end) must delimit exactly the inserted text"
    );
    // The model must remain valid UTF-8 (full-document slice does not panic).
    let _full = model.text_slice(BytePos(0)..model.len()).into_owned();
    Ok(())
}

proptest! {
    #[test]
    fn prop_replace_returns_start_plus_with_len_string(
        seed in unicode_strategy(),
        sp in (0usize..=120, 0usize..=60),
        with in "\\PC{0,40}",
    ) {
        replace_returns_start_plus_with_len(seed, sp, with, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_replace_returns_start_plus_with_len_edithistory(
        seed in unicode_strategy(),
        sp in (0usize..=120, 0usize..=60),
        with in "\\PC{0,40}",
    ) {
        replace_returns_start_plus_with_len(seed, sp, with, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Property: replace is TOTAL on every snapped/aligned range (never Err)
// =====================================================================

fn replace_total_on_aligned<M, F>(
    seed: String,
    sp: (usize, usize),
    with: String,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let (start_b, end_b) = snap_range(&seed, sp.0, sp.1);
    // Cross-check with the std oracle: snapping must produce a range std
    // accepts too (replace_range would panic on a non-boundary index).
    let mut oracle = seed.clone();
    oracle.replace_range(start_b..end_b, &with);

    let mut model = wrap(seed);
    let res = model.replace(BytePos(start_b)..BytePos(end_b), &with);
    prop_assert!(
        res.is_ok(),
        "replace must be total on aligned ranges; got {:?} for {}..{}",
        res,
        start_b,
        end_b
    );
    prop_assert_eq!(
        model.text_slice(BytePos(0)..model.len()).into_owned(),
        oracle,
        "post-replace content must match the std replace_range oracle"
    );
    Ok(())
}

proptest! {
    #[test]
    fn prop_replace_total_on_aligned_string(
        seed in unicode_strategy(),
        sp in (0usize..=120, 0usize..=60),
        with in "\\PC{0,40}",
    ) {
        replace_total_on_aligned(seed, sp, with, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_replace_total_on_aligned_edithistory(
        seed in unicode_strategy(),
        sp in (0usize..=120, 0usize..=60),
        with in "\\PC{0,40}",
    ) {
        replace_total_on_aligned(seed, sp, with, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Property: replace REJECTS malformed ranges + leaves model unchanged
// =====================================================================
//
// Three malformed families:
//   (a) start > end (inverted)
//   (b) end > len (out of bounds)
//   (c) endpoint mid-codepoint (non-boundary) — only producible when the
//       seed has a multi-byte char to split.

fn snapshot_full<M: TextModel>(m: &M) -> String {
    m.text_slice(BytePos(0)..m.len()).into_owned()
}

fn replace_rejects_inverted<M, F>(
    seed: String,
    a: usize,
    b: usize,
    with: String,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    // Build a guaranteed-inverted (start > end) aligned pair.
    let (lo, hi) = snap_range(&seed, a.min(b), b.saturating_sub(a.min(b)).max(1));
    // Skip degenerate cases where snapping collapsed lo==hi (can't invert).
    if lo >= hi {
        return Ok(());
    }
    let mut model = wrap(seed);
    let before = snapshot_full(&model);
    // Inverted: start=hi, end=lo (hi > lo), both aligned.
    let inverted = core::ops::Range {
        start: BytePos(hi),
        end: BytePos(lo),
    };
    let res = model.replace(inverted, &with);
    prop_assert_eq!(
        res,
        Err(TextError::InvalidByteRange),
        "inverted (start>end) range must be rejected"
    );
    prop_assert_eq!(
        snapshot_full(&model),
        before,
        "rejected replace must leave the model byte-for-byte unchanged"
    );
    Ok(())
}

fn replace_rejects_oob_end<M, F>(
    seed: String,
    overshoot: usize,
    with: String,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let len = seed.len();
    let mut model = wrap(seed);
    let before = snapshot_full(&model);
    // end = len + 1 + overshoot is always > len.
    let end = len + 1 + overshoot;
    let res = model.replace(BytePos(0)..BytePos(end), &with);
    prop_assert_eq!(
        res,
        Err(TextError::InvalidByteRange),
        "end > len must be rejected"
    );
    prop_assert_eq!(
        snapshot_full(&model),
        before,
        "rejected replace must leave the model byte-for-byte unchanged"
    );
    Ok(())
}

proptest! {
    #[test]
    fn prop_replace_rejects_inverted_string(
        seed in unicode_strategy(),
        a in 0usize..120, b in 0usize..120,
        with in "\\PC{0,20}",
    ) {
        replace_rejects_inverted(seed, a, b, with, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_replace_rejects_inverted_edithistory(
        seed in unicode_strategy(),
        a in 0usize..120, b in 0usize..120,
        with in "\\PC{0,20}",
    ) {
        replace_rejects_inverted(seed, a, b, with, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }

    #[test]
    fn prop_replace_rejects_oob_end_string(
        seed in unicode_strategy(),
        overshoot in 0usize..50,
        with in "\\PC{0,20}",
    ) {
        replace_rejects_oob_end(seed, overshoot, with, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_replace_rejects_oob_end_edithistory(
        seed in unicode_strategy(),
        overshoot in 0usize..50,
        with in "\\PC{0,20}",
    ) {
        replace_rejects_oob_end(seed, overshoot, with, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Property: replace REJECTS mid-codepoint endpoints (the plain model —
// the alignment guard in gap_buffer.rs `replace`).
// =====================================================================
//
// We construct content with a known multi-byte char and target a byte
// strictly inside it. `EditHistory::replace` does NOT itself re-validate
// codepoint alignment (it forwards to inner.replace after a bounds check;
// edit_history.rs:372), so the alignment rejection is the inner String
// impl's responsibility — assert it on `String` directly.

proptest! {
    #[test]
    fn prop_replace_rejects_midcodepoint_string(
        // Prefix of ASCII so the multibyte char lands at a known offset.
        prefix in "[a-z]{0,10}",
        suffix in "[a-z]{0,10}",
        with in "\\PC{0,10}",
    ) {
        // "é" (U+00E9) is two UTF-8 bytes; insert it between prefix/suffix.
        let seed = format!("{prefix}\u{00E9}{suffix}");
        let mid = prefix.len() + 1; // byte 1 of the 2-byte 'é' — non-boundary.
        prop_assert!(!seed.is_char_boundary(mid), "test setup: mid must be non-boundary");
        let mut s = openapp_text::GapBuffer::from(seed.clone());
        // end at the mid-codepoint byte: must be rejected.
        let res = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(mid), &with);
        prop_assert_eq!(res, Err(TextError::InvalidByteRange));
        prop_assert_eq!(&s, &seed, "rejected replace leaves model unchanged");
        // start at the mid-codepoint byte: must also be rejected.
        let res2 = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(mid)..BytePos(seed.len()), &with);
        prop_assert_eq!(res2, Err(TextError::InvalidByteRange));
        prop_assert_eq!(&s, &seed, "rejected replace leaves model unchanged");
    }
}

// =====================================================================
// Unit edge cases — empty model, full-range, insert-at-end.
// =====================================================================

#[test]
fn replace_into_empty_model_string() {
    let mut s = openapp_text::GapBuffer::new();
    let end =
        <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(0), "hello")
            .unwrap();
    assert_eq!(end, BytePos(5));
    assert_eq!(s, "hello");
}

#[test]
fn replace_into_empty_model_edithistory() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::new());
    let end = m.replace(BytePos(0)..BytePos(0), "hi").unwrap();
    assert_eq!(end, BytePos(2));
    assert_eq!(m.text_slice(BytePos(0)..m.len()).into_owned(), "hi");
}

#[test]
fn replace_empty_with_empty_is_noop_but_succeeds() {
    let mut s = openapp_text::GapBuffer::new();
    let end = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(0), "")
        .unwrap();
    assert_eq!(end, BytePos(0));
    assert_eq!(s, "");
}

#[test]
fn replace_at_end_appends_string() {
    let mut s = openapp_text::GapBuffer::from("ab");
    let end = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(2)..BytePos(2), "cd")
        .unwrap();
    assert_eq!(end, BytePos(4));
    assert_eq!(s, "abcd");
}

#[test]
fn replace_full_range_with_empty_clears_string() {
    let mut s = openapp_text::GapBuffer::from("abc");
    let end = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(3), "")
        .unwrap();
    assert_eq!(end, BytePos(0));
    assert_eq!(s, "");
}

#[test]
fn replace_empty_model_oob_end_rejected() {
    let mut s = openapp_text::GapBuffer::new();
    let res = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(1), "x");
    assert_eq!(res, Err(TextError::InvalidByteRange));
    assert_eq!(s, "");
}
