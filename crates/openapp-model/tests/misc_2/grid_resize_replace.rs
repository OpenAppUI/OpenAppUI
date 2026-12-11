use openapp_model::ModelChannels;
use openapp_model::{CellAddr, CellContent, CellValue, GridChange, SparseGridModel};
use std::{cell::Cell, rc::Rc};
#[test]
fn replacement_clears_absent_resize_keys_without_touching_cells() {
    let m = Rc::new(SparseGridModel::<CellContent>::new());
    m.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(7)));
    m.set_col_width(2, 140.);
    m.set_row_height(4, 50.);
    let version = m.model_version();
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let weak = Rc::downgrade(&m);
    let _sub = m.subscribe(move |change| {
        assert!(matches!(change, GridChange::GeometryChanged));
        let m = weak.upgrade().unwrap();
        m.with_resize_metadata(|cols, rows| {
            assert!(!cols.contains_key(&2));
            assert!(rows.is_empty());
        });
        seen.set(seen.get() + 1);
    });
    m.replace_resize_metadata([(3, 160.)], []);
    m.with_resize_metadata(|cols, rows| {
        assert_eq!(cols.get(&3), Some(&160.));
        assert!(rows.is_empty());
    });
    assert_eq!(count.get(), 1);
    m.replace_resize_metadata([(3, 160.)], []);
    assert_eq!(count.get(), 1);
    m.replace_resize_metadata([], []);
    m.with_resize_metadata(|cols, rows| assert!(cols.is_empty() && rows.is_empty()));
    assert_eq!(count.get(), 2);
    assert_eq!(m.model_version(), version);
    assert_eq!(
        m.cell(CellAddr::new(0, 0)),
        Some(CellContent::Value(CellValue::Int(7)))
    );
}
