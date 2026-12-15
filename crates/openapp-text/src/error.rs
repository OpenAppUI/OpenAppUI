//! Errors surfaced by the text engine.
//!
//! [`TextError`] variants are
//! **unit variants** (e.g., `InvalidByteRange`, `ImeInvalidState`) rather
//! than struct-variants. The fallible
//! [`crate::TextModel::replace`] shape returns
//! `Result<usize, TextError>` and only references the
//! [`TextError::InvalidByteRange`] variant on adversarial inputs (e.g.,
//! `cargo-fuzz`'s `text_model_replace` fuzz target). The other
//! variants are part of the declared error contract.

/// Errors the text engine surfaces.
///
/// Variants are **unit variants only**. Pattern at every call site:
///
/// ```ignore
/// return Err(TextError::InvalidByteRange);
/// ```
///
/// not the struct-variant form (`InvalidByteRange { range, len }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// An opted-in editor byte budget refused the whole replacement. Original
    /// source, caret and history are unchanged; the view reports the budget.
    InputLimitExceeded,
    /// `range` was out of bounds OR misaligned to a UTF-8 character
    /// boundary. Returned by the fallible
    /// [`crate::TextModel::replace`] shape on hostile /
    /// misaligned inputs (e.g., `cargo-fuzz`'s `text_model_replace`
    /// fuzz target).
    InvalidByteRange,

    /// IME composition state mismatch (e.g., `commit_composition` called
    /// with no active composition, or `set_composition` called with a
    /// range that does not align with the current marked range). Declared
    /// for the IME path; no production code constructs it (the composition
    /// methods are infallible).
    ImeInvalidState,

    /// The editor refused a programmatic write because a nested edit owns
    /// the caret (a live table-cell edit in a `RichDocArea`, FT-9): the edit
    /// must be dismissed first. Nothing changed.
    EditInProgress,
}

impl core::fmt::Display for TextError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TextError::InputLimitExceeded => {
                f.write_str("the whole edit exceeds the UTF-8 byte limit")
            }
            TextError::InvalidByteRange => {
                f.write_str("byte range was out of bounds or not on a UTF-8 character boundary")
            }
            TextError::ImeInvalidState => f.write_str("IME composition state mismatch"),
            TextError::EditInProgress => {
                f.write_str("a nested edit owns the caret; the write was refused")
            }
        }
    }
}

impl std::error::Error for TextError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_invalid_byte_range_mentions_utf8_boundary() {
        let msg = format!("{}", TextError::InvalidByteRange);
        assert!(msg.contains("UTF-8") || msg.contains("boundary"));
    }

    /// CONTRACT witness (replaces a tautological Display change-detector).
    ///
    /// `ImeInvalidState` is a DECLARED-BUT-UNREALIZED error path: no
    /// production code constructs it, because the only documented
    /// producers — `TextModel::set_composition` /
    /// `commit_composition` — are infallible (`()`-returning,
    /// model.rs:108/115). The prior test merely pinned the
    /// Display string of a variant nothing constructs.
    ///
    /// This witness pins WHICH contract actually holds: (a) a behavioral
    /// observation that `set_composition` with a deliberately
    /// non-aligning second range silently clamps and surfaces NO
    /// `Result` (so no `ImeInvalidState` can be produced), and (b) a
    /// type-level witness that `set_composition`'s signature is
    /// `()`-returning. If a future change makes `set_composition`
    /// fallible (realizing the IME-mismatch contract), the
    /// type-level witness fails to COMPILE — forcing this test to be
    /// rewritten to assert `ImeInvalidState` IS surfaced.
    #[test]
    fn ime_state_mismatch_is_not_surfaced_set_composition_is_infallible() {
        use crate::TextModel;

        let mut m = crate::GapBuffer::from("hello");
        // First call marks a composition.
        m.set_composition(2..4, "xx");
        // Deliberately non-aligning second call. The API returns `()`
        // (no Result), so no `ImeInvalidState` can be produced — the
        // second-call invariant clamps/replaces the marked range
        // instead of erroring (the plain model's set_composition clamp).
        m.set_composition(0..0, "yy");
        assert!(
            m.composition_range().is_some(),
            "set_composition is infallible — a non-aligning range clamps \
             rather than surfacing ImeInvalidState; a composition is still \
             marked afterward"
        );

        // Type-level witness of the infallible producer contract. If
        // `set_composition` ever becomes fallible (return type changes
        // from `()`), this line fails to compile and forces the test to
        // assert ImeInvalidState IS surfaced.
        let _set_composition_is_infallible: fn(
            &mut crate::GapBuffer,
            core::ops::Range<usize>,
            &str,
        ) = <crate::GapBuffer as TextModel>::set_composition;
    }

    /// Reachability witness (replaces a derive-only equality check).
    ///
    /// The prior test asserted `InvalidByteRange == InvalidByteRange`
    /// and `InvalidByteRange != ImeInvalidState` — satisfied by ANY two
    /// distinct unit variants with a derived `PartialEq`; it tested the
    /// derive, not the contract. This version couples the equality to a
    /// REAL producer: `TextModel::replace` on a misaligned byte range
    /// produces EXACTLY
    /// `InvalidByteRange` and NOT the declared-but-unrealized
    /// `ImeInvalidState`. It pins the LIVE, reachable error contract;
    /// the `assert_ne!` now means "the reachable error is not the dead
    /// IME variant" rather than "two arbitrary unit variants differ".
    /// A change that wrongly routed a byte-range error to
    /// `ImeInvalidState` would fail it.
    #[test]
    fn reachable_replace_error_is_invalid_byte_range_not_ime() {
        use crate::{BytePos, TextModel};

        // 'é' (U+00E9) is two UTF-8 bytes (0xC3 0xA9); byte offset 1
        // splits the char → not a char boundary → Err(InvalidByteRange).
        let mut s = crate::GapBuffer::from("é");
        let e = <crate::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(1), "x")
            .expect_err("replace on a non-char-boundary range must error");
        assert_eq!(
            e,
            TextError::InvalidByteRange,
            "the reachable replace() error contract is InvalidByteRange (ARCH §9.1)"
        );
        assert_ne!(
            e,
            TextError::ImeInvalidState,
            "replace must never surface the IME variant"
        );
    }
}
