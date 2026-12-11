//! Canonical original topological unit edges, stored on the existing table.
use super::*;
use crate::Direction;
use std::collections::HashSet;
/// Physical side used to address one original unit slot in a current view.
/// Pass the actual native layout direction to the table address helper; the
/// resulting source key remains independent of pixels and page instances.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocCellSide {
    /// Physical top.
    Top,
    /// Physical right.
    Right,
    /// Physical bottom.
    Bottom,
    /// Physical left.
    Left,
}
/// Original topological boundary, independent of page instances and pixels.
/// Between is unordered and normalized by native edits. Intent becomes hidden
/// while the original pair is not adjacent, or an outer axis is no longer at
/// that end; it reappears when the relation returns. New boundaries inherit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocTableBoundary<T> {
    /// Before the named original first axis when it remains first.
    Before(T),
    /// Between these two original axes when they remain adjacent.
    Between(T, T),
    /// After the named original last axis when it remains last.
    After(T),
}
impl<T: Copy> DocTableBoundary<T> {
    fn canonical(self, key: impl Fn(T) -> u64) -> Self {
        match self {
            Self::Between(a, b) if key(a) > key(b) => Self::Between(b, a),
            other => other,
        }
    }
    fn order(self, key: impl Fn(T) -> u64) -> (u8, u64, u64) {
        match self {
            Self::Before(a) => (0, key(a), 0),
            Self::Between(a, b) => (1, key(a), key(b)),
            Self::After(a) => (2, key(a), 0),
        }
    }
}
impl<T: Copy + Eq + std::hash::Hash> DocTableBoundary<T> {
    fn valid(self, ids: &HashSet<T>) -> bool {
        match self {
            Self::Before(a) | Self::After(a) => ids.contains(&a),
            Self::Between(a, b) => a != b && ids.contains(&a) && ids.contains(&b),
        }
    }
}
/// One original unit edge. Horizontal slots name a column; vertical slots name
/// a row. Merged anchors do not replace these original source identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocTableBorderSegment {
    /// Original row boundary across one original column slot.
    Horizontal {
        /// Original row boundary, canonicalized independently of current order.
        row: DocTableBoundary<RowId>,
        /// Original column slot.
        column: ColId,
    },
    /// Original column boundary across one original row slot.
    Vertical {
        /// Original row slot.
        row: RowId,
        /// Original column boundary.
        column: DocTableBoundary<ColId>,
    },
}
impl DocTableBorderSegment {
    fn canonical(self) -> Self {
        match self {
            Self::Horizontal { row, column } => Self::Horizontal {
                row: row.canonical(RowId::get),
                column,
            },
            Self::Vertical { row, column } => Self::Vertical {
                row,
                column: column.canonical(ColId::get),
            },
        }
    }
    fn order(self) -> (u8, u8, u64, u64, u64) {
        match self {
            Self::Horizontal { row, column } => {
                let (k, a, b) = row.order(RowId::get);
                (0, k, a, b, column.get())
            }
            Self::Vertical { row, column } => {
                let (k, a, b) = column.order(ColId::get);
                (1, k, a, b, row.get())
            }
        }
    }
    fn valid(self, rows: &HashSet<RowId>, cols: &HashSet<ColId>) -> bool {
        match self {
            Self::Horizontal { row, column } => row.valid(rows) && cols.contains(&column),
            Self::Vertical { row, column } => rows.contains(&row) && column.valid(cols),
        }
    }
}
impl DocTable {
    pub(crate) fn has_border_segments(&self) -> bool {
        !self.border_segments.is_empty()
    }
    /// Address a physical side of an ORIGINAL unit slot in the native view's
    /// direction. Either adjacent side produces the SAME source key. Covered
    /// slots are valid; do not snap them to the merged anchor. No clamping.
    pub fn border_segment(
        &self,
        address: CellAddr,
        side: DocCellSide,
        direction: crate::LayoutDirection,
    ) -> Option<DocTableBorderSegment> {
        let direction = crate::Direction::from(direction);
        use DocTableBoundary as Edge;
        let row = self.row_id(address.row)?;
        let column = self.col_id(address.col)?;
        let key = match side {
            DocCellSide::Top => DocTableBorderSegment::Horizontal {
                row: if address.row == 0 {
                    Edge::Before(row)
                } else {
                    Edge::Between(self.row_id(address.row - 1)?, row)
                },
                column,
            },
            DocCellSide::Bottom => DocTableBorderSegment::Horizontal {
                row: if address.row + 1 == self.rows {
                    Edge::After(row)
                } else {
                    Edge::Between(row, self.row_id(address.row + 1)?)
                },
                column,
            },
            DocCellSide::Left | DocCellSide::Right => {
                let before = (side == DocCellSide::Left) == (direction == crate::Direction::Ltr);
                let edge = if before {
                    if address.col == 0 {
                        Edge::Before(column)
                    } else {
                        Edge::Between(self.col_id(address.col - 1)?, column)
                    }
                } else if address.col + 1 == self.cols {
                    Edge::After(column)
                } else {
                    Edge::Between(column, self.col_id(address.col + 1)?)
                };
                DocTableBorderSegment::Vertical { row, column: edge }
            }
        };
        Some(key.canonical())
    }
    /// Authored override, including explicit theme inheritance. None means the
    /// existing named/direct whole-side collapse supplies this source edge.
    pub fn border_segment_policy(&self, key: &DocTableBorderSegment) -> Option<DocCellBorder> {
        self.border_segments.get(&key.canonical()).copied()
    }
    /// Complete sparse source intent, including currently hidden relations, in
    /// deterministic original-identity order for public snapshot/reconstruction.
    pub fn border_segments(&self) -> Vec<(DocTableBorderSegment, DocCellBorder)> {
        let mut values: Vec<_> = self
            .border_segments
            .iter()
            .map(|(key, value)| (*key, *value))
            .collect();
        values.sort_by_key(|(key, _)| key.order());
        values
    }
}
impl RichDocModel {
    /// Atomically author original unit-edge overrides on one stable table.
    /// None removes intent; Some(Inherit) forces the live theme; Some(None)
    /// hides the edge; Some(Solid) supplies its normalized cosmetic stroke.
    /// Validate every referenced axis/width first; last edit per canonical key
    /// wins, and a net no-op changes neither revision nor native history.
    pub fn set_table_border_segments(
        &mut self,
        table: BlockId,
        edits: &[(DocTableBorderSegment, Option<DocCellBorder>)],
    ) -> Result<bool, DocStyleError> {
        self.set_table_appearance(table, &[], edits)
            .map(|(_, borders)| borders)
    }

