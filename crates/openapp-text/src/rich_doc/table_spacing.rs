//! Authored spacing on existing original table/row source, not content padding.
use super::*;
use crate::Direction;
/// Complete sparse spacing source. Absence inherits, while zero is explicit.
/// Table and row-exception values lie outside content margins; direct row
/// values supersede both and consume the existing track allocation instead.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct DocTableSpacing {
    /// Direct table default above the associated named table style.
    pub table: Option<f32>,
    /// Table-level exceptions attached to original row identities.
    pub exceptions: Vec<(RowId, f32)>,
    /// Direct row spacing, above row exceptions (including explicit zero).
    pub rows: Vec<(RowId, f32)>,
}
impl DocTableSpacing {
    fn normalized(&self, table: &DocTable) -> Result<Self, DocStyleError> {
        let valid = |v: f32| {
            v.is_finite()
                && v >= 0.0
                && (f64::from(v) * (f64::from(table.cols) + 1.0)) <= f64::from(f32::MAX)
        };
        if self.table.is_some_and(|v| !valid(v)) {
            return Err(DocStyleError::InvalidDefinition);
        }
        let axes: std::collections::HashSet<_> = table.row_ids.iter().copied().collect();
        let mut result = self.clone();
        for values in [&mut result.exceptions, &mut result.rows] {
            let mut seen = std::collections::HashSet::new();
            if values
                .iter()
                .any(|(row, v)| !axes.contains(row) || !valid(*v) || !seen.insert(*row))
            {
                return Err(DocStyleError::InvalidDefinition);
            }
            values.sort_by_key(|(row, _)| row.get());
        }
        Ok(result)
    }
}
impl DocTable {
    /// Raw complete spacing intent; row entries follow original axes on moves.
    pub fn spacing_source(&self) -> DocTableSpacing {
        self.spacing.clone()
    }
    /// Resolve the same sparse precedence used by preparation. The boolean is
    /// true only for direct-row spacing inside the existing text margins.
    pub fn row_spacing(&self, row: RowId) -> Option<(f32, bool)> {
        self.row_spacing_at(self.row_index(row)?)
    }
    // Preparation already owns a validated row ordinal. Sorted sparse source
    // avoids an O(rows) membership lookup and linear override scan per cell.
    pub(crate) fn row_spacing_at(&self, row: u32) -> Option<(f32, bool)> {
        let row = self.row_id(row)?;
        let read = |values: &[(RowId, f32)]| {
            values
                .binary_search_by_key(&row.get(), |(id, _)| id.get())
                .ok()
                .map(|index| values[index].1)
        };
        if let Some(value) = read(&self.spacing.rows) {
            return Some((value, true));
        }
        Some((
            read(&self.spacing.exceptions)
                .or(self.spacing.table)
                .or_else(|| {
                    self.style_binding
                        .as_ref()
                        .and_then(|style| style.definition().cell_spacing)
                })
                .unwrap_or(0.0),
            false,
        ))
    }
    pub(crate) fn outer_spacing(&self) -> f32 {
        if self.spacing.rows.is_empty() && self.spacing.exceptions.is_empty() {
            return self
                .spacing
                .table
                .or_else(|| {
                    self.style_binding
                        .as_ref()
                        .and_then(|style| style.definition().cell_spacing)
                })
                .unwrap_or(0.0);
        }
        (0..self.rows)
            .filter_map(|row| self.row_spacing_at(row))
            .filter(|(_, inside)| !*inside)
            .map(|(v, _)| v)
            .fold(0.0, f32::max)
    }
    pub(crate) fn separated_table_borders(&self, direction: Direction) -> DocCellBorders {
        self.resolved_border_fallback()
            .map_or_else(DocCellBorders::default, |source| {
                let (left, right) = if direction == Direction::Ltr {
                    (0, self.cols - 1)
                } else {
                    (self.cols - 1, 0)
                };
                DocCellBorders {
                    top: source.at(self, CellAddr::new(0, left), direction).top,
                    bottom: source
                        .at(self, CellAddr::new(self.rows - 1, left), direction)
                        .bottom,
                    left: source.at(self, CellAddr::new(0, left), direction).left,
                    right: source.at(self, CellAddr::new(0, right), direction).right,
                }
            })
    }
}
impl RichDocModel {
    /// Replace spacing atomically through the native original table. Invalid
    /// lengths, duplicate/foreign rows and nonfinite budgets refuse intact.
    /// Exact no-ops preserve revision; existing native history owns Undo.
    pub fn set_table_spacing(
        &mut self,
        table: BlockId,
        value: &DocTableSpacing,
    ) -> Result<bool, DocStyleError> {
        let index = self
            .blocks
            .iter()
            .position(|b| b.id() == table)
            .ok_or(DocStyleError::InvalidSelection)?;
        let original = self.blocks[index]
            .as_table()
            .ok_or(DocStyleError::InvalidSelection)?;
        let value = value.normalized(original)?;
        if original.spacing_source() == value {
            return Ok(false);
        }
        let mut candidate = original.clone();
        candidate.spacing = value.clone();
        if !candidate.valid_cell_context() {
            return Err(DocStyleError::InvalidDefinition);
        }
        self.table_mut(index).spacing = value;
        self.touch(index);
        Ok(true)
    }
}
impl openapp_geo::MemoEq for DocTableSpacing {
    fn memo_eq(&self, other: &Self) -> bool {
        let equal = |a: &[(RowId, f32)], b: &[(RowId, f32)]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|((ar, av), (br, bv))| ar == br && openapp_geo::MemoEq::memo_eq(av, bv))
        };
        openapp_geo::MemoEq::memo_eq(&self.table, &other.table)
            && equal(&self.exceptions, &other.exceptions)
            && equal(&self.rows, &other.rows)
    }
}

impl DocTable {
    pub(super) fn remap_spacing_rows(&mut self, new_rows: &[RowId]) {
        let map: HashMap<_, _> = self
            .row_ids
            .iter()
            .copied()
            .zip(new_rows.iter().copied())
            .collect();
        for entries in [&mut self.spacing.exceptions, &mut self.spacing.rows] {
            *entries = entries
                .iter()
                .filter_map(|(row, v)| map.get(row).map(|next| (*next, *v)))
                .collect();
            entries.sort_by_key(|(row, _)| row.get());
        }
    }
}
