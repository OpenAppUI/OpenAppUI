//! Grapheme-cluster boundary navigation.
//!
//! Wraps `unicode-segmentation`'s `GraphemeCursor` to produce the
//! `prev_boundary` / `next_boundary` pair consumed by the
//! [`crate::TextModel`] reference impl on `String` and by widget-side
//! callers (Caret left/right, IME preedit cursor placement). The stress
//! test `tests/phase2_text_engine_stress.rs` exercises the boundary
//! pair under 20k mixed operations including emoji ZWJ and combining-mark
//! sequences.

use unicode_segmentation::GraphemeCursor;

/// Previous grapheme cluster boundary at or before `pos` in `text`.
///
/// Wraps `unicode-segmentation`'s [`GraphemeCursor`] in extended (Unicode
/// 15.x) mode (the default; matches `UAX #29` extended grapheme clusters
/// — emoji ZWJ sequences, combining marks, regional-indicator pairs).
///
/// **Behavior at endpoints:**
/// - `pos == 0` returns `0`.
/// - `pos == text.len()` returns the position of the last cluster
///   boundary (the start of the final cluster, or `text.len()` if `text`
///   is empty).
/// - `pos` already on a cluster boundary returns the *previous* boundary
///   (i.e., this is "step backward by one cluster"). Callers wanting "the
///   current boundary or the previous one" should use [`floor_grapheme_boundary`].
///   The contract binds the round-trip
///   identity `prev_boundary(next_boundary(p)) == p` for any boundary
///   `p`, which the implementation honors.
///
/// **Panics:** if `pos > text.len()`. Callers should clamp at the call
/// site (the trait method on [`crate::TextModel`] is the canonical guard).
pub fn prev_boundary(text: &str, pos: usize) -> usize {
    debug_assert!(
        pos <= text.len(),
        "prev_boundary: pos {} > text.len() {}",
        pos,
        text.len()
    );
    if pos == 0 {
        return 0;
    }
    // A mid-CODEPOINT pos (byte arithmetic gone stale) would panic inside
    // `GraphemeCursor` ("not a char boundary"). Snap to the enclosing
    // CLUSTER's start — computed as `prev(next(pos))` via the hardened
    // forward walk + the §9.1 round-trip identity (next lands on the
    // cluster END; prev of a boundary steps back exactly one cluster).
    if !text.is_char_boundary(pos) {
        return prev_boundary(text, next_boundary(text, pos));
    }
    let mut cursor = GraphemeCursor::new(pos, text.len(), true);
    // `prev_boundary` returns `Ok(Some(b))` when a previous boundary
    // exists; `Ok(None)` only at `pos == 0` (handled above). The
    // `_` chunk-boundary path is unreachable for `&str` inputs because
    // we hand the cursor the entire string up front.
    match cursor.prev_boundary(text, 0) {
        Ok(Some(b)) => b,
        Ok(None) => 0,
        // `PreContext` requests cannot occur because we provided the
        // whole string; treat as a programmer error in debug.
        Err(_) => {
            debug_assert!(false, "prev_boundary: unexpected GraphemeIncomplete");
            0
        }
    }
}

/// Next grapheme cluster boundary at or after `pos` in `text`.
///
/// **Behavior at endpoints:**
/// - `pos == text.len()` returns `text.len()`.
/// - `pos` strictly inside a cluster snaps forward to the cluster end.
/// - `pos` already on a cluster boundary returns the *next* boundary.
///
/// **Panics:** if `pos > text.len()`.
pub fn next_boundary(text: &str, pos: usize) -> usize {
    debug_assert!(
        pos <= text.len(),
        "next_boundary: pos {} > text.len() {}",
        pos,
        text.len()
    );
    if pos == text.len() {
        return text.len();
    }
    // A mid-CODEPOINT pos would panic inside `GraphemeCursor` ("not a
    // char boundary"). Floor to the char boundary and walk forward from
    // there: the next grapheme boundary IS the enclosing cluster's end —
    // exactly the documented "snaps forward to the cluster end".
    let pos = floor_char_boundary(text, pos);
    let mut cursor = GraphemeCursor::new(pos, text.len(), true);
    match cursor.next_boundary(text, 0) {
        Ok(Some(b)) => b,
        Ok(None) => text.len(),
        Err(_) => {
            debug_assert!(false, "next_boundary: unexpected GraphemeIncomplete");
            text.len()
        }
    }
}

/// Largest byte index `<= pos` that is a `char` boundary of `text`.
/// Clamps to the text length; compatible with the workspace MSRV.
pub fn floor_char_boundary(text: &str, pos: usize) -> usize {
    let mut p = pos.min(text.len());
    while p > 0 && !text.is_char_boundary(p) {
        p -= 1;
    }
    p
}

/// Smallest character boundary at or after the offset, clamped to the text.
pub fn ceil_char_boundary(text: &str, pos: usize) -> usize {
    let mut p = pos.min(text.len());
    while p < text.len() && !text.is_char_boundary(p) {
        p += 1;
    }
    p
}

/// Whether the exact byte offset is an extended grapheme boundary.
pub fn is_grapheme_boundary(text: &str, pos: usize) -> bool {
    if pos > text.len() || !text.is_char_boundary(pos) {
        return false;
    }
    GraphemeCursor::new(pos, text.len(), true)
        .is_boundary(text, 0)
        .expect("complete text supplies grapheme context")
}

/// Largest extended grapheme boundary at or before the clamped byte offset.
pub fn floor_grapheme_boundary(text: &str, pos: usize) -> usize {
    let p = floor_char_boundary(text, pos);
    if is_grapheme_boundary(text, p) {
        p
    } else {
        prev_boundary(text, p)
    }
}

/// Smallest extended grapheme boundary at or after the clamped byte offset.
pub fn ceil_grapheme_boundary(text: &str, pos: usize) -> usize {
    let p = ceil_char_boundary(text, pos);
    if is_grapheme_boundary(text, p) {
        p
    } else {
        next_boundary(text, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_next_advances_one_byte() {
        let s = "abc";
        assert_eq!(next_boundary(s, 0), 1);
        assert_eq!(next_boundary(s, 1), 2);
        assert_eq!(next_boundary(s, 3), 3);
    }

    #[test]
    fn ascii_prev_decrements_one_byte() {
        let s = "abc";
        assert_eq!(prev_boundary(s, 3), 2);
        assert_eq!(prev_boundary(s, 1), 0);
        assert_eq!(prev_boundary(s, 0), 0);
    }

    #[test]
    fn combining_mark_walked_as_one_cluster() {
        // "e" + COMBINING ACUTE ACCENT (U+0301) — 1 grapheme, 3 UTF-8 bytes.
        let s = "e\u{0301}";
        assert_eq!(s.len(), 3);
        assert_eq!(next_boundary(s, 0), 3);
        assert_eq!(prev_boundary(s, 3), 0);
    }

    #[test]
    fn emoji_zwj_family_is_one_cluster() {
        // U+1F468 ZWJ U+1F469 ZWJ U+1F467 ZWJ U+1F466 — 7 codepoints,
        // 1 grapheme cluster, 25 UTF-8 bytes.
        let s = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
        assert_eq!(next_boundary(s, 0), s.len());
        assert_eq!(prev_boundary(s, s.len()), 0);
    }

    #[test]
    fn empty_string_endpoints_collapse_to_zero() {
        let s = "";
        assert_eq!(next_boundary(s, 0), 0);
        assert_eq!(prev_boundary(s, 0), 0);
    }
}