    /// Atomically author original-cell properties and canonical border segments.
    /// Every request validates before deduplication, including shadowed requests.
    /// Last value per original cell/key wins. Net no-ops do not touch the model.
    /// The result counts changed cells and reports whether border intent changed.
    pub fn set_table_appearance(
        &mut self,
        table: BlockId,
        cells: &[(CellAddr, DocCellProps)],
        edits: &[(DocTableBorderSegment, Option<DocCellBorder>)],
    ) -> Result<(usize, bool), DocStyleError> {
        let index = self
            .blocks
            .iter()
            .position(|block| block.id() == table)
            .ok_or(DocStyleError::InvalidSelection)?;
        let table = self.blocks[index]
            .as_table()
            .ok_or(DocStyleError::InvalidSelection)?;
        let rows: HashSet<_> = table.row_ids.iter().copied().collect();
        let cols: HashSet<_> = table.col_ids.iter().copied().collect();
        let mut plan = HashMap::new();
        let mut properties = HashMap::new();
        for (address, value) in cells {
            if address.row >= table.rows || address.col >= table.cols {
                return Err(DocStyleError::InvalidSelection);
            }
            let value = value.normalized().ok_or(DocStyleError::InvalidDefinition)?;
            properties.insert(*address, value);
        }
        for (key, value) in edits {
            let key = key.canonical();
            if !key.valid(&rows, &cols) {
                return Err(DocStyleError::InvalidSelection);
            }
            let value = match value {
                Some(value) => Some(value.normalized().ok_or(DocStyleError::InvalidDefinition)?),
                None => None,
            };
            plan.insert(key, value);
        }
        properties.retain(|address, value| {
            table.cell_or_default(address.row, address.col).props != *value
        });
        let borders = plan
            .iter()
            .any(|(key, value)| table.border_segments.get(key).copied() != *value);
        let count = properties.len();
        for (address, value) in properties {
            let wrote = self.set_table_cell_props(index, address, value);
            debug_assert!(wrote);
        }
        if borders {
            let table = self.table_mut(index);
            for (key, value) in plan {
                if let Some(value) = value {
                    table.border_segments.insert(key, value);
                } else {
                    table.border_segments.remove(&key);
                }
            }
            self.touch(index);
        }
        Ok((count, borders))
    }
}
openapp_geo::reflexive_eq!(DocCellSide);
impl<T: Eq> openapp_geo::ReflexiveEq for DocTableBoundary<T> {}
openapp_geo::reflexive_eq!(DocTableBorderSegment);

