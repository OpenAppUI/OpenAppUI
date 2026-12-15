//! PROVE-IT (§3 conformance hunt, 2026-07-01) — RED witness for the
//! `EditHistory<M>` mid-codepoint `replace` PANIC.
//!
//! NORMATIVE CONTRACT — ARCHITECTURE.md §3.5 (TextModel):
//!   "Replace a byte range with new text. Returns the new end position on
//!    success, or `TextError::InvalidByteRange` if `range` is malformed
//!    (start > end, end > len, OR non-UTF-8-boundary)."
//! `TextFieldHandle::replace` / `TextAreaHandle::replace` (the public
//! programmatic-mutation API) forward an arbitrary user `Range<usize>`
//! straight into the bound model with NO guard of their own, and their
//! own rustdoc (text_field.rs:2580) re-promises `InvalidByteRange` for
//! "non-UTF-8-boundary endpoints". The documented production model is
//! `EditHistory<openapp_text::GapBuffer>` (text_field.rs `text_field_with_edit_history_*`).
//!
//! THE DEFECT — `crates/openapp-text/src/edit_history.rs`:
//!   `EditHistory::replace` (line ~372) and `replace_with_caret`
//!   (line ~313) validate ONLY `start > end || end > len` — they dropped
//!   the THIRD (char-boundary) clause that the bare `<String as
//!   TextModel>::replace` (the then-plain model, since retired by w5-90)
//!   correctly enforced. Worse,
//!   they then snapshot the old text via `self.inner.text_slice(range)`
//!   (edit_history.rs:395 / :326) BEFORE delegating to the inner `replace`
//!   that WOULD have returned `Err`. The plain model's `text_slice`
//!   panics on a mid-codepoint byte offset (then `&str` indexing, "byte
//!   index N is not a char boundary"; now `GapBuffer`'s boundary guard,
//!   gap_buffer.rs `text_slice`). The runtime's only
//!   `catch_unwind` sites are paint-scoped, so a direct user-thread
//!   `handle.replace(..)` crashes the whole app.
//!
//! Existing coverage MISSES this: `prop_s3_boundary_round_trip_*` snaps
//! every generated offset to `is_char_boundary` before calling `replace`,
//! so the mid-codepoint arm has never been exercised.
//!
//! These tests assert the §3.5 CONTRACT (return `Err(InvalidByteRange)`).
//! At HEAD they are RED because the call PANICS instead of returning Err.
//! After the fix (boundary-check BEFORE the `text_slice` snapshot) they go
//! GREEN. `catch_unwind` converts the panic into an observable assertion
//! so the failure reads cleanly instead of aborting the test binary.

#![forbid(unsafe_code)]

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_text::{BytePos, CaretPos, EditHistory, TextError, TextModel};

// "a你b" — 'a' = byte 0, '你' (U+4F60) = bytes 1..4 (3 bytes), 'b' = byte 4.
// len = 5; char boundaries are {0, 1, 4, 5}; bytes 2 and 3 are MID-codepoint.
const SEED: &str = "a\u{4F60}b";

/// Run `f` with the default panic hook silenced (so the deliberate
/// boundary panic does not spam stderr), returning `Ok(value)` if `f`
/// returned and `Err(panic_msg)` if it panicked.
fn quietly<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| e.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_string())
    });
    std::panic::set_hook(prev);
    result
}

#[test]
fn edit_history_replace_midcodepoint_end_returns_err_not_panic() {
    // range 0..2 — end (2) is mid-'你'. start ok, end <= len, so the
    // partial guard waves it through; text_slice(0..2) then panics at HEAD.
    let outcome = quietly(|| {
        let mut eh: EditHistory<openapp_text::GapBuffer> =
            EditHistory::new(openapp_text::GapBuffer::from(SEED));
        eh.replace(BytePos(0)..BytePos(2), "x")
    });

    match outcome {
        Err(panic_msg) => panic!(
            "§3.5 VIOLATION: EditHistory::replace(0..2) on a mid-codepoint \
             END must return Err(InvalidByteRange); instead it PANICKED: {panic_msg}"
        ),
        Ok(Err(TextError::InvalidByteRange)) => { /* contract honored — GREEN */ }
        Ok(other) => panic!(
            "§3.5 VIOLATION: expected Err(InvalidByteRange) for mid-codepoint \
             end; got {other:?}"
        ),
    }
}

#[test]
fn edit_history_replace_midcodepoint_start_returns_err_not_panic() {
    // range 2..4 — start (2) is mid-'你'. text_slice(2..4) panics at HEAD.
    let outcome = quietly(|| {
        let mut eh: EditHistory<openapp_text::GapBuffer> =
            EditHistory::new(openapp_text::GapBuffer::from(SEED));
        eh.replace(BytePos(2)..BytePos(4), "x")
    });

    match outcome {
        Err(panic_msg) => panic!(
            "§3.5 VIOLATION: EditHistory::replace(2..4) on a mid-codepoint \
             START must return Err(InvalidByteRange); instead it PANICKED: {panic_msg}"
        ),
        Ok(Err(TextError::InvalidByteRange)) => { /* GREEN */ }
        Ok(other) => panic!(
            "§3.5 VIOLATION: expected Err(InvalidByteRange) for mid-codepoint \
             start; got {other:?}"
        ),
    }
}

#[test]
fn edit_history_replace_with_caret_midcodepoint_returns_err_not_panic() {
    // The caret-AWARE inherent method (the path production widget bodies
    // use) shares the identical partial guard + pre-snapshot ordering.
    let outcome = quietly(|| {
        let mut eh: EditHistory<openapp_text::GapBuffer> =
            EditHistory::new(openapp_text::GapBuffer::from(SEED));
        eh.replace_with_caret(BytePos(0)..BytePos(2), "x", CaretPos(0))
    });

    match outcome {
        Err(panic_msg) => panic!(
            "§3.5 VIOLATION: EditHistory::replace_with_caret(0..2) on a \
             mid-codepoint range must return Err(InvalidByteRange); instead \
             it PANICKED: {panic_msg}"
        ),
        Ok(Err(TextError::InvalidByteRange)) => { /* GREEN */ }
        Ok(other) => panic!(
            "§3.5 VIOLATION: expected Err(InvalidByteRange) from \
             replace_with_caret for mid-codepoint range; got {other:?}"
        ),
    }
}

#[test]
fn edit_history_replace_on_boundary_still_succeeds() {
    // Control: a BOUNDARY-aligned replace must keep working (the fix must
    // not over-reject). range 1..4 removes '你' exactly.
    let mut eh: EditHistory<openapp_text::GapBuffer> =
        EditHistory::new(openapp_text::GapBuffer::from(SEED));
    let r = eh.replace(BytePos(1)..BytePos(4), "X");
    assert_eq!(r, Ok(BytePos(2)), "boundary-aligned replace must succeed");
    assert_eq!(eh.text_slice(BytePos(0)..eh.len()), "aXb");
}
