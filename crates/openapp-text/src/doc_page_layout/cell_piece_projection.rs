//! Shared native cell projection and physical admission.
use super::TableParagraphPiece;
use crate::{LaidOutParagraph, TableCellLayout};
use openapp_geo::space::{Local, Point, Rect};
use std::ops::Range;

/// A borrowed native source window with one physical translation and clip.
/// No model, callback, resource owner or additional layout cache lives here.
pub struct CellParagraphProjection<'a> {
    /// Original paragraph ordinal within the original cell story.
    pub paragraph: usize,
    /// The accepted native paragraph owning glyphs and source ranges.
    pub shaped: &'a LaidOutParagraph,
    /// Half-open native source-line window included in this piece.
    pub lines: Range<usize>,
    /// Original UTF-8 byte envelope of the included native source lines.
    pub bytes: Range<usize>,
    /// Paragraph-native origin in original-table-fragment coordinates.
    pub origin: Point<Local>,
    /// Physical native-line/row-inner vertical band in fragment coordinates.
    /// Horizontal admission remains the EXISTING parent column/table clip;
    /// a cell-width crop would change signed insets and native object spill.
    pub vertical_clip: Option<(f32, f32)>,
    /// Same physical row-inner band, retained even for a zero-height glyph line.
    /// Caret minimum-height ink uses this band plus paper clipping.
    pub inner_band: (f32, f32),
}

impl<'a> CellParagraphProjection<'a> {
    /// Inputs come from the SAME immutable native layout and public piece.
    /// Malformed external receipts are rejected by the snapshot validator;
    /// this read-only boundary also refuses them without measuring or fallback.
    pub fn piece(
        cell: &'a TableCellLayout,
        row_top: f32,
        row_height: f32,
        piece: &TableParagraphPiece,
    ) -> Option<Self> {
        let para = cell.paras.get(piece.paragraph)?;
        let end = piece.first_line.checked_add(piece.line_count)?;
        if piece.line_count == 0 || end > para.shaped.line_count() {
            return None;
        }
        let source_top = para.shaped.line_box(piece.first_line).0;
        let (last_top, last_height) = para.shaped.line_box(end - 1);
        let source_bottom = last_top + last_height;
        if ![
            row_top,
            row_height,
            piece.destination_y,
            source_top,
            source_bottom,
            cell.display_x(),
            cell.display_width(),
            para.indent,
        ]
        .iter()
        .all(|value| value.is_finite())
            || row_top < 0.0
            || row_height < 0.0
            || cell.display_width() < 0.0
            || piece.destination_y < 0.0
            || source_bottom < source_top
        {
            return None;
        }
        let insets = cell.content_insets();
        let padded_top = row_top + insets.top;
        let destination = padded_top + piece.destination_y;
        let origin = Point::new(
            cell.display_x() + insets.left + para.indent,
            destination - source_top,
        );
        let line_bottom = destination + (source_bottom - source_top);
        let inner_bottom = padded_top + (row_height - cell.vertical_inset()).max(0.0);
        if ![
            padded_top,
            destination,
            origin.x,
            origin.y,
            line_bottom,
            inner_bottom,
        ]
        .iter()
        .all(|value| value.is_finite())
        {
            return None;
        }
        let top = destination.max(padded_top);
        let bottom = line_bottom.min(inner_bottom);
        // A real zero-height native line still has a source/caret position,
        // even though there is no physical ink band to paint or retain.
        let vertical_clip = (bottom > top).then_some((top, bottom));
        let first_bytes = para.shaped.line_range(piece.first_line);
        let last_bytes = para.shaped.line_range(end - 1);
        if first_bytes.start > last_bytes.end {
            return None;
        }
        Some(Self {
            paragraph: piece.paragraph,
            shaped: &para.shaped,
            lines: piece.first_line..end,
            bytes: first_bytes.start..last_bytes.end,
            origin,
            vertical_clip,
            inner_band: (padded_top, inner_bottom),
        })
    }

    /// Full legacy native paragraph, preserving its original prepared y.
    /// The caller uses the existing whole-row path where its exact clipping
    /// contract differs; this adapter permits shared sparse resource queries.
    pub fn whole(
        cell: &'a TableCellLayout,
        row_top: f32,
        row_height: f32,
        paragraph: usize,
    ) -> Option<Self> {
        let para = cell.paras.get(paragraph)?;
        let mut projection = Self::piece(
            cell,
            row_top,
            row_height,
            &TableParagraphPiece {
                paragraph,
                first_line: 0,
                line_count: para.shaped.line_count(),
                destination_y: para.y,
            },
        )?;
        // Whole native paint places the paragraph itself, including a possible
        // NEGATIVE first line top around an inline object. That top is native
        // geometry, not a negative physical split-window destination.
        projection.origin.y = row_top + cell.content_insets().top + cell.content_origin + para.y;
        projection.bytes = para.shaped.line_range(0).start..para.shaped.text_byte_len();
        let first = projection.origin.y + para.shaped.line_box(0).0;
        let (last, height) = para.shaped.line_box(projection.lines.end - 1);
        let top = first.max(projection.inner_band.0);
        let bottom = (projection.origin.y + last + height).min(projection.inner_band.1);
        if ![projection.origin.y, top, bottom]
            .iter()
            .all(|value| value.is_finite())
        {
            return None;
        }
        projection.vertical_clip = (bottom > top).then_some((top, bottom));
        Some(projection)
    }

