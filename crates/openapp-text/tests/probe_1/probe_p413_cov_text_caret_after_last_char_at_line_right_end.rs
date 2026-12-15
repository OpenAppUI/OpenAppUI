//! P4.13 COVERAGE PROBE [text/measure] — the AFTER-LAST-CHARACTER caret sits
//! at the LINE'S RIGHT END, i.e. at the trailing edge of the last glyph, NOT
//! collapsed to the origin and NOT short of the natural single-line width.
//!
//! POSITIVE-PATH / CORRECTNESS focus: prove the after-last-char synthesis
//! places the trailing caret CORRECTLY. For "abc" shaped at INFINITY (one
//! line, Start aligned), the caret produced by `caret_rect(BytePos(3))`
//! (offset == text_len → the synthesis branch) must land at the RIGHT END of
//! the line: its x must (a) be strictly right of the interior caret at byte 2
//! and of the leading caret at byte 0, AND (b) coincide with the paragraph's
//! natural single-line right extent — `intrinsic_size().width`
//! (= Skia `max_intrinsic_width`). If the branch ever collapsed the trailing
//! caret to 0 or to the last glyph's LEADING edge, x would fall short of the
//! line width and trip assertion (b).
//!
//! SEAM: `crates/openapp-text/src/paragraph.rs:368-387` — the after-last-char
//!   arm of `LaidOutParagraph::caret_rect`:
//!     `byte_offset == text_len` → take the last grapheme's box
//!     (`get_rects_for_range(last_start..text_len, Tight, Tight)`), return a
//!     zero-width caret at `r.right` (the TRAILING edge of the last glyph).
//!   "abc" is pure-ASCII, so `previous_byte_boundary(text, 3) == 2`, the
//!   synthesised box is exactly the cell of 'c', and `r.right` is the line's
//!   right end.
//!
//! ASSERT (meaningful correctness, band-aid-immune):
//!   On "abc" at INFINITY (single line, Start-aligned):
//!     r_last = caret_rect(BytePos(3))   // synthesis branch (offset==len)
//!     r_prev = caret_rect(BytePos(2))   // normal-case leading edge of 'c'
//!     r_zero = caret_rect(BytePos(0))   // leading caret at the left edge
//!     width  = intrinsic_size().width   // natural single-line right extent
//!   (1) r_last.x >= r_prev.x AND r_last.x > r_zero.x — the trailing caret is
//!       at the far right, not collapsed to the origin (the X-position
//!       contract of the synthesis branch).
//!   (2) r_last.x ≈ width (within EPS) — the trailing caret reaches the
//!       LINE'S RIGHT END, not the last glyph's leading edge nor short of the
//!       natural width. This is the load-bearing, DISTINCT observable: it
//!       pins WHERE the synthesis lands (the right end), which an ordering /
//!       positive-span check alone cannot. A regression that returned
//!       `r.left` (leading edge) instead of `r.right`, or collapsed to 0,
//!       would leave r_last.x short of `width` by ~one glyph advance and flip
//!       this RED.
//!
//! EXPECTED (correct behavior): GREEN — after-last-char caret x is at the
//! trailing edge of the last glyph, strictly right of the byte-0 caret, and
//! equal to the line's natural right extent. If it FAILS, that is a NEW RED
//! witness of a bug beyond the known set (do NOT fix / weaken / #[ignore]).
//!
//! EXISTING (do not duplicate):
//!   * `text_layout_engine.rs::caret_rect_after_last_char_is_non_zero_height`
//!     and `::caret_rect_at_line_boundaries` assert only that the
//!     after-last-char caret HEIGHT > 0 and the cross-LINE y ordering — never
//!     its X position.
//!   * `probe_p413_cov_text_caret_x_monotone_within_ltr_line` collects
//!     `caret_rect(i).x` for i in 0..=len and asserts the sequence is
//!     NON-DECREASING with a STRICTLY POSITIVE span (x[len] > x[0]). That
//!     proves ORDERING and that the carets advance — it never asserts that
//!     the LAST caret reaches the line's RIGHT END (x[len] ≈ line width).
//!     This probe adds exactly that absolute-position contract (assertion 2),
//!     which is the point of the after-last-char synthesis branch.
//!   * `probe_p413_cov_text_trailing_whitespace_max_intrinsic_width` reasons
//!     about `max_intrinsic_width` vs trailing WHITESPACE — never relates the
//!     CARET to the line width. (We use "abc" with NO trailing whitespace, so
//!     `intrinsic_size().width` is cleanly the trailing edge of 'c'.)
//!   * `probe_p413_cov_text_caret_rect_empty_paragraph_zero_bar_at_origin`
//!     covers the EMPTY (text_len == 0) arm — a different branch.
//!   No existing test pins the after-last-char caret x to the line's right
//!   end (`intrinsic_size().width`).
//!
//! Caret geometry + `max_intrinsic_width` are produced only by the Skia
//! textlayout path, which is a hard dependency of the crate.
//!
//! CI-host guard: a host font collection that yields zero-advance glyphs
//! (the documented CI fallback) collapses every caret x to 0 and the line
//! width to ~0 — there is no advance to observe. We require a positive
//! interior advance (r_prev.x > r_zero.x) before running the contract; this
//! does NOT mask a real RED — a genuine misplacement with real glyphs still
//! produces positive advance and trips the checks below.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

