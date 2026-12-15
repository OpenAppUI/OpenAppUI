//! Exact source replay is distinct from normalizing table authoring.
use super::*;
/// Raw original-table geometry. Values are retained source, not resolved pixels.
/// Fill stores weights, Fixed stores lengths, and FitContent keeps an inactive
/// vector. A restore validates every field before publishing any of them.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DocTableGeometry {
    /// Active native sizing policy.
    pub sizing: TableSizing,
    /// One positive finite stored measure per original column. Replay is independent
    /// of the minimum used by interactive divider resizing.
    pub widths: Vec<f32>,
    /// Finite signed leading offset. Negative values deliberately outdent the table;
    /// native preparation retains that signed origin without rewriting source.
    pub x_offset: f32,
}
impl DocTable {
    /// Exact raw geometry, including inactive weights and leading offset.
    pub fn geometry_source(&self) -> DocTableGeometry {
        DocTableGeometry {
            sizing: self.sizing,
            widths: self.col_widths.clone(),
            x_offset: self.x_offset,
        }
    }
}
impl RichDocModel {
    /// Restore one bounded original source record without relative normalization.
    /// Same-value writes are accepted/version-silent; malformed input is refused
    /// before mutation. Cells, axes, styles and the table identity are retained.
    #[must_use]
    pub fn restore_table_geometry(&mut self, table: BlockId, source: &DocTableGeometry) -> bool {
        if !source.x_offset.is_finite() || source.widths.iter().any(|w| !w.is_finite() || *w <= 0.0)
        {
            return false;
        }
        let Some(index) = self.blocks.iter().position(|b| b.id() == table) else {
            return false;
        };
        let Some(original) = self.blocks[index].as_table() else {
            return false;
        };
        if source.widths.len() != original.cols as usize
            || source.widths.iter().map(|w| f64::from(*w)).sum::<f64>() > f64::from(f32::MAX)
        {
            return false;
        }
        if original.geometry_source() == *source {
            return true;
        }
        let t = self.table_mut(index);
        t.sizing = source.sizing;
        t.col_widths = source.widths.clone();
        t.x_offset = source.x_offset;
        self.touch(index);
        let version = self.blocks[index].version();
        let t = self.table_mut(index);
        for col in 0..t.cols {
            t.col_versions.insert(col, version);
        }
        true
    }
    /// Change only leading offset. Active sizing and all stored widths survive.
    #[must_use]
    pub fn set_table_offset(&mut self, table: BlockId, offset: f32) -> bool {
        let Some(t) = self
            .blocks
            .iter()
            .find(|b| b.id() == table)
            .and_then(DocBlock::as_table)
        else {
            return false;
        };
        let mut source = t.geometry_source();
        source.x_offset = offset;
        self.restore_table_geometry(table, &source)
    }
}

impl DocTableGeometry {
    /// Construct this retained input from its complete explicit source values.
    /// Validation remains with the existing receiving model or renderer.
    pub fn new(sizing: TableSizing, widths: Vec<f32>, x_offset: f32) -> Self {
        Self {
            sizing,
            widths,
            x_offset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_fill_replay_does_not_normalize_floor_skew() {
        let mut m = RichDocModel::new();
        let id = m.push_table(2, 2);
        let at = m.blocks().position(|b| b.id() == id).unwrap();
        assert!(m.set_table_sizing(at, TableSizing::Fill, &[1.0, 500.0]));
        let raw = m.block(at).as_table().unwrap().geometry_source();
        for _ in 0..5 {
            assert!(m.restore_table_geometry(id, &raw));
            assert_eq!(m.block(at).as_table().unwrap().geometry_source(), raw);
        }
        let v = m.version();
        assert!(m.restore_table_geometry(id, &raw));
        assert_eq!(m.version(), v);
        assert!(m.set_table_offset(id, 23.0));
        let moved = m.block(at).as_table().unwrap().geometry_source();
        assert_eq!(moved.widths, raw.widths);
        assert_eq!(moved.sizing, raw.sizing);
        let mut bad = moved.clone();
        bad.widths[0] = f32::NAN;
        assert!(!m.restore_table_geometry(id, &bad));
        assert_eq!(m.block(at).as_table().unwrap().geometry_source(), moved);
    }
    #[test]
    fn exact_fit_columns_accept_rounding_but_refuse_real_overflow() {
        let setup = (crate::PageSetup::default())
            .with_page_width(624.0)
            .with_margin_left(0.0)
            .with_margin_right(0.0)
            .with_columns(PageColumns::Explicit(
                vec![
                    PageColumn {
                        width: 1584.0 / 15.0,
                        gap_after: 0.0,
                    },
                    PageColumn {
                        width: 7776.0 / 15.0,
                        gap_after: 77.0,
                    },
                ]
                .into(),
            ));
        assert_eq!(setup.clone().normalized(), Some(setup.clone()));
        let mut bad = setup;
        bad.page_width = 623.99;
        assert!(bad.normalized().is_none());
    }
}