impl<T: Copy + Eq + std::hash::Hash> DocTableBoundary<T> {
    fn references(self, id: T) -> bool {
        match self {
            Self::Before(a) | Self::After(a) => a == id,
            Self::Between(a, b) => a == id || b == id,
        }
    }
    fn remapped(self, ids: &HashMap<T, T>) -> Option<Self> {
        Some(match self {
            Self::Before(a) => Self::Before(*ids.get(&a)?),
            Self::After(a) => Self::After(*ids.get(&a)?),
            Self::Between(a, b) => Self::Between(*ids.get(&a)?, *ids.get(&b)?),
        })
    }
}
impl DocTableBorderSegment {
    fn references_row(self, id: RowId) -> bool {
        match self {
            Self::Horizontal { row, .. } => row.references(id),
            Self::Vertical { row, .. } => row == id,
        }
    }
    fn references_col(self, id: ColId) -> bool {
        match self {
            Self::Horizontal { column, .. } => column == id,
            Self::Vertical { column, .. } => column.references(id),
        }
    }
    fn remapped(self, rows: &HashMap<RowId, RowId>, cols: &HashMap<ColId, ColId>) -> Option<Self> {
        Some(
            match self {
                Self::Horizontal { row, column } => Self::Horizontal {
                    row: row.remapped(rows)?,
                    column: *cols.get(&column)?,
                },
                Self::Vertical { row, column } => Self::Vertical {
                    row: *rows.get(&row)?,
                    column: column.remapped(cols)?,
                },
            }
            .canonical(),
        )
    }
}
impl DocTable {
    pub(super) fn prune_border_row(&mut self, row: RowId) {
        self.border_segments
            .retain(|key, _| !key.references_row(row));
        self.spacing.exceptions.retain(|(id, _)| *id != row);
        self.spacing.rows.retain(|(id, _)| *id != row);
    }
    pub(super) fn prune_border_col(&mut self, col: ColId) {
        self.border_segments
            .retain(|key, _| !key.references_col(col));
    }
    // Atomic paste remints existing axes. Remap every boundary endpoint AND
    // orthogonal slot with those same vectors before replacing source axes.
    pub(super) fn remap_border_axes(&mut self, new_rows: &[RowId], new_cols: &[ColId]) {
        let rows = self
            .row_ids
            .iter()
            .copied()
            .zip(new_rows.iter().copied())
            .collect();
        let cols = self
            .col_ids
            .iter()
            .copied()
            .zip(new_cols.iter().copied())
            .collect();
        self.border_segments = std::mem::take(&mut self.border_segments)
            .into_iter()
            .filter_map(|(key, value)| key.remapped(&rows, &cols).map(|key| (key, value)))
            .collect();
    }
}

impl DocTable {
    /// Raw table-scoped fallback below named rules, authored cells and segments.
    /// None retains the theme grid in legacy source. For the complete tagged
    /// source, including distinct edge channels, use Self::border_fallback.
    pub fn border_defaults(&self) -> Option<DocCellBorders> {
        match self.border_defaults {
            Some(DocTableBorderDefaults::PerCell(value)) => Some(value),
            _ => None,
        }
    }
}
impl RichDocModel {
    /// Set one original table's context without authoring cell/segment overrides.
    /// All strokes normalize before mutation; absence restores native fallback.
    pub fn set_table_border_defaults(
        &mut self,
        table: BlockId,
        value: Option<DocCellBorders>,
    ) -> Result<bool, DocStyleError> {
        self.set_table_border_fallback(table, value.map(DocTableBorderDefaults::PerCell))
    }
}

