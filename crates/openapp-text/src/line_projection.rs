//! Presentation-only row spacing for line-oriented editors. Model bytes and
//! line numbers remain authoritative; gaps never become selectable text.
use std::{ops::Range, sync::Arc};

/// An order-preserving placement of every document line among visual rows.
/// Identity allocates no row tables. Explicit maps can insert gaps, but cannot
/// hide, repeat or reorder source lines. A stale line count falls back to identity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineProjection {
    rows: Arc<[Option<usize>]>,
    positions: Arc<[usize]>,
}
impl openapp_signals::ReflexiveEq for LineProjection {}
/// A projection omitted, repeated, reordered or failed to include any source line.
///
/// Returned by [`LineProjection::new`], which takes each source line exactly once and in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineProjectionError;
impl std::fmt::Display for LineProjectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("A line projection must contain every source line once in order")
    }
}
impl std::error::Error for LineProjectionError {}
impl LineProjection {
    /// An allocation-free identity projection for any line count.
    pub fn identity() -> Self {
        Self::default()
    }
    /// Place sequential source lines, starting at zero, among display gaps.
    pub fn new(rows: Vec<Option<usize>>) -> Result<Self, LineProjectionError> {
        let mut positions = Vec::new();
        for (row, line) in rows.iter().enumerate() {
            if let Some(line) = line {
                if *line != positions.len() {
                    return Err(LineProjectionError);
                }
                positions.push(row);
            }
        }
        if positions.is_empty() {
            return Err(LineProjectionError);
        }
        if positions.len() == rows.len() {
            return Ok(Self::identity());
        }
        Ok(Self {
            rows: rows.into(),
            positions: positions.into(),
        })
    }
    /// Whether this projection has no explicit row placement.
    pub fn is_identity(&self) -> bool {
        self.positions.is_empty()
    }
    fn active(&self, count: usize) -> bool {
        self.positions.len() == count && count > 0
    }
    /// Total visual rows for the current source line count.
    pub fn row_count(&self, count: usize) -> usize {
        if self.active(count) {
            self.rows.len()
        } else {
            count
        }
    }
    /// Visual row of a logical line, with an EOF-safe clamped source index.
    pub fn row_for_line(&self, line: usize, count: usize) -> usize {
        if self.active(count) {
            self.positions[line.min(count - 1)]
        } else {
            line.min(count.saturating_sub(1))
        }
    }
    /// Source line at a row; an alignment gap has no source line.
    pub fn line_at_row(&self, row: usize, count: usize) -> Option<usize> {
        if self.active(count) {
            self.rows.get(row).copied().flatten()
        } else {
            (row < count).then_some(row)
        }
    }
    /// Closest real source line for a pointer hit in a gap. Ties choose the
    /// following line. The returned line always indexes source text.
    pub fn nearest_line(&self, row: usize, count: usize) -> usize {
        if !self.active(count) {
            return row.min(count.saturating_sub(1));
        }
        let next = self.positions.partition_point(|r| *r < row);
        match (next.checked_sub(1), self.positions.get(next)) {
            (Some(previous), Some(after))
                if row - self.positions[previous] < after.saturating_sub(row) =>
            {
                previous
            }
            (_, Some(_)) => next,
            _ => count - 1,
        }
    }
    /// Logical lines whose visual rows intersect a half-open row interval.
    pub fn lines_in_rows(&self, rows: Range<usize>, count: usize) -> Range<usize> {
        if self.active(count) {
            self.positions.partition_point(|r| *r < rows.start)
                ..self.positions.partition_point(|r| *r < rows.end)
        } else {
            rows.start.min(count)..rows.end.min(count)
        }
    }
    /// Cull through the same uniform-grid arithmetic used by ordinary editors.
    pub fn visible_lines(
        &self,
        offset: f32,
        height: f32,
        pitch: f32,
        count: usize,
    ) -> Range<usize> {
        self.lines_in_rows(
            crate::visible_lines(offset, height, pitch, self.row_count(count)),
            count,
        )
    }
}
