//! Free-function hit-testing entry point.
//!
//! Wraps [`crate::LaidOutParagraph::hit_test`] with the always-clamping
//! caller convention.

extern crate alloc;

use crate::caret::{Affinity, BytePos};
use crate::paragraph::LaidOutParagraph;
use openapp_geo::space::{Local, Point as SpacePoint};
type Point = SpacePoint<Local>;

/// **Hit-test a paragraph to a PLACED caret**: the offset
/// [`hit_test_paragraph`] answers and which of its two places the click is
/// nearer — so at a direction boundary or a soft wrap the caret stands where
/// the user clicked.
///
/// The candidates are the answered offset at either affinity and, on a
/// soft-wrapped row, that row's end standing on the row (Upstream — a click
/// past or near a wrapped line's end stays on that line). Each affinity is
/// normalised ([`LaidOutParagraph::placed_affinity`]); the candidate whose
/// caret stands nearest the click wins — on the click's row first, then by x
/// — and a tie keeps the Downstream answer.
pub fn hit_test_paragraph_placed(
    laid_out: &LaidOutParagraph,
    local_point: Point,
) -> (usize, Affinity) {
    // w5-141b2 — a point ON a row answers its nearest caret stop already
    // placed (every offset entered at both of its places): that winner is
    // the candidate, its affinity kept. Beside / off the rows the offset is
    // still placed here, and so is
    // the synthetic table's glyph-half answer (it arrives Downstream; its
    // Upstream twin is a candidate — on a row the twin was already in the
    // search, so it never beats the winner there).
    let mut candidates = match laid_out.hit_test_placed(local_point) {
        Some(winner) => alloc::vec![winner, (winner.0, Affinity::Upstream)],
        None => {
            let b = hit_test_paragraph(laid_out, local_point);
            alloc::vec![(b, Affinity::Downstream), (b, Affinity::Upstream)]
        }
    };
    let b = candidates[0].0;
    if let Some(i) = laid_out.row_at_y(local_point.y) {
        let row = &laid_out.rows()[i];
        let soft_wrapped = row.range.end < laid_out.text.len()
            && !laid_out.text[row.range.clone()].ends_with(crate::is_hard_break);
        if soft_wrapped {
            candidates.push((row.range.end, Affinity::Upstream));
        }
    }
    let distance = |&(b, affinity): &(usize, Affinity)| -> (f32, f32) {
        let r = laid_out.caret_rect_at(BytePos(b), affinity);
        let (top, bottom) = (r.origin.y, r.origin.y + r.size.height);
        let dy = if local_point.y < top {
            top - local_point.y
        } else if local_point.y > bottom {
            local_point.y - bottom
        } else {
            0.0
        };
        (dy, (local_point.x - r.origin.x).abs())
    };
    candidates
        .into_iter()
        .map(|(b, affinity)| (b, laid_out.placed_affinity(BytePos(b), affinity)))
        .min_by(|p, q| {
            let (a, b) = (distance(p), distance(q));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .unwrap_or((b, Affinity::Downstream))
}

/// Hit-test a paragraph at the given local point, **always returning a
/// valid byte offset**.
///
/// Wraps [`LaidOutParagraph::hit_test`]: where the method-form returns
/// `None` for outside-the-bounds points, this free function clamps to
/// the nearest valid offset:
///
/// - `point.y < 0.0` (above the paragraph) → byte `0` (paragraph start).
/// - `point.y > paragraph.height` (below the paragraph) → byte
///   `text.len()` (paragraph end).
/// - `point.x < line.left` (to the left of a line within bounds) →
///   that line's start.
/// - `point.x > line.left + line.width` (to the right of a line within
///   bounds) → that line's end (one past the last byte on the line).
///
/// Clamping means pointer drags off the side of a paragraph still produce
/// a meaningful caret position.
///
/// For callers that need to distinguish "outside" from "inside",
/// invoke [`LaidOutParagraph::hit_test`] directly.
///
/// # Reachability
///
/// Production callers: the `TextField` and `TextArea` mouse-click handlers
/// (caret placement on click).
/// ```compile_fail
/// use openapp_geo::space::{Window, Point};
/// fn window_is_not_paragraph_local(paragraph: &openapp_text::LaidOutParagraph) {
///     openapp_text::hit_test_paragraph(paragraph, Point::<Window>::new(3.0, 4.0));
/// }
/// ```
pub fn hit_test_paragraph(laid_out: &LaidOutParagraph, local_point: Point) -> usize {
    // `LaidOutParagraph::hit_test` already snaps its result to a valid
    // UTF-8 char boundary, so an inside-the-bounds hit forwards safely.
    if let Some(offset) = laid_out.hit_test(local_point) {
        return offset;
    }

    // Outside the paragraph — clamp.
    let text_len = laid_out.text.len();
    if laid_out.has_shape() {
        if local_point.y < 0.0 {
            return 0;
        }
        if local_point.y > laid_out.height() {
            return text_len;
        }
        // Card `w5-152`: the row the point is in (or the nearest, in a gap
        // between bands), from the paragraph's one row partition.
        if let Some(i) = laid_out.row_at_y(local_point.y) {
            let row = &laid_out.rows()[i];
            let on_row = Point::new(local_point.x, row.top + row.height * 0.5);
            // Card `w5-141`: beside the row, its edge by direction.
            if let Some(b) = beside_the_line(laid_out, row, on_row) {
                return b;
            }
            let left = row.ink.map_or(row.left, |(l, _)| l.min(row.left));
            if local_point.x < left {
                return row.range.start;
            }
            // To the right of the row: its content end — never past a newline
            // (origin/main's `snap_end` clamp, read from the row partition: a
            // click past a row never crosses its `\n` into the next logical
            // line; an empty trailing row has none and answers its end).
            return match laid_out.text[row.range.clone()].find(crate::is_hard_break) {
                Some(nl) => row.range.start + nl,
                None => row.range.end,
            };
        }
    }

    // Empty paragraph (no shaped Skia paragraph) or a y that fell in a
    // line gap: vertical fallback.
    if local_point.y < 0.0 {
        0
    } else {
        text_len
    }
}

/// A click BESIDE a line (left or right of its ink, within
/// its row) answers the offset at the line's edge on that side, resolved by the
/// bidi-aware hit test just inside the edge: left of a left-to-right line its
/// start, left of a right-to-left line its END; mirrored on the right. `None`
/// when the point is over the line (the caller's own path answers) or the hit
/// test inside the edge answers nothing — the caller keeps its left-to-right
/// clamp then.
///
/// On the RIGHT the answer is taken only when the character there is strongly
/// right-to-left: a left-to-right line's right end keeps the caller's clamp to
/// the content end, which counts trailing whitespace (`LineMetrics::width`
/// does not, so the hit test inside the ink would stop before it).
fn beside_the_line(
    laid_out: &LaidOutParagraph,
    row: &crate::paragraph::Row,
    p: Point,
) -> Option<usize> {
    const INSIDE: f32 = 0.01;
    let (left, right) = match row.ink {
        Some((l, r)) => (l.min(row.left), r.max(row.left + row.width)),
        None => (row.left, row.left + row.width),
    };
    if right - left <= 2.0 * INSIDE {
        return None;
    }
    if p.x < left {
        return laid_out.hit_test(Point::new(left + INSIDE, p.y));
    }
    if p.x > right {
        let b = laid_out.hit_test(Point::new(right - INSIDE, p.y))?;
        let strong_rtl = laid_out
            .text
            .get(b..)
            .and_then(|t| t.chars().next())
            .is_some_and(|c| {
                matches!(
                    unicode_bidi::bidi_class(c),
                    unicode_bidi::BidiClass::R | unicode_bidi::BidiClass::AL
                )
            });
        return strong_rtl.then_some(b);
    }
    None
}