/// Pure-ASCII single-line run: every byte offset 0..=3 is a grapheme
/// boundary; no trailing whitespace, so `intrinsic_size().width` is cleanly
/// the trailing edge of the last glyph 'c' (== the line's right end).
const TEXT: &str = "abc";

#[test]
fn caret_after_last_char_lands_at_line_right_end() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    // INFINITY width => no wrapping => a single line. Guard the assumption so
    // a surprise multi-line shaping (which would invalidate the right-end
    // claim) is reported, not silently accepted.
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        para.line_count(),
        1,
        "internal: '{TEXT}' at INFINITY must be a SINGLE line for the \
         right-end caret claim to be meaningful; got {} lines",
        para.line_count()
    );

    let len = TEXT.len(); // == 3 (all ASCII)
    let r_zero = para.caret_rect(BytePos(0)); // leading edge, left
    let r_prev = para.caret_rect(BytePos(len - 1)); // leading edge of 'c'
    let r_last = para.caret_rect(BytePos(len)); // == text_len → SYNTHESIS arm
    let width = para.intrinsic_size().width; // natural single-line right extent

    // CI-host guard: with zero-advance glyphs (no real shaping) every x is 0
    // and `width` ~0 — nothing to observe. Skip rather than assert a vacuous
    // truth. A real misplacement with real glyphs still yields advance.
    let interior_advance = r_prev.origin.x - r_zero.origin.x;
    // NaN-safe: skip unless BOTH are strictly greater than 0 (a NaN on either
    // is non-positive here and must take the skip path).
    if !matches!(
        interior_advance.partial_cmp(&0.0),
        Some(std::cmp::Ordering::Greater)
    ) || !matches!(width.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater))
    {
        eprintln!(
            "skip: host produced no caret advance for '{TEXT}' \
             (interior_advance={interior_advance}, width={width}); after-last-char \
             right-end placement cannot be witnessed. x: zero={}, prev={}, last={}",
            r_zero.origin.x, r_prev.origin.x, r_last.origin.x
        );
        return;
    }

    let x_zero = r_zero.origin.x;
    let x_prev = r_prev.origin.x;
    let x_last = r_last.origin.x;

    // --- (1) X-POSITION CONTRACT of the synthesis branch: the trailing caret
    // is at the far right — at-or-right-of the byte-2 leading edge, and
    // STRICTLY right of the byte-0 caret. Rules out a collapse-to-origin. ---
    assert!(
        x_last >= x_prev,
        "after-last-char caret must be at-or-right-of the last glyph's leading \
         edge: caret_rect({len}).x = {x_last} < caret_rect({}).x = {x_prev}. \
         The synthesis branch should use the TRAILING edge (r.right) of the \
         last glyph, never a position left of its own cell.",
        len - 1
    );
    assert!(
        x_last > x_zero,
        "after-last-char caret must be strictly right of the leading caret: \
         caret_rect({len}).x = {x_last} is not > caret_rect(0).x = {x_zero}. \
         The trailing caret collapsed toward the origin (synthesis returned 0 \
         or the line's left edge) instead of the trailing edge of the text."
    );

    // --- (2) RIGHT-END CONTRACT (the load-bearing, distinct observable): the
    // trailing caret coincides with the line's natural right extent. EPS is a
    // small fraction of the per-glyph advance — derived from the SAME engine
    // so it stays font-portable. A regression that returned the last glyph's
    // LEADING edge (r.left) instead of its TRAILING edge (r.right) would land
    // ~one glyph advance short of `width` and exceed EPS. ---
    let glyph_advance = (x_prev - x_zero) / ((len - 1) as f32); // ~one ASCII cell
    let eps = (glyph_advance * 0.25).max(0.5);
    let gap = (width - x_last).abs();
    assert!(
        gap <= eps,
        "after-last-char caret must land at the LINE'S RIGHT END: \
         caret_rect({len}).x = {x_last} vs intrinsic_size().width = {width} \
         (|Δ| = {gap} must be <= eps = {eps}; ~one glyph advance ≈ {glyph_advance}). \
         A gap near a full glyph advance means the trailing caret is at the last \
         glyph's LEADING edge (or short of the line), not its trailing edge — \
         the after-last-char synthesis is NOT placing the caret at the right end."
    );
}
