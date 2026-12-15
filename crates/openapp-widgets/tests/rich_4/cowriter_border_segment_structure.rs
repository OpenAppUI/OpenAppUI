//! Original segment topology survives native structural edits and adoption.
use openapp_geo::LayoutDirection;
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::*;
fn raw() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_table(3, 2);
    m
}
fn green() -> DocCellBorder {
    DocCellBorder::Solid {
        color: Color::rgb(30, 180, 60),
        width: 6.0,
    }
}
#[test]
fn deleting_an_original_axis_prunes_only_its_referenced_segment_intent() {
    let mut m = raw();
    let (table, removed, retained) = {
        let t = m.block(0).as_table().unwrap();
        (
            t.id(),
            t.border_segment(
                CellAddr::new(1, 0),
                DocCellSide::Right,
                LayoutDirection::Ltr,
            )
            .unwrap(),
            t.border_segment(
                CellAddr::new(2, 0),
                DocCellSide::Right,
                LayoutDirection::Ltr,
            )
            .unwrap(),
        )
    };
    m.set_table_border_segments(
        table,
        &[(removed, Some(green())), (retained, Some(green()))],
    )
    .unwrap();
    assert!(m.delete_row(0, 1));
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.border_segment_policy(&removed), None);
    assert_eq!(t.border_segment_policy(&retained), Some(green()));
    assert_eq!(t.border_segments().len(), 1);
    assert!(m.delete_col(0, 1));
    assert!(m.block(0).as_table().unwrap().border_segments().is_empty());
}
#[test]
fn whole_table_clipboard_remaps_every_segment_axis_and_keeps_owned_original_properties() {
    let mut m = raw();
    let (table, key) = {
        let t = m.block(0).as_table().unwrap();
        (
            t.id(),
            t.border_segment(
                CellAddr::new(1, 0),
                DocCellSide::Right,
                LayoutDirection::Ltr,
            )
            .unwrap(),
        )
    };
    m.set_table_border_segments(table, &[(key, Some(green()))])
        .unwrap();
    let clip = m.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
    );
    assert!(clip.has_atomic_blocks());
    m.insert_slice(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        &clip,
    );
    let copied = m
        .blocks()
        .filter_map(DocBlock::as_table)
        .find(|t| t.id() != table)
        .unwrap();
    let copied_key = copied
        .border_segment(
            CellAddr::new(1, 0),
            DocCellSide::Right,
            LayoutDirection::Ltr,
        )
        .unwrap();
    assert_ne!(key, copied_key);
    assert_eq!(copied.border_segment_policy(&copied_key), Some(green()));
    assert_eq!(copied.border_segments().len(), 1);
    assert_eq!(
        m.block(0).as_table().unwrap().border_segment_policy(&key),
        Some(green())
    );
    let mut other = raw();
    drop(m);
    other.insert_slice(
        DocCaret {
            block: 1,
            pos: BytePos(0),
        },
        &clip,
    );
    let copied = other
        .blocks()
        .filter_map(DocBlock::as_table)
        .nth(1)
        .unwrap();
    let key = copied
        .border_segment(
            CellAddr::new(1, 0),
            DocCellSide::Right,
            LayoutDirection::Ltr,
        )
        .unwrap();
    assert_eq!(copied.border_segment_policy(&key), Some(green()));
}
#[test]
fn hidden_original_relations_survive_insert_move_merge_split_and_public_reconstruction() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = raw();
        let (table, key) = {
            let t = m.block(0).as_table().unwrap();
            (
                t.id(),
                t.border_segment(
                    CellAddr::new(0, 0),
                    DocCellSide::Bottom,
                    LayoutDirection::Ltr,
                )
                .unwrap(),
            )
        };
        m.set_table_border_segments(table, &[(key, Some(green()))])
            .unwrap();
        assert!(m.insert_row(0, 1));
        let t = m.block(0).as_table().unwrap();
        let inserted = t.row_id(1).unwrap();
        assert_ne!(
            t.border_segment(
                CellAddr::new(0, 0),
                DocCellSide::Bottom,
                LayoutDirection::Ltr
            ),
            Some(key)
        );
        assert_eq!(t.border_segment_policy(&key), Some(green()));
        assert_eq!(
            t.border_segment_policy(
                &t.border_segment(
                    CellAddr::new(0, 0),
                    DocCellSide::Bottom,
                    LayoutDirection::Ltr
                )
                .unwrap()
            ),
            None
        );
        assert!(m.delete_row(0, 1));
        assert!(m.block(0).as_table().unwrap().row_index(inserted).is_none());
        assert_eq!(
            m.block(0).as_table().unwrap().border_segment(
                CellAddr::new(0, 0),
                DocCellSide::Bottom,
                LayoutDirection::Ltr
            ),
            Some(key)
        );
        assert!(m.move_table_rows(0, 1, 2, 1));
        assert_ne!(
            m.block(0).as_table().unwrap().border_segment(
                CellAddr::new(0, 0),
                DocCellSide::Bottom,
                LayoutDirection::Ltr
            ),
            Some(key)
        );
        assert!(m.move_table_rows(0, 2, 1, 1));
        assert!(m.merge_table_cells(
            0,
            openapp_model::CellRect {
                r0: 0,
                c0: 0,
                r1: Some(1),
                c1: Some(0)
            }
        ));
        let mut index = DocLayoutIndex::new();
        index.relayout(&m, &TextStyle::plain(12.0, Color::rgb(0, 0, 0)), 300.0);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table")
        };
        assert!(
            rows.iter()
                .flat_map(|r| &r.cells)
                .all(|cell| cell.border_segments.is_empty()),
            "interior source intent stays hidden, not deleted"
        );
        assert_eq!(
            m.block(0).as_table().unwrap().border_segment_policy(&key),
            Some(green())
        );
        assert!(m.unmerge_table_cell(0, CellAddr::new(0, 0)));
        index.relayout(&m, &TextStyle::plain(12.0, Color::rgb(0, 0, 0)), 300.0);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table")
        };
        assert_eq!(
            rows.iter()
                .flat_map(|r| &r.cells)
                .flat_map(|c| &c.border_segments)
                .filter(|s| s.border == green())
                .count(),
            2
        );
        let saved = m.block(0).as_table().unwrap().clone();
        let records = saved.border_segments();
        drop(m);
        let mut restored = raw();
        let target = restored.block(0).as_table().unwrap();
        let map_row = |id| target.row_id(saved.row_index(id).unwrap()).unwrap();
        let map_col = |id| target.col_id(saved.col_index(id).unwrap()).unwrap();
        let row_edge = |edge| match edge {
            DocTableBoundary::Before(a) => DocTableBoundary::Before(map_row(a)),
            DocTableBoundary::Between(a, b) => DocTableBoundary::Between(map_row(a), map_row(b)),
            DocTableBoundary::After(a) => DocTableBoundary::After(map_row(a)),
        };
        let col_edge = |edge| match edge {
            DocTableBoundary::Before(a) => DocTableBoundary::Before(map_col(a)),
            DocTableBoundary::Between(a, b) => DocTableBoundary::Between(map_col(a), map_col(b)),
            DocTableBoundary::After(a) => DocTableBoundary::After(map_col(a)),
        };
        let edits: Vec<_> = records
            .into_iter()
            .map(|(key, border)| {
                (
                    match key {
                        DocTableBorderSegment::Horizontal { row, column } => {
                            DocTableBorderSegment::Horizontal {
                                row: row_edge(row),
                                column: map_col(column),
                            }
                        }
                        DocTableBorderSegment::Vertical { row, column } => {
                            DocTableBorderSegment::Vertical {
                                row: map_row(row),
                                column: col_edge(column),
                            }
                        }
                    },
                    Some(border),
                )
            })
            .collect();
        let id = target.id();
        restored.set_table_border_segments(id, &edits).unwrap();
        assert_eq!(
            restored
                .block(0)
                .as_table()
                .unwrap()
                .border_segments()
                .len(),
            1
        );
    });
}
