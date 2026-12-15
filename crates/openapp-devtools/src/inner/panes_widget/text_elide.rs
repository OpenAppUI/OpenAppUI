//! [`elide_to_chars`] — the shared char-budget value-eliding helper for the
//! DevTools panes that render an arbitrarily-long `was → now` Debug payload.
//!
//! # Why this module exists (the de-duplication + the bug it fixes)
//!
//! Two panes interpolate a signal write's `prev`/`new` Debug value VERBATIM into
//! a one-line row/label:
//!   - [`super::signal_graph::SignalGraphPaneWidget`]'s node label
//!     (`sig#<id>  <was> → <now>  (×<n>)`), drawn inside a node chip clamped to
//!     [`super::signal_graph_layout::MAX_NODE_W`] = 220px, and
//!   - [`super::signal_backtrace::SignalBacktracePane`]'s row
//!     (`file:line — <was> → <now>`).
//!
//! A `Signal<T: Debug>`'s value can be ARBITRARILY long (a big struct, a long
//! `String`, a `Vec`), and neither pane bounded the rendered substring — so a
//! long value produced a ~1200px label that ran clean off the pane, overlapping
//! adjacent columns (the SignalGraph node-chip overflow bug). The node-rect
//! width clamp ([`super::signal_graph_layout::MAX_NODE_W`]) bounded only the
//! BOX, never the TEXT.
//!
//! # Why a CHAR budget, not a px budget
//!
//! Eliding to a pixel budget would require measuring the Skia
//! `max_intrinsic_width`, which is FONT-VERSION dependent — the same string
//! measures a different width across font releases, which would drift the PNG
//! goldens run-to-run / build-to-build. A char budget is a pure function of the
//! string, so the elided output (and therefore the golden) is STABLE across font
//! versions. The node-chip clip ([`super::signal_graph`]'s `clip_rrect`) is the
//! belt-and-suspenders pixel guarantee; this helper is the golden-stable one.
//!
//! # Purity
//!
//! [`elide_to_chars`] is a TOTAL pure function (no panics, no allocation when
//! the input already fits) so the panes' label/row builders stay deterministic
//! and the layout/golden derived from them stays stable.

use std::borrow::Cow;

/// The ellipsis sentinel appended to an elided value. A single `char` (3 UTF-8
/// bytes) — the witness asserts an over-budget value's rendered substring ENDS
/// with this so the elide is observable without a font-dependent px measure.
pub(crate) const ELLIPSIS: char = '…';

/// Elide `s` to at most `max_chars` Unicode scalar values (`char`s), appending
/// [`ELLIPSIS`] when (and only when) it was truncated.
///
/// * If `s` fits in `max_chars` chars it is returned BORROWED, unchanged (no
///   ellipsis, no allocation).
/// * Otherwise the first `max_chars.saturating_sub(1)` chars are kept and
///   [`ELLIPSIS`] is appended, so the result is at most `max_chars` chars
///   (budget INCLUDES the ellipsis) — a real, visible truncation marker.
/// * `max_chars == 0` yields the empty string (degenerate; no panic).
///
/// Counting is by `char` (not byte), so multibyte values (a Debug `String` with
/// non-ASCII, an emoji) are split on a scalar boundary — never mid-codepoint
/// (which would be a panic on a byte slice). TOTAL: every input returns; no
/// indexing, no unwrap.
pub(crate) fn elide_to_chars(s: &str, max_chars: usize) -> Cow<'_, str> {
    // Fast path: already within budget (counts chars only up to max_chars+1 via
    // the short-circuiting `nth`, so it is O(min(len, budget)) not O(len)).
    if s.chars().nth(max_chars).is_none() {
        return Cow::Borrowed(s);
    }
    if max_chars == 0 {
        return Cow::Owned(String::new());
    }
    // Keep `max_chars - 1` chars + the 1-char ellipsis ⇒ ≤ max_chars chars.
    let keep = max_chars - 1;
    let mut out: String = s.chars().take(keep).collect();
    out.push(ELLIPSIS);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_budget_is_borrowed_unchanged() {
        let r = elide_to_chars("abc", 8);
        assert_eq!(r, "abc");
        assert!(matches!(r, Cow::Borrowed(_)), "no allocation when it fits");
        assert!(!r.ends_with(ELLIPSIS));
    }

    #[test]
    fn exactly_at_budget_is_not_elided() {
        // 5 chars, budget 5 ⇒ fits exactly, no ellipsis.
        let r = elide_to_chars("abcde", 5);
        assert_eq!(r, "abcde");
        assert!(!r.ends_with(ELLIPSIS));
    }

    #[test]
    fn over_budget_is_elided_with_ellipsis_and_within_budget() {
        let r = elide_to_chars("abcdefghij", 5); // 10 chars, budget 5
        assert!(
            r.ends_with(ELLIPSIS),
            "elided output must end with the sentinel"
        );
        assert_eq!(
            r.chars().count(),
            5,
            "result is at most the budget (incl. ellipsis)"
        );
        assert_eq!(r, "abcd…");
    }

    #[test]
    fn multibyte_split_on_char_boundary_no_panic() {
        // 6 emoji (4 bytes each) — eliding must split on a scalar boundary.
        let r = elide_to_chars("😀😀😀😀😀😀", 3);
        assert!(r.ends_with(ELLIPSIS));
        assert_eq!(r.chars().count(), 3);
        assert_eq!(r, "😀😀…");
    }

    #[test]
    fn zero_budget_is_empty_no_panic() {
        assert_eq!(elide_to_chars("anything", 0), "");
    }

    #[test]
    fn one_budget_is_just_the_ellipsis() {
        let r = elide_to_chars("anything", 1);
        assert_eq!(r, "…");
    }
}
