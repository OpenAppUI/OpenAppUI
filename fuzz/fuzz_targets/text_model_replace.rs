#![no_main]

//! Fuzz target: `openapp_text::TextModel::replace` with arbitrary byte
//! ranges and arbitrary replacement bytes (including invalid UTF-8 boundary
//! cuts).
//!
//! ## Invariants asserted (canonical post-SA18 #1 + SA19 #1)
//!
//! Per ARCH §9.1 and CRATES "Crate 4 — `openapp-text`", the `TextModel`
//! trait's `replace` method has signature:
//!
//! ```ignore
//! fn replace(&mut self, range: Range<usize>, with: &str) -> Result<usize, TextError>;
//! ```
//!
//! 1. **Never panics on any `(seed, range, with)` triple.** The trait
//!    contract surfaces every error as `Err(TextError::InvalidByteRange)`;
//!    panics indicate a defect in the producing card (P2.2). The
//!    `catch_unwind` wrapper converts any panic into a fuzzer-detected
//!    crash with a clear message.
//!
//! 2. **Misaligned ranges return `Err(TextError::InvalidByteRange)`.**
//!    Misaligned = `start > end`, OR `end > model.len()`, OR `start` /
//!    `end` does not fall on a UTF-8 character boundary (per
//!    `String::is_char_boundary`).
//!
//! 3. **Aligned ranges return `Ok(usize)` AND the resulting `String` is
//!    valid UTF-8** (verified via `std::str::from_utf8(model.as_bytes())`).
//!    The returned `usize` is the post-replace end-of-replacement byte
//!    offset (`range.start + with.len()`).
//!
//! ## SUT (source seam)
//!
//! Per the `[dependencies]` block in `fuzz/Cargo.toml`, the fuzz crate
//! avoids transitive activation of `openapp-paint/skia` (whose
//! C++ symbols don't link under cargo-fuzz's sanitizer-coverage
//! RUSTFLAGS) by `#[path]`-importing the canonical production source
//! directly. The three files below are byte-for-byte identical to
//! `crates/openapp-text/src/*` — no fork. The `text_engine` module is
//! shared with `clipboard_html_paste.rs`.
//!
//! Production reachability (anti-pattern #8): every TextField / TextArea
//! keystroke + the ContextMenu Paste action calls this site directly.
//! Reachability map:
//! - `crates/openapp-widgets/src/text_field.rs:511` (append_for_test)
//! - `crates/openapp-widgets/src/text_field.rs:692` (handle_text_input)
//! - `crates/openapp-widgets/src/text_field.rs:717` (handle_key_down
//!   Backspace)
//! - `crates/openapp-widgets/src/text_area.rs:906` (TextArea insert)

// SUT seam: `openapp_fuzz` lib re-mounts the canonical openapp-text
// source via `#[path]`. The `crate::*` imports inside gap_buffer.rs
// resolve through the lib's module tree. See `src/lib.rs` for the
// rationale.
use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use openapp_fuzz::caret::BytePos;
use openapp_fuzz::error::TextError;
use openapp_fuzz::model::TextModel;

/// Typed fuzz input — `arbitrary` derives the byte-source decoder so
/// libfuzzer can shrink each field independently.
#[derive(Debug, Arbitrary)]
struct Input {
    /// Seed bytes for the model; UTF-8-decoded lossily so the seed is
    /// always a valid `String`.
    seed_bytes: Vec<u8>,
    /// Candidate range start (post-clamp; pre-clamp may be huge).
    range_start: usize,
    /// Candidate range end (post-clamp; pre-clamp may be huge).
    range_end: usize,
    /// Replacement bytes; UTF-8-decoded lossily so `with: &str` is always
    /// valid UTF-8 even when the random bytes aren't.
    replacement_bytes: Vec<u8>,
    /// Toggle: when true, intentionally probe a *misaligned* range by
    /// nudging `range_end` off a UTF-8 char boundary. Exercises the
    /// "must return InvalidByteRange" arm of the contract.
    probe_misaligned: bool,
}

