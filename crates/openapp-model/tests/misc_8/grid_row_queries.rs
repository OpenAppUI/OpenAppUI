use openapp_model::{CellAddr, CellContent, GridChange, ModelChannels, SparseGridModel};
use std::{cell::Cell, rc::Rc};
#[test]
fn row_queries_are_strict_sparse_and_cover_extreme_addresses_and_stored_empties() {
    let m = SparseGridModel::<CellContent>::new();
    for (row, col) in [(7, 0), (7, 8), (7, u32::MAX), (u32::MAX, u32::MAX)] {
        m.set_cell(CellAddr::new(row, col), CellContent::Empty);
    }
    assert_eq!(m.row_cell_before(7, 0), None);
    assert_eq!(m.row_cell_after(7, 0).unwrap().0, CellAddr::new(7, 8));
    assert_eq!(
        m.row_cell_before(7, u32::MAX).unwrap().0,
        CellAddr::new(7, 8)
    );
    assert_eq!(m.row_cell_after(7, u32::MAX), None);
    assert_eq!(m.row_cell_before(u32::MAX, u32::MAX), None);
    assert_eq!(m.row_cell_after(6, 0), None);
    assert_eq!(m.occupied_cell_count(), 4);
    assert_eq!(m.model_version(), 4);
}
#[test]
fn point_updates_publish_a_consistent_index_to_reentrant_readers_and_snapshots_are_independent() {
    let m = Rc::new(SparseGridModel::<u32>::new());
    m.set_cell(CellAddr::new(4, 8), 1);
    assert_eq!(m.row_cell_before(4, 9).unwrap().1, 1);
    let snapshot = m.deep_clone();
    let weak = Rc::downgrade(&m);
    let seen = Rc::new(Cell::new(0));
    let count = seen.clone();
    let _sub = m.subscribe(move |change| {
        if matches!(change, GridChange::CellUpdated { .. }) {
            let m = weak.upgrade().unwrap();
            assert_eq!(m.row_cell_before(4, 9).unwrap().1, 2);
            count.set(count.get() + 1);
        }
    });
    m.set_cell(CellAddr::new(4, 8), 2);
    assert_eq!(seen.get(), 1);
    assert_eq!(snapshot.row_cell_before(4, 9).unwrap().1, 1);
    m.set_cell(CellAddr::new(4, 3), 3);
    assert_eq!(m.row_cell_after(4, 0).unwrap().0.col, 3);
    assert_eq!(snapshot.row_cell_after(4, 0).unwrap().0.col, 8);
}
#[test]
fn indexed_queries_follow_row_and_column_remaps_like_an_independent_linear_storage_walk() {
    let m = SparseGridModel::<u32>::new();
    for (r, c) in [(1, 2), (4, 8), (6, 12), (15, 1), (20, 19)] {
        m.set_cell(CellAddr::new(r, c), r * 100 + c);
    }
    let check = || {
        for row in 0..32 {
            for col in 0..32 {
                let before = (0..col).rev().find_map(|c| {
                    m.cell(CellAddr::new(row, c))
                        .map(|v| (CellAddr::new(row, c), v))
                });
                let after = (col + 1..32).find_map(|c| {
                    m.cell(CellAddr::new(row, c))
                        .map(|v| (CellAddr::new(row, c), v))
                });
                assert_eq!(m.row_cell_before(row, col), before);
                assert_eq!(m.row_cell_after(row, col), after);
            }
        }
    };
    check();
    m.insert_rows(4, 2);
    check();
    m.insert_cols(2, 3);
    check();
    m.move_rows(1, 10, 2);
    check();
    m.move_cols(5, 15, 2);
    check();
    m.remove_rows(6, 3);
    check();
    m.remove_cols(4, 2);
    check();
}
