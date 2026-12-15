//! [fix61][CARET-NEWLINE] RED witness — the END-OF-DOCUMENT caret on a
//! document that ENDS IN '\n' must land on the EMPTY TRAILING LINE, not a
//! full line UP from it.
//!
//! BUG (paragraph.rs, the `byte_offset == text_len` arm of
//! `LaidOutParagraph::caret_rect`):
//!   For a doc ending in '\n', the trailing-char synthesis takes the '\n'
//!   box via `get_rects_for_range(last_start..text_len, Tight, Tight)`.
//!   Skia positions the '\n' box at the END of the line the newline
//!   TERMINATES (the PRECEDING text line), so `r.top` / `r.right` place the
//!   caret a full LINE UP from the empty trailing line. But
//!   `hit_test_paragraph` maps a click on that empty trailing line to byte
//!   `text_len` (its line-metric mapping). => paint<->hit-test DIVERGENCE:
//!   click the empty last line, the caret paints one line higher.
//!
//! FIX (declared file only — crates/openapp-text/src/paragraph.rs): in the
//!   `text_len` arm, when the final byte is '\n' (the paragraph grew a line
//!   past its text-bearing lines), synthesise the caret from
//!   `get_line_metrics().last()` (its `left` x + baseline±ascent/descent),
//!   matching the line-metric mapping `hit_test_paragraph` uses, instead of
//!   the '\n' box top/right. The empty-document (`text_len == 0`) arm is
//!   already correct and is NOT touched by the fix.
//!
//! CONTRACT under test (band-aid-immune): caret_rect(end) and
//! hit_test_paragraph(click on the empty trailing line) must AGREE on the
//! visual line. We observe this purely through the public surface:
//!   * A click at (x≈left, y just above the paragraph's bottom) is on the
//!     EMPTY trailing line; `hit_test_paragraph` returns it to byte
//!     `text_len`.  (sanity — pins which line round-trips to end-of-doc.)
//!   * `caret_rect(BytePos(text_len))`'s VERTICAL BAND
//!     `[top, top+height]` must CONTAIN that same click y. The buggy caret
//!     band is the PRECEDING line, a full line height above, so the click y
//!     (near the paragraph bottom) is NOT in the band -> RED.
//!   * The caret's TOP must be at/below the band of the last TEXT-bearing
//!     caret (one line lower), and its X near the line LEFT (the empty
//!     line starts at the line's left edge).
//!
//! EDGE CASES (tested to the hilt):
//!   * "ab\n"   — the core repro (one trailing newline => empty line 1).
//!   * "a\n\n"  — TWO trailing newlines => caret on the LAST (empty) line 2,
//!                NOT the middle empty line 1 (off-by-one within the fix).
//!   * "x\ny\n" — multi text line + trailing newline => empty line 2.
//!   * "\n"     — a lone newline => caret on the empty line 1 (no text).
//!   * "abc"    — NO trailing newline: the after-last-char caret is
//!                UNCHANGED (single line, at the right end, y on line 0).
//!                Pins NO-REGRESSION to the non-newline end-of-doc caret.
//!
//! Caret geometry + hit-testing are produced ONLY by the Skia textlayout
//! path, a hard dependency of the crate.
//!
//! CI-host guard: a degenerate host font collection that yields zero
//! advance / zero line height collapses every caret to the origin and the
//! paragraph height to ~0 — there is no per-line geometry to observe. Each
//! arm SKIPs (loudly) unless the paragraph reports a strictly positive line
//! height AND a multi-line vertical extent. This does NOT mask a real RED:
//! with real glyphs the trailing-newline misplacement still produces a
//! multi-line paragraph and a caret on the wrong (upper) line.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{hit_test_paragraph, BytePos, TextLayoutEngine, TextStyle};

const FONT_SIZE: f32 = 24.0;

fn engine_style() -> (TextLayoutEngine, TextStyle) {
    (
        TextLayoutEngine::new(),
        TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0)),
    )
}