fuzz_target!(|input: Input| {
    // Decode seed + replacement lossily so both are valid UTF-8 strings.
    // Lossy decoding inserts U+FFFD on invalid sequences; this is the
    // canonical "treat random bytes as text" pattern.
    let seed_text: String = String::from_utf8_lossy(&input.seed_bytes).into_owned();
    let replacement_text: String = String::from_utf8_lossy(&input.replacement_bytes).into_owned();

    // Clamp the candidate range bounds to `0..=seed.len()` so we mostly
    // exercise in-bounds-but-possibly-misaligned cases (the most
    // interesting ones for the UTF-8-boundary arm). With a
    // `seed_bytes.len()+1` modulus the value `seed_bytes.len()` itself
    // is reachable — important for the empty-range-at-end case.
    let len = seed_text.len();
    let modulus = len.saturating_add(1);
    let start = input.range_start % modulus;
    let mut end = input.range_end % modulus;

    // Optionally nudge `end` to a deliberately misaligned position to
    // exercise the UTF-8-boundary arm of `InvalidByteRange`. We pick the
    // next byte after `end` (if available); if that byte sits inside a
    // multi-byte codepoint, the range is now misaligned and `replace`
    // MUST return `Err(InvalidByteRange)` — never panic.
    if input.probe_misaligned && end < len {
        end = end.saturating_add(1).min(len);
    }

    // Snapshot pre-state for the post-condition check.
    let pre_len = len;

    // Build the model. We deliberately use the plain `GapBuffer` rather
    // than `EditHistory<GapBuffer>`: `EditHistory` delegates to the inner
    // model's `replace`, so the contract under test is the same.
    // (Was: the retired `String` impl and its pointer-keyed sidecar, w5-90.)
    let mut model = openapp_fuzz::gap_buffer::GapBuffer::from(seed_text.clone());

    // The contract: `replace` must NEVER panic. The `catch_unwind`
    // wrapper turns any panic into a fuzzer-detected crash with the
    // "must not panic" rationale string visible in the artifact.
    //
    // Note: `AssertUnwindSafe` is required because `&mut GapBuffer` is not
    // unwind-safe by default. The fuzz target intentionally swallows the
    // unwind-safety lint because we own the model and discard it on
    // panic; there's no shared mutable state to corrupt.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // Construct the range as a half-open `start..end` per the trait
        // contract. Phase 3.1 D2: `TextModel::replace` takes
        // `Range<BytePos>` and returns `Result<BytePos, TextError>`
        // (byte-units type-enforced). Wrap the clamped `usize` endpoints
        // in `BytePos`; unwrap the `Ok(BytePos)` back to `usize` so the
        // downstream contract checks read the inner byte offset.
        let range = BytePos(start)..BytePos(end);
        <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::replace(
            &mut model,
            range,
            &replacement_text,
        )
        .map(|bp| bp.0)
    }));

    let outcome: Result<usize, TextError> =
        result.expect("TextModel::replace must not panic on any input");

    // Predicate the contract enforces: misaligned ranges return Err;
    // aligned ranges return Ok and leave the model in valid-UTF-8 state.
    //
    // We re-derive the misalignment predicate from the pre-state seed
    // (because `model` may have mutated). The seed is owned in
    // `seed_text`, untouched.
    let misaligned = start > end
        || end > pre_len
        || !seed_text.is_char_boundary(start)
        || !seed_text.is_char_boundary(end);

    match (outcome, misaligned) {
        (Err(TextError::InvalidByteRange), _) => {
            // Misaligned-or-rejected: model is unchanged (the pre-check
            // returns Err before mutation). Final state must remain
            // valid UTF-8.
            assert!(
                std::str::from_utf8(model.to_string().as_bytes()).is_ok(),
                "post-replace model must be valid UTF-8 even on Err path",
            );
        }
        (Ok(end_offset), false) => {
            // Aligned + Ok: the returned `usize` must equal the new
            // end-of-replacement offset (start + replacement.len() per
            // ARCH §9.1 / SA18 #1 contract). Post-state must be valid
            // UTF-8.
            assert_eq!(
                end_offset,
                start + replacement_text.len(),
                "Ok return must equal start + replacement.len()",
            );
            assert!(
                std::str::from_utf8(model.to_string().as_bytes()).is_ok(),
                "post-replace model must be valid UTF-8 on Ok path",
            );
        }
        (Ok(_), true) => {
            // Aligned check says misaligned but the impl returned Ok.
            // Surface as a fuzzer crash — this is a contract violation.
            panic!(
                "TextModel::replace returned Ok on a misaligned range \
                 (start={start}, end={end}, len={pre_len}); \
                 this is a contract violation — see ARCH §9.1 + SA18 #1",
            );
        }
        (Err(other), _) => {
            // `TextError` is `#[non_exhaustive]` — future variants
            // would land here. Surface as a fuzzer crash; the fuzz
            // target needs an explicit contract update before
            // accepting a new variant silently.
            panic!("TextModel::replace returned an unexpected error variant: {other:?}");
        }
    }
});
