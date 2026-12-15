//! The application edit-admission seam protects the shared source mutation path.
use crate::sheet_policy;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_widgets::SheetView;
use std::{cell::Cell, rc::Rc};
#[test]
fn rejected_formula_commits_leave_model_and_source_buffer_unchanged() {
    crate::common::on_main(|| {
        let model = Rc::new(SparseGridModel::new());
        let addr = CellAddr::new(0, 0);
        model.set_cell(addr, CellContent::Value(CellValue::Int(3)));
        let allow = Rc::new(Cell::new(false));
        let calls = Rc::new(Cell::new(0));
        let flag = allow.clone();
        let seen = calls.clone();
        let view = SheetView::from_shared_model(model.clone()).interaction_policy(
            std::rc::Rc::new(sheet_policy::Policy::edit(move |a| {
                assert_eq!(a, addr);
                seen.set(seen.get() + 1);
                flag.get()
            })),
        );
        view.commit_formula_bar("99".into());
        assert_eq!(
            model.cell(addr),
            Some(CellContent::Value(CellValue::Int(3)))
        );
        assert_eq!(view.formula_bar_buffer_signal().get(), "3");
        allow.set(true);
        view.commit_formula_bar("4".into());
        assert_eq!(
            model.cell(addr),
            Some(CellContent::Value(CellValue::Text("4".into())))
        );
        assert_eq!(calls.get(), 2);
    });
}