/// Core assertion shared by every trailing-newline arm: the end-of-document
/// caret lands on the EMPTY trailing line, vertically consistent with a click
/// on that line. `expected_lines` is the shaped line count we require for the
/// arm to be meaningful (it asserts the trailing newline actually grew a line).
fn assert_end_caret_on_trailing_empty_line(text: &str, expected_lines: usize) {
    let (engine, style) = engine_style();
    let para = engine.layout(
        text,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    let line_count = para.line_count();
    let height = para.intrinsic_size().height;

    // CI-host guard: need a real multi-line paragraph with positive height to
    // observe per-line caret placement. Degenerate hosts collapse this.
    if line_count < expected_lines
        || !matches!(height.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater))
        || height < (expected_lines as f32)
    {
        eprintln!(
            "skip[{text:?}]: host produced line_count={line_count} (want {expected_lines}), \
             height={height}; cannot witness trailing-line caret placement."
        );
        return;
    }

    let line_height = height / (line_count as f32);
    // Guard: per-line height must be meaningfully positive for the y-band test.
    if !matches!(
        line_height.partial_cmp(&1.0),
        Some(std::cmp::Ordering::Greater)
    ) {
        eprintln!("skip[{text:?}]: degenerate line_height={line_height}; nothing to witness.");
        return;
    }

    let len = text.len();

    // A click low on the EMPTY trailing line: just above the paragraph's
    // bottom edge, near the left. This y is inside the last (empty) line's
    // vertical band. `hit_test_paragraph` clamps a click within the last
    // line's band to that line's end == end-of-document == byte `len`.
    let click_y = height - (line_height * 0.5);
    let round_trip = hit_test_paragraph(
        &para,
        openapp_geo::space::Point::<openapp_geo::space::Local>::new(1.0, click_y),
    );
    assert_eq!(
        round_trip, len,
        "[{text:?}] sanity: a click on the empty trailing line (x=1, y={click_y}) must \
         hit_test to end-of-document byte {len}, got {round_trip}. (Pins which visual \
         line round-trips to the end caret.)"
    );

    // The end-of-document caret.
    let caret = para.caret_rect(BytePos(len));
    let caret_top = caret.origin.y;
    let caret_bottom = caret.origin.y + caret.size.height;

    // (1) VERTICAL ROUND-TRIP CONTRACT (load-bearing): the caret's vertical
    //     band must CONTAIN the click y that round-tripped to this same offset.
    //     The buggy caret sits on the PRECEDING line (a full line height above),
    //     so click_y (near the paragraph bottom) falls BELOW the caret band.
    assert!(
        caret_top <= click_y && click_y <= caret_bottom,
        "[{text:?}] END caret must paint on the SAME line the click round-trips to: \
         caret_rect({len}) y-band [{caret_top}, {caret_bottom}] must contain the click y \
         {click_y} (line_height={line_height}, height={height}). A band a full line ABOVE \
         means the trailing-newline caret was synthesised from the '\\n' box (end of the \
         line the newline TERMINATES) instead of the empty trailing line's metrics."
    );

    // (2) The caret must be on the LAST line, i.e. its top is at least one line
    //     height below the top text line's caret. Independent of (1), this pins
    //     the OFF-BY-ONE for the multi-trailing-newline arms ("a\n\n").
    let top_line_caret_y = para.caret_rect(BytePos(0)).origin.y; // line 0
    assert!(
        caret_top >= top_line_caret_y + (line_height * 0.5),
        "[{text:?}] END caret top {caret_top} must be at least ~one line below the line-0 \
         caret top {top_line_caret_y} (line_height={line_height}); the end-of-doc caret \
         is not on a trailing line."
    );

    // (3) X near the line LEFT: the empty trailing line starts at the line's
    //     left edge (0.0 for LTR Start-aligned). The buggy '\n'-box caret sat
    //     at the RIGHT edge of the preceding text line (x can be large). We
    //     assert the end caret x is within half a font-size of the left edge,
    //     which the empty-line metric satisfies and a right-edge box does not
    //     (for any line with non-trivial text the right edge is >> 0).
    let caret_x = caret.origin.x;
    assert!(
        caret_x.abs() <= FONT_SIZE * 0.5,
        "[{text:?}] END caret x {caret_x} must be near the empty trailing line's LEFT edge \
         (|x| <= {}); a large x means the caret took the preceding text line's '\\n'-box \
         RIGHT edge instead of the trailing line's left.",
        FONT_SIZE * 0.5
    );
}

