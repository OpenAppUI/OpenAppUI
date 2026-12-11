//! COVERAGE [text/hit_test] — exercise the *clamp + fallback* arms of the
//! free function `openapp_text::hit_test_paragraph` (the always-clamping
//! wrapper around `LaidOutParagraph::hit_test`, src/hit_test.rs).
//!
//! `hit_test_paragraph` never returns `None`: every out-of-bounds point is
//! snapped to the nearest valid byte offset. The existing suite covers the
//! easy arms (far-above-left -> 0, far-below-right -> text.len(),
//! single-line in-band-x left/right -> line start/end). This file drives the
//! UNCOVERED arms of src/hit_test.rs:
//!
//!   * 38              — the inside-bounds early return (`Some(offset)`):
//!                        a genuine in-bounds hit forwards through unchanged.
//!   * 64-69           — the explicit y<0 / y>height vertical clamps, on a
//!                        SHAPED multi-line paragraph (not the empty-para
//!                        path), reached after `hit_test` returns None.
//!   * 81-87           — left-of-line -> snap(start_index), right-of-line ->
//!                        snap(end_index), on a MULTI-LINE paragraph so the
//!                        covering line's start/end are NOT 0/text.len().
//!   * 55-59           — the UTF-8 char-boundary snap-back closure: when a
//!                        clamp lands on a line whose start/end index could
//!                        sit mid-scalar, the returned offset is walked back
//!                        to a valid char boundary. Driven with multibyte
//!                        text ("café\nnaïve\n日本語"); we assert every
//!                        returned offset `is_char_boundary`.
//!   * 92-103          — the inter-line GAP fallback: a y in [0,height] that
//!                        no line band covers -> nearest-baseline `min_by`,
//!                        then left/right clamp. We discover a real gap y by
//!                        scanning (the method form rejects it as None while
//!                        it is NOT above/below) and assert the free fn still
//!                        returns a valid boundary offset.
//!   * 108-111         — the final y-only fallback for a paragraph with NO
//!                        shaped Skia paragraph (LaidOutParagraph::new_empty):
//!                        y<0 -> 0, y>=0 -> text.len() (== 0 here).
//!
//! FLAKINESS GUARD (mirrors probe_p413_cov_text_*): shaping/metrics depend
//! on host fonts. Before asserting real geometry we shape a CONTROL and skip
//! the geometry-dependent assertions when the host produced a zero-advance /
//! zero-width line (the documented fontless-CI fallback). A genuine
//! regression with real glyphs still trips every check. The empty-paragraph
//! arm (108-111) and the "every returned offset is a char boundary"
//! invariant need NO font and always run.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{hit_test_paragraph, BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// Shape `text` at the given wrap width and return the paragraph.
fn shape(text: &str, width: f32) -> LaidOutParagraph {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(18.0, Color::rgb(0, 0, 0));
    engine.layout(text, &style, width, openapp_geo::LayoutDirection::Ltr)
}

/// True when the host produced real glyph advances for `para` (a system
/// font is present). We probe the first-byte caret height + the paragraph's
/// intrinsic width: a fontless host collapses both toward zero.
fn host_has_real_font(para: &LaidOutParagraph) -> bool {
    let w = para.intrinsic_size().width;
    let h = para.caret_rect(BytePos(0)).size.height;
    w > 0.0 && h > 0.0
}

// ---------------------------------------------------------------------------
// 38 + 64-69: inside-bounds passthrough, and the explicit vertical clamps on
// a SHAPED multi-line paragraph (reached after hit_test returns None).
// ---------------------------------------------------------------------------