impl DocTable {
    /// Sparse table-level content defaults, below named rules and original cells.
    pub fn inset_defaults(&self) -> Option<super::DocCellInsets> {
        self.inset_defaults
    }
}
impl RichDocModel {
    /// Change the original table's inset context without materializing cells.
    /// Every effective result is validated before the existing table is touched.
    pub fn set_table_inset_defaults(
        &mut self,
        table: BlockId,
        value: Option<super::DocCellInsets>,
    ) -> Result<bool, DocStyleError> {
        let value = value
            .map(|v| v.normalized().ok_or(DocStyleError::InvalidDefinition))
            .transpose()?;
        let index = self
            .blocks
            .iter()
            .position(|block| block.id() == table)
            .ok_or(DocStyleError::InvalidSelection)?;
        let original = self.blocks[index]
            .as_table()
            .ok_or(DocStyleError::InvalidSelection)?;
        if original.inset_defaults == value {
            return Ok(false);
        }
        let mut candidate = original.clone();
        candidate.inset_defaults = value;
        if !candidate.valid_cell_context() {
            return Err(DocStyleError::InvalidDefinition);
        }
        self.table_mut(index).inset_defaults = value;
        self.touch(index);
        Ok(true)
    }
}

/// Six physical table fallback channels, below named/cell/segment source.
/// Inherit keeps native theme fallback; None suppresses it. Original axes,
/// rather than physical page fragments, determine outer versus inside edges.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct DocTableEdgeBorders {
    /// Original table's physical top perimeter.
    pub top: DocCellBorder,
    /// Original table's physical right perimeter, also in RTL.
    pub right: DocCellBorder,
    /// Original table's physical bottom perimeter.
    pub bottom: DocCellBorder,
    /// Original table's physical left perimeter, also in RTL.
    pub left: DocCellBorder,
    /// Adjacency between original rows, not an arbitrary page cut.
    pub inside_horizontal: DocCellBorder,
    /// Adjacency between original columns.
    pub inside_vertical: DocCellBorder,
}

impl DocTableEdgeBorders {
    /// This value with [`Self::top`] set to `top`.
    #[must_use]
    pub fn with_top(mut self, top: DocCellBorder) -> Self {
        self.top = top;
        self
    }

    /// This value with [`Self::right`] set to `right`.
    #[must_use]
    pub fn with_right(mut self, right: DocCellBorder) -> Self {
        self.right = right;
        self
    }

    /// This value with [`Self::bottom`] set to `bottom`.
    #[must_use]
    pub fn with_bottom(mut self, bottom: DocCellBorder) -> Self {
        self.bottom = bottom;
        self
    }

    /// This value with [`Self::left`] set to `left`.
    #[must_use]
    pub fn with_left(mut self, left: DocCellBorder) -> Self {
        self.left = left;
        self
    }

    /// This value with [`Self::inside_horizontal`] set to `inside_horizontal`.
    #[must_use]
    pub fn with_inside_horizontal(mut self, inside_horizontal: DocCellBorder) -> Self {
        self.inside_horizontal = inside_horizontal;
        self
    }

