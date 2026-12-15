#![no_main]

//! Fuzz target: grapheme-cluster boundary navigation
//! ([`openapp_text::grapheme::next_boundary`] /
//! [`openapp_text::grapheme::prev_boundary`], ARCH §9.1) over arbitrary
//! `(text, pos)` pairs.
//!
//! ## Invariants asserted
//!
//! For any valid UTF-8 `text` and any **in-bounds** byte position `pos`
//! (`0 <= pos <= text.len()`):
//!
//! 1. **Never panics.** The free functions `debug_assert!` only that
//!    `pos <= text.len()`; we always pass an in-bounds `pos`, so the
//!    walker must never panic. The `catch_unwind` wrapper surfaces any
//!    panic as a fuzzer-detected crash.
//!
//! 2. **Lands on a UTF-8 char boundary.** Both `next_boundary` and
//!    `prev_boundary` return a byte offset; that offset must satisfy
//!    `text.is_char_boundary(b)` (a grapheme-cluster boundary is always
//!    a char boundary — never mid-codepoint).
//!
//! 3. **Stays in bounds.** The returned offset is in `0..=text.len()`.
//!
//! 4. **Monotone / progress.**
//!    - `next_boundary(pos) >= pos` (it never moves left) and, when
//!      `pos < text.len()`, `next_boundary(pos) > pos` (strict progress
//!      forward — the walker always advances past a non-end position).
//!    - `prev_boundary(pos) <= pos` (never moves right) and, when
//!      `pos > 0`, `prev_boundary(pos) < pos` (strict progress backward).
//!
//! ## SUT
//!
//! `openapp_text::grapheme::{next_boundary, prev_boundary}` live in
//! `crates/openapp-text/src/grapheme.rs:33,68`. The module is PURE — it
//! depends only on `unicode-segmentation` (no skia, no cross-module
//! deps), so the `#[path]` re-mount in `fuzz/src/lib.rs` exposes the
//! canonical, byte-for-byte source. Production reachability
//! (anti-pattern #8): every `Caret::move_left` / `move_right` arrow-key
//! press funnels through `TextModel::prev_boundary` /
//! `TextModel::next_boundary`, whose `String` impl
//! (`crates/openapp-text/src/string_model.rs:206,212`) delegates
//! directly to these free functions.

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use openapp_fuzz::grapheme::{next_boundary, prev_boundary};

/// Typed fuzz input. `arbitrary` derives the byte-source decoder so the
/// fuzzer can shrink each field independently.
#[derive(Debug, Arbitrary)]
struct Input {
    /// Seed bytes for the text; UTF-8-decoded lossily so the SUT always
    /// sees a valid `&str` (U+FFFD on invalid sequences — the canonical
    /// "treat random bytes as text" pattern).
    text_bytes: Vec<u8>,
    /// Candidate byte position (pre-clamp; may be huge).
    pos: usize,
}

fuzz_target!(|input: Input| {
    // Decode the seed lossily so it is always valid UTF-8.
    let text: String = String::from_utf8_lossy(&input.text_bytes).into_owned();
    let len = text.len();

    // Clamp `pos` into `0..=len` so we only feed in-bounds positions
    // (the walker `debug_assert!`s `pos <= text.len()`; an out-of-bounds
    // pos is a CALLER contract violation, not a SUT defect — the trait
    // method on `TextModel` is the canonical clamp guard). A
    // `len + 1` modulus makes `len` itself reachable (the
    // boundary-at-end case).
    let modulus = len.saturating_add(1);
    let mut pos = input.pos % modulus;

    // Snap `pos` back to the nearest preceding UTF-8 char boundary.
    //
    // This matches the PRODUCTION precondition: the only callers of
    // `next_boundary` / `prev_boundary` are `TextModel::{next,prev}_boundary`
    // (`crates/openapp-text/src/string_model.rs:206,212`), reached from
    // `Caret::move_left` / `move_right`
    // (`crates/openapp-text/src/caret.rs`) whose `pos` is always the
    // output of a prior `caret_pos_to_byte` / boundary call — i.e.,
    // ALWAYS char-aligned. A mid-codepoint `pos` slices a `&str`
    // mid-codepoint inside `unicode-segmentation`'s `GraphemeCursor` and
    // panics; that is a documented `&str`-indexing precondition the
    // production call graph never violates, NOT a SUT defect, so the
    // fuzzer must respect it rather than report a non-reachable panic.
    while pos > 0 && !text.is_char_boundary(pos) {
        pos -= 1;
    }

    // Contract: neither walker may panic on any in-bounds `pos`.
    let (next, prev) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let next = next_boundary(&text, pos);
        let prev = prev_boundary(&text, pos);
        (next, prev)
    }))
    .expect("grapheme boundary walkers must not panic on any in-bounds pos");

    // ── next_boundary invariants ──────────────────────────────────────
    assert!(
        next <= len,
        "next_boundary returned {next} > text.len() {len} (pos={pos})",
    );
    assert!(
        text.is_char_boundary(next),
        "next_boundary returned {next} which is not a UTF-8 char boundary (pos={pos})",
    );
    assert!(next >= pos, "next_boundary moved left: {next} < pos {pos}",);
    if pos < len {
        assert!(
            next > pos,
            "next_boundary made no forward progress from a non-end pos {pos} (got {next})",
        );
    }

    // ── prev_boundary invariants ──────────────────────────────────────
    assert!(
        prev <= len,
        "prev_boundary returned {prev} > text.len() {len} (pos={pos})",
    );
    assert!(
        text.is_char_boundary(prev),
        "prev_boundary returned {prev} which is not a UTF-8 char boundary (pos={pos})",
    );
    assert!(prev <= pos, "prev_boundary moved right: {prev} > pos {pos}",);
    if pos > 0 {
        assert!(
            prev < pos,
            "prev_boundary made no backward progress from a non-start pos {pos} (got {prev})",
        );
    }
});