#[test]
fn clamp_above_and_below_a_shaped_multiline_paragraph() {
    // Two hard newlines => three logical lines, all shaped by Skia.
    let text = "alpha\nbeta\ngamma";
    let para = shape(text, f32::INFINITY);
    assert_eq!(
        para.line_count(),
        3,
        "internal: hard-newline text must shape to 3 lines; got {}",
        para.line_count()
    );

    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host, no shaped geometry to clamp against");
        return;
    }

    let height = para.intrinsic_size().height;
    assert!(height > 0.0, "shaped paragraph must have positive height");

    // --- 38 (inside-bounds passthrough): a point squarely inside the first
    // line's vertical band at a small positive x must return a real offset,
    // forwarding `hit_test`'s Some(_) through unchanged (NOT clamped). ---
    let first = para.caret_rect(BytePos(0));
    let mid_y_line0 = first.origin.y + first.size.height / 2.0;
    let inside = hit_test_paragraph(&para, openapp_geo::space::Point::new(1.0, mid_y_line0));
    assert!(
        text.is_char_boundary(inside),
        "inside-bounds hit must return a char boundary; got {inside}"
    );
    assert!(
        inside < text.len(),
        "an inside hit on the FIRST line near its left edge must land before \
         the document end (offset {inside} of {}); the passthrough returned a \
         clamped/end offset instead of the in-line position",
        text.len()
    );

    // --- 64-65: y strictly above the paragraph -> byte 0. The point is at an
    // in-band x but y = -10 (< 0), so hit_test returns None and the explicit
    // `if local_point.y < 0.0 { return 0; }` arm fires. ---
    let above = hit_test_paragraph(&para, openapp_geo::space::Point::new(1.0, -10.0));
    assert_eq!(
        above, 0,
        "point above a shaped paragraph (y=-10) must clamp to byte 0; got {above}"
    );

    // --- 67-68: y strictly below the paragraph -> text.len(). ---
    let below = hit_test_paragraph(&para, openapp_geo::space::Point::new(1.0, height + 10.0));
    assert_eq!(
        below,
        text.len(),
        "point below a shaped paragraph (y=height+10) must clamp to text.len() \
         {}; got {below}",
        text.len()
    );
}

// ---------------------------------------------------------------------------
// 81-87: left-of-line -> snap(start_index), right-of-line -> snap(end_index)
// on a MULTI-LINE paragraph, so the covering line's start/end are an
// INTERIOR document offset (not 0 / text.len()). This is what distinguishes
// the per-line clamp from the global vertical fallback.
// ---------------------------------------------------------------------------

#[test]
fn clamp_left_and_right_of_a_middle_line() {
    let text = "alpha\nbeta\ngamma";
    let para = shape(text, f32::INFINITY);
    assert_eq!(para.line_count(), 3, "internal: expected 3 lines");

    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host, line geometry not observable");
        return;
    }

    // Byte offsets: "alpha"=0..5, '\n'=5, "beta"=6..10, '\n'=10,
    // "gamma"=11..16. The MIDDLE line ("beta") spans bytes 6..=10.
    let beta_start = 6usize; // 'b'
    let line_range = para.line_range(1);
    assert_eq!(
        line_range.start, beta_start,
        "internal: middle line must start at the 'b' of beta; got {:?}",
        line_range
    );

    // Pick a y inside the MIDDLE line via the caret at its first byte.
    let beta_caret = para.caret_rect(BytePos(beta_start));
    let mid_y = beta_caret.origin.y + beta_caret.size.height / 2.0;

    // Control: an in-line hit on the middle line must succeed (proves mid_y is
    // genuinely in-band, so the clamps below run through the per-line arms,
    // not the vertical fallback).
    let line_w = para.intrinsic_size().width; // widest line >= beta's width
    let control = para.hit_test(openapp_geo::space::Point::new(1.0, mid_y));
    if control.is_none() {
        eprintln!("skip: middle line shaped to zero width on this host");
        return;
    }

    // --- 81-82: far LEFT of the middle line -> that line's start_index. For a
    // single-style LTR line, start_index == the line's first byte (beta_start),
    // which is an INTERIOR offset, distinguishing 81-82 from the y<0 -> 0 arm. ---
    let clamp_left = hit_test_paragraph(&para, openapp_geo::space::Point::new(-50.0, mid_y));
    assert!(
        text.is_char_boundary(clamp_left),
        "left clamp must return a char boundary; got {clamp_left}"
    );
    assert_eq!(
        clamp_left, beta_start,
        "left-of-middle-line clamp must snap to the line START (byte {beta_start}, \
         the 'b' of beta), NOT the document start 0 nor an end offset; got {clamp_left}"
    );

    // --- 86: far RIGHT of the middle line -> that line's end_index. beta's
    // line end is one-past its last byte. It must be strictly greater than the
    // line start and strictly less than text.len() (gamma follows), proving
    // this is the per-line end clamp, not the y>height -> text.len() arm. ---
    let clamp_right =
        hit_test_paragraph(&para, openapp_geo::space::Point::new(line_w + 100.0, mid_y));
    assert!(
        text.is_char_boundary(clamp_right),
        "right clamp must return a char boundary; got {clamp_right}"
    );
    assert!(
        clamp_right > beta_start,
        "right-of-middle-line clamp must land AFTER the line start {beta_start}; \
         got {clamp_right}"
    );
    assert!(
        clamp_right < text.len(),
        "right-of-MIDDLE-line clamp must land before the document end {} (the \
         'gamma' line still follows), proving a per-line end clamp rather than \
         the below-paragraph text.len() fallback; got {clamp_right}",
        text.len()
    );
    // The middle line's end is one past beta's last byte ('a' at index 9),
    // i.e. byte 10 (the trailing '\n' boundary). Anchor the exact value so a
    // regression that returned the WRONG line's end flips this.
    assert!(
        clamp_right <= 10,
        "middle-line end clamp must not exceed beta's end boundary (<=10); got {clamp_right}"
    );
}

