//! **Selection-highlight paint — the ONE shared highlight path.**
//!
//! The translucent fill the editable text widgets ([`crate::text_field`],
//! [`crate::text_area`], [`crate::rich_text_field`], [`crate::rich_text_area`])
//! paint behind the bound [`Caret`]'s active selection, drawn UNDER the glyph
//! ink (native order: background chrome → highlight → glyphs → caret). Extends
//! the `Text::selectable` highlight idiom (`text.rs`) to the caret-bound
//! widgets so the drag / shift-click / shift-arrow selection the C7 event arms
//! maintain is actually VISIBLE.
//!
//! # Read discipline (paint-side)
//!
//! [`Caret::peek_selection`] reads current canonical cursors without tracking, so
//! calling it inside a paint body registers NO reactive paint dependency —
//! exactly the blink-damage discipline the caret paint follows. The repaint
//! that makes a selection change visible arrives through
//! `EventCtx::damage_selection`'s old∪new region union (the C7 fix), NOT
//! through a reactive edge from this read.
//!
//! # Stale-paragraph clamp
//!
//! `LaidOutParagraph::selection_rects` debug-asserts its range against the
//! paragraph's OWN text length. Between a model edit and the next paint the
//! cached paragraph can be shaped from older/shorter text, so the range builder
//! clamps to [`LaidOutParagraph::text_byte_len`] and drops to `None` when the clamp
//! empties the range — the highlight self-corrects on the next full paint.

use core::ops::Range;

use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_paint::{Color, Paint};
use openapp_text::{Caret, CaretPos, DisplayMap, LaidOutParagraph, TextModel};
use openapp_widget::PaintCtx;

/// The bound caret's active selection as a DISPLAY byte range into `para`'s
/// text, clamped per the stale-paragraph window (module doc). `None` for a
/// collapsed / degenerate (anchor == position) selection or when the clamp
/// empties the range.
///
/// The caret stores selection endpoints in USV space (`CaretPos` semantics);
/// both endpoints convert through the model to MODEL bytes (converted at the
/// call site), then through the field's [`DisplayMap`] to the
/// display bytes the paragraph indexes — the identity for a plain field, the
/// folded offsets under a case fold, the bullet offsets for a masked field.
pub(crate) fn selection_paint_range<M: TextModel + ?Sized>(
    model: &M,
    caret: &Caret,
    map: &DisplayMap,
    para: &LaidOutParagraph,
) -> Option<Range<usize>> {
    let sel = caret.peek_selection()?;
    if sel.start == sel.end {
        return None; // degenerate (anchor == position) — nothing to highlight.
    }
    let start = map.to_display(model.caret_pos_to_byte(CaretPos(sel.start)).0);
    let end = map.to_display(model.caret_pos_to_byte(CaretPos(sel.end)).0);
    let cap = para.text_byte_len();
    let (start, end) = (start.min(cap), end.min(cap));
    (start < end).then_some(start..end)
}

/// Fill `para.selection_rects(range)` (one rect per visual line the range
/// spans, paragraph-local coords) with `color`, offset by the widget's
/// `text_origin` — the SAME anchor the widget passes to `draw_paragraph`
/// (and the squiggle overlay), so the highlight lands in pixel-exact register
/// with the glyphs. This is the paragraph-placement producer: its committed
/// draw origin translates the paragraph-local metric rectangles into the same
/// committed paint space as the glyph draw. Call BEFORE glyphs (highlight under ink).
pub(crate) fn paint_selection_highlight(
    ctx: &mut PaintCtx<'_>,
    para: &LaidOutParagraph,
    range: Range<usize>,
    text_origin: Point,
    color: Color,
) {
    let overlay = Paint::Solid(color);
    for r in para.selection_rects(range) {
        let hi = Rect {
            origin: Point::new(text_origin.x + r.origin.x, text_origin.y + r.origin.y),
            size: r.size,
        };
        ctx.painter.fill_rect(hi, &overlay);
    }
}
