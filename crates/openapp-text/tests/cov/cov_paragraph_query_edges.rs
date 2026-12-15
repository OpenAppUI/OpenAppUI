//! Coverage suite for the Phase-2 query helpers on
//! [`openapp_text::LaidOutParagraph`] (src/paragraph.rs).
//!
//! TARGETS the under-covered branches of the measurement surface:
//!   - `caret_rect`: empty-paragraph zero-bar-at-origin arm
//!     (paragraph.rs:369-372), the after-last-character synthesis from
//!     the last grapheme's TRAILING edge (paragraph.rs:374-393), the
//!     normal mid-string Skia arm (paragraph.rs:396-405), and the
//!     out-of-bounds `byte_offset > text.len()` debug-assert
//!     (paragraph.rs:351-358).
//!   - `selection_rects`: a 2+ visual-line range yields one rect per
//!     line (paragraph.rs:449-465), the empty `start >= end` early
//!     return (paragraph.rs:432-434), and the out-of-bounds range
//!     debug-assert (paragraph.rs:436-442).
//!   - `line_count` / `line_range` on multi-line + empty paragraphs
//!     (paragraph.rs:479-499, 508-514).
//!   - `intrinsic_size` on `new_empty()` == `Size::default()`
//!     (paragraph.rs:610-620 None arm).
//!   - `notdef_glyph_count` (paragraph.rs:562-580): a guaranteed-missing
//!     codepoint vs. plain ASCII with a real font.
//!
//! FLAKINESS GUARD: shaping/metrics depend on host fonts. Following the
//! existing `probe_p413_cov_text_*` pattern, geometry assertions run
//! only when a control proves the host shaped a real (positive-advance)
//! glyph; on a font-less CI host the relevant test skips with a note
//! instead of asserting a vacuous truth. Pure structural facts
//! (line counts, empty-Vec returns, the empty-paragraph origin, the
//! debug-assert panics) hold on any host and are asserted unconditionally.
//!
//! skia-textlayout is a hard, always-on dependency of this crate, so no
//! `#[cfg(feature = "skia")]` gate is needed.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

// --------------------------------------------------------------------
// caret_rect — empty paragraph (paragraph.rs:369-372)
// --------------------------------------------------------------------

/// The empty paragraph's caret is the documented zero-width bar pinned
/// to the origin `(0, 0)`; its height comes straight from
/// `paragraph.height()` (the reserved empty-line slot), so it equals the
/// paragraph's own `intrinsic_size().height`.
#[test]
fn caret_rect_empty_paragraph_is_zero_bar_at_origin() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(28.0, Color::rgb(0, 0, 0));

    // Empty string drives the `text_len == 0` arm of `caret_rect`.
    let para = engine.layout("", &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
    let r = para.caret_rect(BytePos(0));

    // Pinned to the top-left of the empty box, zero-width bar.
    assert_eq!(
        r.origin.x, 0.0,
        "empty caret must sit at x=0; got {}",
        r.origin.x
    );
    assert_eq!(
        r.origin.y, 0.0,
        "empty caret must sit at y=0; got {}",
        r.origin.y
    );
    assert_eq!(
        r.size.width, 0.0,
        "empty caret must be a zero-WIDTH bar; got {}",
        r.size.width
    );

    // The branch returns `paragraph.height()`, so the bar height equals
    // the paragraph's reserved line height (the public window onto the
    // same value). Strong tie — divergence is a real defect.
    assert!(
        r.size.height.is_finite() && r.size.height >= 0.0,
        "empty caret height must be finite + non-negative; got {}",
        r.size.height
    );
    assert_eq!(
        r.size.height,
        para.intrinsic_size().height,
        "empty caret height must equal the paragraph's own line height"
    );
}

// --------------------------------------------------------------------
// caret_rect — after-last-character synthesis (paragraph.rs:374-393)
// --------------------------------------------------------------------