    /// This value with [`Self::inside_vertical`] set to `inside_vertical`.
    #[must_use]
    pub fn with_inside_vertical(mut self, inside_vertical: DocCellBorder) -> Self {
        self.inside_vertical = inside_vertical;
        self
    }
}
/// One table-owned fallback source. Legacy per-cell sides are not reinterpreted
/// as perimeter channels; stored codecs can retain the exact selected meaning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DocTableBorderDefaults {
    /// The same four physical defaults on every original cell (G193).
    PerCell(DocCellBorders),
    /// Distinct original outside and inside channels.
    Edges(DocTableEdgeBorders),
}
impl DocTableBorderDefaults {
    pub(super) fn normalized(self) -> Option<Self> {
        Some(match self {
            Self::PerCell(b) => Self::PerCell(
                DocCellProps {
                    borders: b,
                    ..Default::default()
                }
                .normalized()?
                .borders,
            ),
            Self::Edges(b) => Self::Edges(DocTableEdgeBorders {
                top: b.top.normalized()?,
                right: b.right.normalized()?,
                bottom: b.bottom.normalized()?,
                left: b.left.normalized()?,
                inside_horizontal: b.inside_horizontal.normalized()?,
                inside_vertical: b.inside_vertical.normalized()?,
            }),
        })
    }
    pub(super) fn at(
        self,
        table: &DocTable,
        address: CellAddr,
        direction: Direction,
    ) -> DocCellBorders {
        match self {
            Self::PerCell(value) => value,
            Self::Edges(value) => {
                let span = table.span_at(address).filter(|span| span.anchor == address);
                let end_row = address.row + span.map_or(1, |s| s.rows);
                let end_col = address.col + span.map_or(1, |s| s.cols);
                let (left, right) = if direction == Direction::Ltr {
                    (address.col == 0, end_col == table.cols)
                } else {
                    (end_col == table.cols, address.col == 0)
                };
                DocCellBorders {
                    top: if address.row == 0 {
                        value.top
                    } else {
                        value.inside_horizontal
                    },
                    bottom: if end_row == table.rows {
                        value.bottom
                    } else {
                        value.inside_horizontal
                    },
                    left: if left {
                        value.left
                    } else {
                        value.inside_vertical
                    },
                    right: if right {
                        value.right
                    } else {
                        value.inside_vertical
                    },
                }
            }
        }
    }
}
impl DocTable {
    /// Raw complete tagged fallback, independent of sparse/covered cell queries.
    pub fn border_fallback(&self) -> Option<DocTableBorderDefaults> {
        self.border_defaults
    }
}
impl RichDocModel {
    /// Set one normalized tagged fallback without materializing cells or
    /// authoring higher-priority style/segment overrides. Exact no-ops are silent.
    pub fn set_table_border_fallback(
        &mut self,
        table: BlockId,
        value: Option<DocTableBorderDefaults>,
    ) -> Result<bool, DocStyleError> {
        let value = value
            .map(|v| v.normalized().ok_or(DocStyleError::InvalidDefinition))
            .transpose()?;
        let index = self
            .blocks
            .iter()
            .position(|block| block.id() == table)
            .ok_or(DocStyleError::InvalidSelection)?;
        let original = self.blocks[index]
            .as_table()
            .ok_or(DocStyleError::InvalidSelection)?;
        if original.border_defaults == value {
            return Ok(false);
        }
        self.table_mut(index).border_defaults = value;
        self.touch(index);
        Ok(true)
    }
}

impl DocTable {
    /// Sparse direct table padding above named rules and below original-cell
    /// source. None inherits; Some(0) is an authored zero. Unlike inset_defaults,
    /// later style changes cannot replace a side owned here.
    pub fn direct_insets(&self) -> Option<DocCellInsets> {
        self.direct_insets
    }
}
impl RichDocModel {
    /// Atomically author direct table padding without materializing cells.
    /// Existing defaults retain their lower cascade precedence.
    pub fn set_table_direct_insets(
        &mut self,
        table: BlockId,
        value: Option<DocCellInsets>,
    ) -> Result<bool, DocStyleError> {
        let value = value
            .map(|v| v.normalized().ok_or(DocStyleError::InvalidDefinition))
            .transpose()?;
        let index = self
            .blocks
            .iter()
            .position(|b| b.id() == table)
            .ok_or(DocStyleError::InvalidSelection)?;
        let original = self.blocks[index]
            .as_table()
            .ok_or(DocStyleError::InvalidSelection)?;
        if original.direct_insets == value {
            return Ok(false);
        }
        let mut candidate = original.clone();
        candidate.direct_insets = value;
        if !candidate.valid_cell_context() {
            return Err(DocStyleError::InvalidDefinition);
        }
        self.table_mut(index).direct_insets = value;
        self.touch(index);
        Ok(true)
    }
}

impl openapp_geo::MemoEq for DocTableBorderDefaults {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::PerCell(a), Self::PerCell(b)) => a.memo_eq(b),
            (Self::Edges(a), Self::Edges(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

openapp_geo::memo_eq_fields!(DocTableEdgeBorders {
    top,
    right,
    bottom,
    left,
    inside_horizontal,
    inside_vertical
});