// ---------------------------------------------------------------------------
// 55-59: UTF-8 char-boundary snap-back closure. Driven with multibyte text so
// any line start/end index that could land mid-scalar is walked back to a
// valid boundary. We probe ALL clamp arms (above, below, left, right on each
// line) and assert every returned offset is a char boundary AND is one of the
// text's actual scalar boundaries.
// ---------------------------------------------------------------------------

#[test]
fn every_clamped_offset_is_a_char_boundary_multibyte() {
    // "café" (é = 2 bytes), "naïve" (ï = 2 bytes), "日本語" (3 bytes each).
    let text = "café\nnaïve\n日本語";
    let para = shape(text, f32::INFINITY);
    assert_eq!(
        para.line_count(),
        3,
        "internal: multibyte hard-newline text must shape to 3 lines; got {}",
        para.line_count()
    );

    // The boundary invariant holds regardless of host font (it is a property
    // of the snap closure, not of advances), so it always runs.
    let height = para.intrinsic_size().height.max(1.0);
    let line_w = para.intrinsic_size().width.max(1.0);

    // Sample a y inside each line (plus the global above/below) and clamp far
    // left and far right of each. Every returned offset must be a valid char
    // boundary AND not split a multibyte scalar.
    let mut ys = vec![-5.0f32, height + 5.0];
    for line in 0..para.line_count() {
        let r = para.line_range(line);
        let c = para.caret_rect(BytePos(r.start));
        ys.push(c.origin.y + c.size.height / 2.0);
    }

    let xs = [-100.0f32, -1.0, 0.5, line_w + 100.0];
    for &y in &ys {
        for &x in &xs {
            let off = hit_test_paragraph(&para, openapp_geo::space::Point::new(x, y));
            assert!(
                off <= text.len(),
                "clamped offset {off} out of range for text.len()={} at (x={x}, y={y})",
                text.len()
            );
            assert!(
                text.is_char_boundary(off),
                "hit_test_paragraph returned offset {off} at (x={x}, y={y}) that \
                 splits a multibyte scalar in {text:?}; the 55-59 snap-back \
                 closure must walk every clamp back to a valid char boundary"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 92-103: inter-line GAP fallback. A y in [0,height] covered by NO line band
// reaches the nearest-baseline `min_by` arm. We DISCOVER a gap y empirically:
// the method-form `hit_test` returns None for it (no line band covers it)
// while it is strictly inside [0,height] (so it is not the y<0/y>height
// path). Then the free fn must still return a valid boundary offset.
// ---------------------------------------------------------------------------

#[test]
fn gap_between_lines_falls_back_to_nearest_baseline() {
    let text = "alpha\nbeta\ngamma";
    let para = shape(text, f32::INFINITY);
    assert_eq!(para.line_count(), 3, "internal: expected 3 lines");

    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host, no line bands to find a gap between");
        return;
    }

    let height = para.intrinsic_size().height;
    let line_w = para.intrinsic_size().width.max(1.0);
    // In-band x so a None result is driven by the vertical gap, not the
    // horizontal guard.
    let probe_x = line_w / 2.0;

    // Scan y across the interior of the paragraph for a value the method form
    // rejects (None) — that y sits in an inter-line gap (or a sub-band the
    // line metric does not cover). Step finely.
    let steps = 400;
    let mut gap_y: Option<f32> = None;
    for i in 1..steps {
        let y = height * (i as f32) / (steps as f32);
        if para
            .hit_test(openapp_geo::space::Point::new(probe_x, y))
            .is_none()
        {
            // y is strictly inside (0, height) yet uncovered by any line band.
            gap_y = Some(y);
            break;
        }
    }

    let Some(y) = gap_y else {
        // No inter-line gap on this host's metrics (lines are contiguous).
        // The 92-103 arm is genuinely unreachable here; skip rather than
        // assert a vacuous truth.
        eprintln!(
            "skip: host line metrics are contiguous (no inter-line gap in \
             [0,{height}]); the nearest-baseline fallback is not reachable"
        );
        return;
    };

    // The free function must NOT leave this point unresolved: it forwards into
    // the nearest-baseline min_by fallback and returns a clamped, valid offset.
    let off = hit_test_paragraph(&para, openapp_geo::space::Point::new(probe_x, y));
    assert!(
        off <= text.len(),
        "gap-fallback offset {off} out of range (text.len()={})",
        text.len()
    );
    assert!(
        text.is_char_boundary(off),
        "gap-fallback offset {off} (gap y={y}) must be a valid char boundary"
    );

    // probe_x is roughly mid-line, so the nearest line's RIGHT (end) clamp
    // fires (x >= line_left). The offset must therefore be a non-zero line
    // end, i.e. strictly inside the document for a top/middle nearest line, or
    // text.len() if the nearest baseline is the LAST line. Either way it is a
    // line boundary, never split. Pin that it is one of the line ends.
    let line_ends: Vec<usize> = (0..para.line_count())
        .map(|l| para.line_range(l).end)
        .chain(core::iter::once(text.len()))
        .collect();
    assert!(
        line_ends.contains(&off),
        "gap-fallback (mid-line x) must clamp to a LINE END; got {off}, expected \
         one of {line_ends:?}"
    );
}

// ---------------------------------------------------------------------------
// 108-111: final y-only fallback for a paragraph with NO shaped Skia
// paragraph. `LaidOutParagraph::new_empty()` has `skia_paragraph == None`, so
// the whole 62-103 block is skipped and execution reaches the closing
// `if local_point.y < 0.0 { 0 } else { text_len }`. text.len() == 0 here, so
// BOTH arms are observable: y<0 -> 0, y>=0 -> 0 (== len). Needs no font.
// ---------------------------------------------------------------------------

#[test]
fn empty_paragraph_uses_y_only_fallback() {
    let para = LaidOutParagraph::new_empty();
    assert_eq!(
        para.line_count(),
        0,
        "internal: new_empty paragraph reports zero lines"
    );

    // y < 0 -> first arm -> 0.
    let above = hit_test_paragraph(&para, openapp_geo::space::Point::new(0.0, -1.0));
    assert_eq!(
        above, 0,
        "empty-paragraph y<0 fallback must return 0; got {above}"
    );
    // x off to one side must not change the y-only decision.
    let above_right = hit_test_paragraph(&para, openapp_geo::space::Point::new(999.0, -50.0));
    assert_eq!(
        above_right, 0,
        "empty-paragraph y<0 fallback ignores x; got {above_right}"
    );

    // y >= 0 -> else arm -> text_len, which is 0 for an empty paragraph.
    let below = hit_test_paragraph(&para, openapp_geo::space::Point::new(0.0, 100.0));
    assert_eq!(
        below, 0,
        "empty-paragraph y>=0 fallback must return text.len()==0; got {below}"
    );
    let at_origin = hit_test_paragraph(&para, openapp_geo::space::Point::new(0.0, 0.0));
    assert_eq!(
        at_origin, 0,
        "empty-paragraph at origin (y=0, else arm) must return 0; got {at_origin}"
    );
}
