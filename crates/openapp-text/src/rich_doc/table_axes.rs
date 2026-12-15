//! Existing sparse-grid permutations retain original document axes and policies.
use super::*;
fn move_band<T>(values: &mut Vec<T>, from: u32, to: u32, len: u32) {
    let band: Vec<_> = values.drain(from as usize..(from + len) as usize).collect();
    values.splice(to as usize..to as usize, band);
}
fn valid_move(count: u32, from: u32, to: u32, len: u32) -> bool {
    len > 0
        && from != to
        && len <= count
        && from.checked_add(len).is_some_and(|end| end <= count)
        && to <= count - len
}
// SparseGridModel already owns the actual cell/span permutation. Validate
// intact original order FIRST: its general grid operation may otherwise drop a
// torn span. The document refuses instead of silently losing that source span.
fn intact<T: Eq>(old: &[T], new: &[T]) -> Option<usize> {
    let wanted = old.first()?;
    let first = new.iter().position(|id| id == wanted)?;
    new.get(first..first.checked_add(old.len())?)
        .filter(|ids| *ids == old)
        .map(|_| first)
}
impl RichDocModel {
    /// Move a contiguous original row band. `to` is post-removal, like the
    /// existing SparseGridModel move. IDs, contents, row minimums/split policies
    /// follow originals; header extent stays a logical leading-row count and
    /// named banding recomputes by ordinal. Torn/header-crossing spans, invalid
    /// bounds and no-ops refuse without revision. Use an existing native editor
    /// transaction when applying this model operation as an Undoable command.
    pub fn move_table_rows(&mut self, index: usize, from: u32, to: u32, len: u32) -> bool {
        let Some(table) = self.blocks.get(index).and_then(DocBlock::as_table) else {
            return false;
        };
        if !valid_move(table.rows, from, to, len) {
            return false;
        }
        let mut ids = table.row_ids.clone();
        move_band(&mut ids, from, to, len);
        for span in table.merged_spans() {
            let old =
                &table.row_ids[span.anchor.row as usize..(span.anchor.row + span.rows) as usize];
            let Some(start) = intact(old, &ids) else {
                return false;
            };
            if start < table.header_rows as usize
                && start + span.rows as usize > table.header_rows as usize
            {
                return false;
            }
        }
        let table = self.table_mut(index);
        table.grid.move_rows(from, to, len);
        table.row_ids = ids;
        move_band(&mut table.row_min_heights, from, to, len);
        move_band(&mut table.row_can_split, from, to, len);
        table.row_versions.clear();
        self.touch(index);
        let version = self.blocks[index].version();
        self.table_mut(index)
            .row_versions
            .insert(from.min(to), version);
        true
    }
    /// Column counterpart: original IDs/content and dense width weights follow
    /// the same sparse-grid permutation. Intact merged spans retain anchors;
    /// torn spans, invalid bounds and no-ops leave source/history unchanged.
    pub fn move_table_cols(&mut self, index: usize, from: u32, to: u32, len: u32) -> bool {
        let Some(table) = self.blocks.get(index).and_then(DocBlock::as_table) else {
            return false;
        };
        if !valid_move(table.cols, from, to, len) {
            return false;
        }
        let mut ids = table.col_ids.clone();
        move_band(&mut ids, from, to, len);
        for span in table.merged_spans() {
            let old =
                &table.col_ids[span.anchor.col as usize..(span.anchor.col + span.cols) as usize];
            if intact(old, &ids).is_none() {
                return false;
            }
        }
        let table = self.table_mut(index);
        table.grid.move_cols(from, to, len);
        table.col_ids = ids;
        move_band(&mut table.col_widths, from, to, len);
        table.col_versions.clear();
        self.touch(index);
        let version = self.blocks[index].version();
        self.table_mut(index)
            .col_versions
            .insert(from.min(to), version);
        true
    }
}

fn permutation<T: Eq>(old: &[T], new: &[T]) -> Option<Vec<u32>> {
    if old.len() != new.len() {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    new.iter()
        .map(|id| {
            let i = old.iter().position(|old| old == id)?;
            seen.insert(i).then_some(i as u32)
        })
        .collect()
}
fn reordered<T: Clone>(old: &[T], order: &[u32]) -> Vec<T> {
    order.iter().map(|&i| old[i as usize].clone()).collect()
}
impl RichDocModel {
    /// Apply the complete desired order of original row IDs in one atomic
    /// permutation. The application owns sorting/collation/key policy. Invalid,
    /// duplicate/foreign/missing IDs, torn/reversed/header-crossing merged spans
    /// refuse intact; identity is version-silent. All row policies follow IDs.
    pub fn reorder_table_rows(&mut self, table: BlockId, ids: &[RowId]) -> bool {
        let Some(index) = self.blocks.iter().position(|b| b.id() == table) else {
            return false;
        };
        let Some(t) = self.blocks[index].as_table() else {
            return false;
        };
        let Some(order) = permutation(&t.row_ids, ids) else {
            return false;
        };
        for span in t.merged_spans() {
            let old = &t.row_ids[span.anchor.row as usize..(span.anchor.row + span.rows) as usize];
            let Some(start) = intact(old, ids) else {
                return false;
            };
            if start < t.header_rows as usize && start + span.rows as usize > t.header_rows as usize
            {
                return false;
            }
        }
        if ids == t.row_ids {
            return true;
        }
        let t = self.table_mut(index);
        if !t.grid.reorder_rows(&order) {
            return false;
        }
        t.row_ids = ids.to_vec();
        t.row_min_heights = reordered(&t.row_min_heights, &order);
        t.row_can_split = reordered(&t.row_can_split, &order);
        t.row_versions.clear();
        self.touch(index);
        let version = self.blocks[index].version();
        let rows = self.table_mut(index).rows;
        self.table_mut(index)
            .row_versions
            .extend((0..rows).map(|i| (i, version)));
        true
    }
    /// Column counterpart. Original width weights, cells and IDs follow the
    /// desired order, without exposing intermediate invalid merged-cell states.
    pub fn reorder_table_cols(&mut self, table: BlockId, ids: &[ColId]) -> bool {
        let Some(index) = self.blocks.iter().position(|b| b.id() == table) else {
            return false;
        };
        let Some(t) = self.blocks[index].as_table() else {
            return false;
        };
        let Some(order) = permutation(&t.col_ids, ids) else {
            return false;
        };
        for span in t.merged_spans() {
            let old = &t.col_ids[span.anchor.col as usize..(span.anchor.col + span.cols) as usize];
            if intact(old, ids).is_none() {
                return false;
            }
        }
        if ids == t.col_ids {
            return true;
        }
        let t = self.table_mut(index);
        if !t.grid.reorder_cols(&order) {
            return false;
        }
        t.col_ids = ids.to_vec();
        t.col_widths = reordered(&t.col_widths, &order);
        t.col_versions.clear();
        self.touch(index);
        let version = self.blocks[index].version();
        let cols = self.table_mut(index).cols;
        self.table_mut(index)
            .col_versions
            .extend((0..cols).map(|i| (i, version)));
        true
    }
}