#[test]
fn end_caret_one_trailing_newline_lands_on_empty_line() {
    // "ab\n": text-bearing line 0 ("ab"), empty trailing line 1. The core repro.
    assert_end_caret_on_trailing_empty_line("ab\n", 2);
}

#[test]
fn end_caret_two_trailing_newlines_lands_on_last_empty_line() {
    // "a\n\n": line 0 ("a"), empty line 1, empty trailing line 2. End-of-doc
    // (byte 3) is on line 2 — NOT the middle empty line 1.
    assert_end_caret_on_trailing_empty_line("a\n\n", 3);
}

#[test]
fn end_caret_multiline_plus_trailing_newline_lands_on_empty_line() {
    // "x\ny\n": line 0 ("x"), line 1 ("y"), empty trailing line 2.
    assert_end_caret_on_trailing_empty_line("x\ny\n", 3);
}

#[test]
fn end_caret_lone_newline_lands_on_empty_second_line() {
    // "\n": empty line 0, empty trailing line 1. End-of-doc (byte 1) is on
    // line 1. (line-0 caret and end caret are both x≈0, so assertion (3) is
    // trivially satisfied; (1)+(2) carry the line placement.)
    assert_end_caret_on_trailing_empty_line("\n", 2);
}

/// NO-REGRESSION: a doc with NO trailing newline keeps the existing
/// after-last-char caret — at the RIGHT END of the (single) line, on line 0.
/// The fix must not perturb this path.
#[test]
fn end_caret_no_trailing_newline_unchanged_at_line_right_end() {
    let (engine, style) = engine_style();
    let text = "abc";
    let para = engine.layout(
        text,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    assert_eq!(
        para.line_count(),
        1,
        "internal: {text:?} at INFINITY must be a single line"
    );

    let len = text.len();
    let r_zero = para.caret_rect(BytePos(0));
    let r_prev = para.caret_rect(BytePos(len - 1)); // leading edge of 'c'
    let r_last = para.caret_rect(BytePos(len)); // end-of-doc synthesis

    // CI-host guard: need positive interior advance to assert "right end".
    let interior_advance = r_prev.origin.x - r_zero.origin.x;
    if !matches!(
        interior_advance.partial_cmp(&0.0),
        Some(std::cmp::Ordering::Greater)
    ) {
        eprintln!(
            "skip[{text:?}]: no caret advance (interior_advance={interior_advance}); cannot \
             witness right-end placement."
        );
        return;
    }

    // Stays on line 0 (y == line-0 caret y), at the RIGHT end (x > byte-0 x).
    assert!(
        (r_last.origin.y - r_zero.origin.y).abs() <= 0.5,
        "[{text:?}] no-trailing-newline end caret must stay on line 0: y {} vs line-0 y {}",
        r_last.origin.y,
        r_zero.origin.y
    );
    assert!(
        r_last.origin.x > r_zero.origin.x,
        "[{text:?}] no-trailing-newline end caret must remain at the line's RIGHT end: \
         x {} not > byte-0 x {}",
        r_last.origin.x,
        r_zero.origin.x
    );
    assert!(
        r_last.origin.x >= r_prev.origin.x,
        "[{text:?}] no-trailing-newline end caret x {} must be at/right of byte-{}'s x {}",
        r_last.origin.x,
        len - 1,
        r_prev.origin.x
    );
}

/// NO-REGRESSION: the EMPTY-document (text_len == 0) arm is a different,
/// already-correct branch. Pin that the fix does not touch it: a zero-width
/// caret at the origin with one line height.
#[test]
fn end_caret_empty_document_unchanged_zero_bar_at_origin() {
    let (engine, style) = engine_style();
    let para = engine.layout("", &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
    let r = para.caret_rect(BytePos(0));
    assert_eq!(r.origin.x, 0.0, "empty-doc caret x must be at origin");
    assert_eq!(r.origin.y, 0.0, "empty-doc caret y must be at origin");
    assert_eq!(r.size.width, 0.0, "empty-doc caret must be zero-width");
    assert!(
        r.size.height >= 0.0,
        "empty-doc caret height must be non-negative, got {}",
        r.size.height
    );
}