    /// Preserve the current parent's complete horizontal admission, while
    /// clipping only to this source-disjoint native physical line band.
    pub fn physical_clip<S: Copy>(
        &self,
        parent: Rect<S>,
        table: Point<S>,
        zoom: f32,
    ) -> Option<Rect<S>> {
        Self::band_clip(self.vertical_clip?, parent, table, zoom)
    }
    /// A native zero-height line can still publish a minimum-height caret.
    /// Use the SAME prepared row-inner band, not the empty glyph ink band;
    /// the caller applies its separate physical paper clip afterward.
    /// Clip a caret using the prepared row-inner band, including zero-height glyph lines.
    pub fn physical_row_clip<S: Copy>(
        &self,
        parent: Rect<S>,
        table: Point<S>,
        zoom: f32,
    ) -> Option<Rect<S>> {
        Self::band_clip(self.inner_band, parent, table, zoom)
    }
    fn band_clip<S: Copy>(
        (top, bottom): (f32, f32),
        parent: Rect<S>,
        table: Point<S>,
        zoom: f32,
    ) -> Option<Rect<S>> {
        let top = (table.y + top * zoom).max(parent.origin.y);
        let bottom = (table.y + bottom * zoom).min(parent.origin.y + parent.size.height);
        (bottom > top).then(|| Rect::new(parent.origin.x, top, parent.size.width, bottom - top))
    }
    /// Translate a physical fragment point to this original native paragraph.
    pub fn native_point(&self, physical: Point<Local>) -> Point<Local> {
        Point::new(physical.x - self.origin.x, physical.y - self.origin.y)
    }
    /// Canonical source membership precedes reserved-box intersection. A later
    /// omitted original object must neither retain its payload nor draw fallback.
    pub fn owns_object_byte(&self, original: usize) -> bool {
        self.bytes.contains(&original)
    }
    /// Whether the source window includes the paragraph marker at its first line.
    pub fn includes_marker(&self) -> bool {
        self.lines.start == 0
    }
    /// Published native affinity decides the visual line at a wrap or bidi
    /// boundary. The same source byte may have two places on different pieces.
    pub fn owns_caret(&self, byte: usize, affinity: crate::Affinity) -> bool {
        native_caret_line_in_window(
            self.shaped,
            self.lines.start,
            self.lines.len(),
            byte,
            affinity,
        )
        .is_some()
    }
    /// Caller has already applied its strict press/paper gate or existing drag
    /// policy. Native clamping remains the single text-hit implementation; only
    /// its source window endpoints and their real affinity are constrained here.
    pub fn hit(&self, physical: Point<Local>) -> Option<(usize, crate::Affinity)> {
        let native = self.native_point(physical);
        let (byte, affinity) =
            crate::hit_test_paragraph_placed(self.shaped, Point::<Local>::new(native.x, native.y));
        let byte = byte.clamp(self.bytes.start, self.bytes.end);
        if self.owns_caret(byte, affinity) {
            return Some((byte, affinity));
        }
        // A soft-wrap end may stand on the next piece downstream. Let native
        // affinity normalization choose its real place on this included line.
        for candidate in [crate::Affinity::Upstream, crate::Affinity::Downstream] {
            let normalized = self.shaped.placed_affinity(crate::BytePos(byte), candidate);
            if self.owns_caret(byte, normalized) {
                return Some((byte, normalized));
            }
        }
        None
    }
    /// Column geometry and slice top are already in the destination view;
    /// this one crossing scales only the native source lengths.
    pub fn to_view<S: Copy>(
        &self,
        column: Point<S>,
        slice_top: f32,
        indent: f32,
        native: Rect<Local>,
        zoom: f32,
    ) -> Rect<S> {
        Rect::new(
            column.x + (indent + self.origin.x + native.origin.x) * zoom,
            column.y + slice_top + (self.origin.y + native.origin.y) * zoom,
            native.size.width * zoom,
            native.size.height * zoom,
        )
    }
}

/// Native source ranges and normalized affinity identify a visual line even
/// when several zero-height lines have the same physical top.
pub fn native_caret_line(
    shaped: &LaidOutParagraph,
    byte: usize,
    affinity: crate::Affinity,
) -> Option<usize> {
    let placed = shaped.placed_affinity(crate::BytePos(byte), affinity);
    let probe = if placed == crate::Affinity::Upstream {
        byte.saturating_sub(1)
    } else {
        byte
    };
    let count = shaped.line_count();
    (0..count)
        .find(|&line| shaped.line_range(line).contains(&probe))
        .or_else(|| count.checked_sub(1))
}

/// Resolve a caret only when its original source byte and native affinity
/// belong to this exact prepared line window. Continuation shapes retain the
/// original source length, so a prefix-clamped native hit alone is insufficient.
pub fn native_caret_line_in_window(
    shape: &LaidOutParagraph,
    first: usize,
    count: usize,
    byte: usize,
    affinity: crate::Affinity,
) -> Option<usize> {
    let end = first.checked_add(count)?;
    if count == 0 || end > shape.line_count() {
        return None;
    }
    let start_byte = shape.line_range(first).start;
    let end_byte = shape.line_range(end - 1).end;
    // A hard break has no upstream visual place. Normalize against the native
    // paragraph before deciding ownership; a width-change suffix additionally
    // preserves the preceding soft-wrap's upstream ownership outside itself.
    let boundary_affinity = if start_byte > 0
        && byte == start_byte
        && first == shape.source_window_first_line()
        && shape.source_window_start() > 0
        && !shape
            .text
            .get(..byte)
            .is_some_and(|prefix| prefix.ends_with('\n'))
    {
        affinity
    } else {
        shape.placed_affinity(crate::BytePos(byte), affinity)
    };
    if byte < start_byte
        || byte > end_byte
        || (byte == start_byte && start_byte > 0 && boundary_affinity == crate::Affinity::Upstream)
        || (byte == end_byte
            && end_byte < shape.text_byte_len()
            && boundary_affinity == crate::Affinity::Downstream)
    {
        return None;
    }
    native_caret_line(shape, byte, affinity).filter(|line| *line >= first && *line < end)
}