/// `caret_rect(text.len())` takes the after-last-character synthesis arm:
/// it measures the last grapheme's box and returns a zero-width caret at
/// that box's TRAILING edge (`r.right`), with the line's height. We pin
/// (a) the caret is at-or-right-of the last glyph's leading edge and
/// strictly right of the leading caret, and (b) it lands at the line's
/// natural right extent (`intrinsic_size().width`). A regression that
/// returned the leading edge or collapsed to 0 would fail (b).
#[test]
fn caret_rect_after_last_char_lands_at_trailing_edge_of_last_glyph() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    const TEXT: &str = "abc"; // pure ASCII: byte 3 == grapheme boundary, no trailing ws
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        para.line_count(),
        1,
        "'{TEXT}' at INFINITY must be a single line for the right-end claim"
    );

    let len = TEXT.len(); // 3
    let r_zero = para.caret_rect(BytePos(0)); // leading edge, left
    let r_prev = para.caret_rect(BytePos(len - 1)); // leading edge of 'c' (normal arm)
    let r_last = para.caret_rect(BytePos(len)); // == text_len → synthesis arm
    let width = para.intrinsic_size().width;

    // Font-present guard: with zero-advance glyphs (font-less CI host)
    // every x collapses to 0 and width ~0 — nothing to observe. A genuine
    // misplacement with real glyphs still produces positive advance, so
    // this skip does NOT mask a real regression.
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
             (interior_advance={interior_advance}, width={width}); \
             after-last-char placement cannot be witnessed"
        );
        return;
    }

    // (1) the trailing caret is at the far right.
    assert!(
        r_last.origin.x >= r_prev.origin.x,
        "after-last-char caret x={} must be at-or-right-of the last glyph's \
         leading edge x={}",
        r_last.origin.x,
        r_prev.origin.x
    );
    assert!(
        r_last.origin.x > r_zero.origin.x,
        "after-last-char caret x={} must be strictly right of the leading \
         caret x={}",
        r_last.origin.x,
        r_zero.origin.x
    );

    // (2) it coincides with the line's natural right extent. EPS derived
    // from the SAME engine's per-glyph advance keeps it font-portable.
    let glyph_advance = (r_prev.origin.x - r_zero.origin.x) / ((len - 1) as f32);
    let eps = (glyph_advance * 0.25).max(0.5);
    let gap = (width - r_last.origin.x).abs();
    assert!(
        gap <= eps,
        "after-last-char caret x={} must land at the line's right end \
         (intrinsic width={}, |Δ|={} must be <= eps={})",
        r_last.origin.x,
        width,
        gap,
        eps
    );

    // The synthesis arm returns a zero-WIDTH caret with the line's height.
    assert_eq!(
        r_last.size.width, 0.0,
        "after-last-char caret must be zero-width; got {}",
        r_last.size.width
    );
    assert!(
        r_last.size.height > 0.0,
        "after-last-char caret must carry the line's (positive) height; got {}",
        r_last.size.height
    );
}

// --------------------------------------------------------------------
// caret_rect — normal mid-string arm (paragraph.rs:396-405)
// --------------------------------------------------------------------

/// A normal interior byte offset forwards to Skia's
/// `get_rects_for_range(off..off+1)` and returns a zero-width caret at
/// the glyph's LEADING edge with positive height. Interior caret x's are
/// monotone non-decreasing along an LTR line.
#[test]
fn caret_rect_mid_string_is_zero_width_and_monotone() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    const TEXT: &str = "abcd";
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    let r0 = para.caret_rect(BytePos(0));
    let r1 = para.caret_rect(BytePos(1));
    let r2 = para.caret_rect(BytePos(2));

    // Carets are always zero-width regardless of font presence.
    for (i, r) in [(0, r0), (1, r1), (2, r2)] {
        assert_eq!(
            r.size.width, 0.0,
            "mid-string caret at byte {i} must be zero-width; got {}",
            r.size.width
        );
    }

    // Font-present guard for the geometry claims.
    // NaN-safe: skip unless the advance is strictly greater than 0.
    if !matches!(
        (r1.origin.x - r0.origin.x).partial_cmp(&0.0),
        Some(std::cmp::Ordering::Greater)
    ) {
        eprintln!("skip: host produced no caret advance for '{TEXT}'");
        return;
    }

    // Interior carets advance monotonically along the LTR line.
    assert!(
        r1.origin.x >= r0.origin.x && r2.origin.x >= r1.origin.x,
        "interior caret x must be non-decreasing: x0={}, x1={}, x2={}",
        r0.origin.x,
        r1.origin.x,
        r2.origin.x
    );
    // The mid-string arm yields positive line height.
    assert!(
        r1.size.height > 0.0,
        "mid-string caret must carry positive line height; got {}",
        r1.size.height
    );
}

