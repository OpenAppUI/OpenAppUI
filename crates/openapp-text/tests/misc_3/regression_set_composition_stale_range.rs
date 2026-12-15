//! Regression: the plain model's `set_composition` must not panic when a composition
//! range goes stale (mid-codepoint) across a shrinking/shifting multibyte
//! `replace`.
//!
//! Found by the `text_model_composition` fuzz target. Sequence:
//!   set_composition  -> marks a composition range
//!   replace (multibyte, shifting) -> migrates the sidecar key but leaves
//!     the stored composition range pointing mid-codepoint
//!   set_composition  -> carries the stale range forward; the defensive
//!     clamp used `.min(len)` WITHOUT re-snapping to a char boundary, so
//!     `replace_range(start..start, _)` panicked
//!     ("start of range should be a character boundary").
//!
//! Reachable in production: the IME dispatcher interleaves `ime_replace`
//! and `ime_set_composition` on the same model.
//!
//! Re-pointed by w5-90: `impl TextModel for String` is retired (its
//! pointer-keyed sidecar was the defect); the plain model is the owned
//! `GapBuffer`, which carries the same clamp contract.

use openapp_text::{BytePos, GapBuffer, TextModel};

#[test]
fn set_composition_after_shifting_multibyte_replace_does_not_panic() {
    let mut m = GapBuffer::from("aaé"); // a(0) a(1) é(2..4), len 4

    // Mark é as a composition; collapses to "aaX", composition_range -> 2..3.
    m.set_composition(2..4, "X");

    // A separate replace grows byte 0 ('a' -> '你', 3 bytes): "你aX". The
    // stored composition range (2..3) now starts INSIDE the 3-byte 你
    // (bytes 0..3) — i.e. byte 2 is no longer a char boundary.
    let _ = m.replace(BytePos(0)..BytePos(1), "你");

    // Carries the stale, mid-codepoint composition range forward. Before
    // the fix this panicked; now the clamp re-snaps to a char boundary.
    m.set_composition(0..1, "Y");

    // Post-state must be valid UTF-8 and char-boundary-sliceable.
    let len = m.len();
    let text = m.text_slice(BytePos(0)..len).into_owned(); // must not panic
    assert!(
        std::str::from_utf8(text.as_bytes()).is_ok(),
        "model must remain valid UTF-8 after the stale-range composition"
    );
}

#[test]
fn composition_range_stays_in_bounds_after_shrinking_replace() {
    // set_composition marks a range; a shrinking out-of-band replace must
    // not leave composition_range() reporting an out-of-bounds or
    // mid-codepoint range.
    let mut m = GapBuffer::from("你好"); // 你(0..3) 好(3..6)
    m.set_composition(3..6, "好好好"); // -> "你好好好" (12 bytes), composition 3..12
    let _ = m.replace(BytePos(0)..BytePos(3), ""); // remove 你 -> "好好好" (9 bytes)

    let len = m.len().0;
    let text = m.to_string();
    if let Some(r) = m.composition_range() {
        assert!(
            r.start <= r.end && r.end <= len,
            "composition_range out of bounds after shrinking replace: {r:?} (len {len})"
        );
        assert!(
            text.is_char_boundary(r.start) && text.is_char_boundary(r.end),
            "composition_range not char-aligned after shrinking replace: {r:?}"
        );
        let _ = m.text_slice(BytePos(r.start)..BytePos(r.end)); // must not panic
    }
}
