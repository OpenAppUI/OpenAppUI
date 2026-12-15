use openapp_model::ModelChannels;
use openapp_model::{CellAddr, CellContent, CellValue, GridChange, SparseGridModel};
use std::{cell::Cell, rc::Rc};
#[test]
fn both_axes_are_published_once_for_large_metadata_without_cell_damage() {
    let model = Rc::new(SparseGridModel::<CellContent>::new());
    model.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(7)));
    let version = model.model_version();
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let weak = Rc::downgrade(&model);
    let _sub = model.subscribe(move |change| {
        assert!(matches!(change, GridChange::GeometryChanged));
        let m = weak.upgrade().unwrap();
        m.with_resize_metadata(|cols, rows| {
            assert_eq!(cols.len(), 16384);
            assert_eq!(rows.len(), 2048);
        });
        seen.set(seen.get() + 1);
    });
    model.update_resize_metadata((0..16384).map(|i| (i, 126.)), (0..2048).map(|i| (i, 30.)));
    assert_eq!(count.get(), 1);
    assert_eq!(model.model_version(), version);
    assert_eq!(
        model.cell(CellAddr::new(0, 0)),
        Some(CellContent::Value(CellValue::Int(7)))
    );
    model.update_resize_metadata((0..16384).map(|i| (i, 126.)), (0..2048).map(|i| (i, 30.)));
    assert_eq!(count.get(), 1);
}
#[test]
fn overrides_are_retained_and_duplicate_invalid_values_share_single_setter_semantics() {
    let model = SparseGridModel::<CellContent>::new();
    model.set_col_width(9, 200.);
    model.set_row_height(9, 50.);
    model.update_resize_metadata(
        [(1, 10.), (1, 180.), (2, f32::NAN)],
        [(1, 10.), (1, 40.), (2, f32::INFINITY)],
    );
    let scalar = SparseGridModel::<CellContent>::new();
    scalar.set_col_width(2, f32::NAN);
    scalar.set_row_height(2, f32::INFINITY);
    assert_eq!(model.col_width(1), 180.);
    assert_eq!(model.row_height(1), Some(40.));
    assert_eq!(model.col_width(2), scalar.col_width(2));
    assert_eq!(model.row_height(2), scalar.row_height(2));
    assert_eq!(model.col_width(9), 200.);
    assert_eq!(model.row_height(9), Some(50.));
}
#[test]
fn an_interrupted_input_iterator_publishes_neither_axis() {
    let model = SparseGridModel::<CellContent>::new();
    model.set_col_width(1, 100.);
    model.set_row_height(1, 40.);
    let broken = (0..3).map(|i| {
        if i == 2 {
            panic!("staging interrupted");
        }
        (i, 80.)
    });
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || model.update_resize_metadata([(1, 200.)], broken)
    ))
    .is_err());
    assert_eq!(model.col_width(1), 100.);
    assert_eq!(model.row_height(1), Some(40.));
    assert_eq!(model.row_height(0), None);
}