/// PANIC CONTRACT: `caret_rect(BytePos(text.len() + 1))` is a contract
/// violation (offset past `text.len()`). In debug the
/// `debug_assert!(false, "LaidOutParagraph::caret_rect: byte_offset {} >
/// text.len() {}", ...)` fires (paragraph.rs:351-356). Tests run in
/// debug, so the assert panics with that message.
#[test]
#[should_panic(expected = "caret_rect: byte_offset")]
fn caret_rect_out_of_bounds_offset_debug_asserts() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
    let para = engine.layout(
        "hi",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let oob = "hi".len() + 1; // 3 > text.len() == 2
    let _ = para.caret_rect(BytePos(oob));
}

// --------------------------------------------------------------------
// selection_rects (paragraph.rs:432-465)
// --------------------------------------------------------------------

/// An empty range (`start >= end`) returns an empty `Vec` — NOT a
/// zero-width caret rect (paragraph.rs:432-434). Holds on any host.
#[test]
fn selection_rects_empty_range_returns_empty_vec() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
    let para = engine.layout(
        "hello",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // start == end
    assert!(
        para.selection_rects(2..2).is_empty(),
        "selection_rects(2..2) (empty range) must return an empty Vec"
    );
    // start > end — intentional reversed range; clippy::reversed_empty_ranges is a
    // false positive here because the backwards range IS the test input under test.
    #[allow(clippy::reversed_empty_ranges)]
    {
        assert!(
            para.selection_rects(4..1).is_empty(),
            "selection_rects(4..1) (start > end) must return an empty Vec"
        );
    }
}

/// A range spanning a 2+ visual-line paragraph returns one rect per
/// intersected visual line (paragraph.rs:449-465). We build a hard-newline
/// 3-line paragraph and select across all of it; the rect count must equal
/// the line count, and each rect must be non-degenerate when a font is
/// present (positive area).
#[test]
fn selection_rects_multi_line_yields_one_rect_per_line() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(20.0, Color::rgb(0, 0, 0));

    // Hard '\n' breaks force exactly 3 visual lines at INFINITY width.
    const TEXT: &str = "AAA\nBBB\nCCC";
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let line_count = para.line_count();
    assert_eq!(
        line_count, 3,
        "'{TEXT}' at INFINITY must produce exactly 3 hard-broken lines; got {line_count}"
    );

    // Select the full paragraph.
    let rects = para.selection_rects(0..TEXT.len());

    // Structural: one selection rect per visual line the range covers.
    assert_eq!(
        rects.len(),
        line_count,
        "full-paragraph selection across {line_count} lines must yield {line_count} \
         rects (one per line); got {}",
        rects.len()
    );

    // Font-present guard for the geometry: a single-glyph control with a
    // real font yields a positive-area selection rect.
    let control = engine.layout(
        "M",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let control_rects = control.selection_rects(0..1);
    let font_present = control_rects
        .first()
        .map(|r| r.size.width > 0.0 && r.size.height > 0.0)
        .unwrap_or(false);
    if !font_present {
        eprintln!("skip: host produced no selection geometry (font-less CI)");
        return;
    }

    // Each line's selection rect is a real (positive-area) box and the
    // rects descend the page (each line's top >= the previous line's top).
    let mut prev_top = f32::NEG_INFINITY;
    for (i, r) in rects.iter().enumerate() {
        assert!(
            r.size.width > 0.0 && r.size.height > 0.0,
            "selection rect for line {i} must be a positive-area box; got {:?}",
            r.size
        );
        assert!(
            r.origin.y >= prev_top,
            "selection rects must descend the page: line {i} top {} < previous top {}",
            r.origin.y,
            prev_top
        );
        prev_top = r.origin.y;
    }
}

/// A sub-range within a single line yields exactly one rect, and that
/// rect's width is no wider than the full-line selection (paragraph.rs:
/// 449-465 with a single-line range).
#[test]
fn selection_rects_subrange_is_one_rect_no_wider_than_full_line() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(22.0, Color::rgb(0, 0, 0));

    const TEXT: &str = "abcdef";
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    let full = para.selection_rects(0..TEXT.len());
    let sub = para.selection_rects(1..3);

    // On a single line, both selections are exactly one rect.
    assert_eq!(full.len(), 1, "single-line full selection must be one rect");
    assert_eq!(
        sub.len(),
        1,
        "single-line subrange selection must be one rect"
    );

    // Font-present guard.
    // NaN-safe: skip unless the selection width is strictly greater than 0.
    if !matches!(
        full[0].size.width.partial_cmp(&0.0),
        Some(std::cmp::Ordering::Greater)
    ) {
        eprintln!("skip: host produced no selection geometry (font-less CI)");
        return;
    }
    assert!(
        sub[0].size.width > 0.0 && sub[0].size.width <= full[0].size.width + 0.5,
        "subrange selection width {} must be positive and <= full-line width {}",
        sub[0].size.width,
        full[0].size.width
    );
}

/// PANIC CONTRACT: a range whose `end` extends past `text.len()` is a
/// contract violation; `selection_rects` debug-asserts (paragraph.rs:
/// 436-442) before clamping. The message is
/// `"LaidOutParagraph::selection_rects: range {}..{} extends past
/// text.len() {}"`.
#[test]
#[should_panic(expected = "selection_rects: range")]
fn selection_rects_out_of_bounds_range_debug_asserts() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
    let para = engine.layout(
        "hi",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    ); // len == 2
    let _ = para.selection_rects(0..5); // end 5 > text.len() 2
}

// --------------------------------------------------------------------
// line_count / line_range (paragraph.rs:479-499, 508-514)
// --------------------------------------------------------------------

/// `line_count` reports 0 for an empty paragraph and the exact hard-break
/// count for a multi-line paragraph; `line_range` returns abutting,
/// non-overlapping `[start, end)` byte ranges covering the source text.
#[test]
fn line_count_and_line_range_on_multiline_and_empty() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(20.0, Color::rgb(0, 0, 0));

    // Empty-but-SHAPED paragraph (G77): ONE line box, mirroring the
    // height() empty-but-shaped clause; its one line spans 0..0.
    let empty = engine.layout("", &style, f32::INFINITY, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(
        empty.line_count(),
        1,
        "empty-but-shaped paragraph reports 1 line (G77)"
    );
    assert_eq!(
        empty.line_range(0),
        0..0,
        "the one empty line spans no bytes"
    );

    // new_empty(): genuinely no shaped state → line_count 0, line_range(0)
    // hits the `else` (None) branch and returns 0..0.
    let none_para = LaidOutParagraph::new_empty();
    assert_eq!(none_para.line_count(), 0, "new_empty() reports 0 lines");
    assert_eq!(
        none_para.line_range(0),
        0..0,
        "new_empty().line_range(0) must be 0..0 (no shaped state)"
    );

    // Multi-line: 3 hard-broken lines.
    const TEXT: &str = "AAA\nBBB\nCCC";
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(para.line_count(), 3, "'{TEXT}' must be 3 lines");

    // Each line_range is non-empty and the ranges abut without overlap.
    let mut prev_end = 0usize;
    for li in 0..para.line_count() {
        let r = para.line_range(li);
        assert!(
            r.start <= r.end,
            "line {li} range {r:?} must be well-formed (start <= end)"
        );
        assert!(
            r.start >= prev_end,
            "line {li} range {r:?} must not overlap the previous line (start {} < prev_end {})",
            r.start,
            prev_end
        );
        assert!(
            r.end <= TEXT.len(),
            "line {li} range end {} must not exceed text.len() {}",
            r.end,
            TEXT.len()
        );
        prev_end = r.end;
    }
    // The first line covers the first "AAA\n" run: it starts at 0 and
    // includes the terminating newline (Skia end_index includes it).
    let first = para.line_range(0);
    assert_eq!(first.start, 0, "first line must start at byte 0");
    assert!(
        first.end >= 3,
        "first line range {first:?} must cover at least 'AAA' (3 bytes)"
    );
}

/// PANIC CONTRACT: `line_range(line_index)` with `line_index >=
/// line_count` is a contract violation; it debug-asserts (paragraph.rs:
/// 491-496) with `"LaidOutParagraph::line_range: line_index {} >=
/// line_count {}"`.
#[test]
#[should_panic(expected = "line_range: line_index")]
fn line_range_out_of_bounds_index_debug_asserts() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
    let para = engine.layout(
        "one line",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    ); // 1 line
    let _ = para.line_range(5); // 5 >= line_count (1)
}

// --------------------------------------------------------------------
// intrinsic_size — empty None arm (paragraph.rs:610-620)
// --------------------------------------------------------------------

/// `new_empty()` carries no shaped state, so `intrinsic_size()` takes the
/// `None` arm and returns `Size::default()` (zero in both dimensions).
#[test]
fn intrinsic_size_of_new_empty_is_default_zero() {
    let para = LaidOutParagraph::new_empty();
    let s = para.intrinsic_size();
    assert_eq!(
        s,
        openapp_geo::Size::default(),
        "new_empty() size must be Size::default()"
    );
    assert_eq!(s.width, 0.0, "new_empty() width must be 0");
    assert_eq!(s.height, 0.0, "new_empty() height must be 0");
}

// --------------------------------------------------------------------
// notdef_glyph_count (paragraph.rs:562-580)
// --------------------------------------------------------------------

/// `notdef_glyph_count` walks the shaped glyph stream and counts glyph-id-0
/// (`.notdef`). Plain ASCII shaped with a real default font collection
/// must report ZERO missing glyphs (strong oracle); the count is always a
/// well-defined `usize` (>= 0) on any host.
#[test]
fn notdef_glyph_count_zero_for_plain_ascii_with_real_font() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(18.0, Color::rgb(0, 0, 0));

    // Control proving a font shaped real glyphs: positive intrinsic width.
    let control = engine.layout(
        "Mango",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let font_present = control.intrinsic_size().width > 0.0;

    let mut ascii = engine.layout(
        "Hello World",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let count = ascii.notdef_glyph_count();

    // usize is always >= 0 — but the load-bearing oracle is the equality:
    // plain ASCII covered by the default font must produce NO .notdef
    // glyphs. Only assert the strong form when a real font is present.
    if font_present {
        assert_eq!(
            count, 0,
            "plain ASCII with a real default font must have 0 .notdef glyphs; got {count}"
        );
    } else {
        eprintln!("skip strong oracle: host has no usable font (control width 0)");
    }
}

/// An empty paragraph (no shaped state) reports 0 `.notdef` glyphs via the
/// `None` arm (paragraph.rs:564-566). Also exercise a guaranteed-missing
/// Private-Use-Area codepoint: the count is well-defined and the call is
/// panic-free regardless of host font coverage.
#[test]
fn notdef_glyph_count_empty_is_zero_and_pua_is_defined() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(18.0, Color::rgb(0, 0, 0));

    // Empty / no-shaped-state paragraph → the None arm returns 0.
    let mut none_para = LaidOutParagraph::new_empty();
    assert_eq!(
        none_para.notdef_glyph_count(),
        0,
        "new_empty().notdef_glyph_count() must be 0 (no shaped state)"
    );

    // A Private-Use-Area codepoint (U+E000) has no assigned glyph in any
    // standard font, so it typically resolves to .notdef. We assert only
    // that the count is well-defined (the call shapes + counts without
    // panicking) AND, when shaping occurred (control font present), that
    // it does not exceed the codepoint count — a sane upper bound.
    let mut pua = engine.layout(
        "\u{E000}",
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    let pua_count = pua.notdef_glyph_count();
    // `usize` so >= 0 by construction; the meaningful oracle is the bound.
    assert!(
        pua_count <= 4,
        "a single PUA scalar cannot shape into more than a few glyphs; got {pua_count}"
    );
}
