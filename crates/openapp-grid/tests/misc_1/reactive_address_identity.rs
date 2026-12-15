use openapp_grid::model::reactive_cells::ReactiveCells;
use openapp_model::{CellAddr, CellValue};
use openapp_signals::{derived, SignalRuntime};
use std::rc::Rc;

#[test]
fn subscribers_follow_every_producer_transition_and_old_formulas_are_reclaimed() {
    openapp_test_worker::on_main(|| {
        let cells = ReactiveCells::default();
        let a = CellAddr::new(0, 0);
        cells.set_cell(a, 1i64.into());
        let original = cells.observe_cell(a);
        let captured = original.clone();
        let dependent = derived(move || captured.get());
        let baseline = SignalRuntime::derived_count();
        for value in [7i64, 9, 11] {
            cells.set_derived_cell(a, move || value.into());
            SignalRuntime::flush();
            assert_eq!(original.get(), CellValue::from(value));
            assert_eq!(dependent.get(), CellValue::from(value));
        }
        let formulas = SignalRuntime::derived_count();
        cells.set_cell(a, 13i64.into());
        SignalRuntime::flush();
        assert_eq!(original.get(), CellValue::from(13i64));
        assert_eq!(dependent.get(), CellValue::from(13i64));
        assert!(SignalRuntime::derived_count() < formulas);
        assert!(SignalRuntime::derived_count() <= baseline + 1);
    });
}

#[test]
fn formulas_can_observe_fresh_precedents_during_registration() {
    openapp_test_worker::on_main(|| {
        let cells = Rc::new(ReactiveCells::default());
        let weak = Rc::downgrade(&cells);
        cells.set_derived_cell(CellAddr::new(0, 1), move || {
            weak.upgrade()
                .unwrap()
                .observe_cell(CellAddr::new(0, 0))
                .get()
        });
        cells.set_cell(CellAddr::new(0, 0), 42i64.into());
        SignalRuntime::flush();
        assert_eq!(
            cells.observe_cell(CellAddr::new(0, 1)).get(),
            CellValue::from(42i64)
        );
    });
}

#[test]
fn replacing_a_dirty_formula_reconnects_a_dirty_downstream_once() {
    openapp_test_worker::on_main(|| {
        use std::cell::Cell;
        let cells = ReactiveCells::default();
        let source = CellAddr::new(0, 0);
        let formula = CellAddr::new(0, 1);
        cells.set_cell(source, 1i64.into());
        let input = cells.observe_cell(source);
        cells.set_derived_cell(formula, move || input.get());
        let observed = cells.observe_cell(formula);
        let runs = Rc::new(Cell::new(0));
        let counter = runs.clone();
        let dependent = derived(move || {
            counter.set(counter.get() + 1);
            observed.get()
        });
        SignalRuntime::flush();
        let baseline = runs.get();
        let count = SignalRuntime::derived_count();
        cells.set_cell(source, 2i64.into());
        let input = cells.observe_cell(source);
        cells.set_derived_cell(formula, move || match input.get() {
            CellValue::Int(v) => CellValue::Int(v * 10),
            other => other,
        });
        cells.set_cell(source, 3i64.into());
        SignalRuntime::flush();
        assert_eq!(dependent.get(), CellValue::Int(30));
        assert_eq!(runs.get(), baseline + 1);
        assert_eq!(SignalRuntime::derived_count(), count);
    });
}

#[test]
fn nested_literal_writes_publish_the_latest_commit() {
    openapp_test_worker::on_main(|| {
        use openapp_model::{ModelChannels, SparseGridModel};
        use std::cell::{Cell, RefCell};
        let model = SparseGridModel::new();
        let owner = Rc::new(RefCell::new(std::rc::Weak::<ReactiveCells>::new()));
        let target = owner.clone();
        let once = Cell::new(false);
        let addr = CellAddr::new(0, 0);
        let _sub = model.subscribe(move |_| {
            if !once.replace(true) {
                target
                    .borrow()
                    .upgrade()
                    .unwrap()
                    .set_cell(addr, CellValue::Int(2));
            }
        });
        let cells = Rc::new(ReactiveCells::from_model(model));
        *owner.borrow_mut() = Rc::downgrade(&cells);
        let observed = cells.observe_cell(addr);
        cells.set_cell(addr, CellValue::Int(1));
        assert_eq!(observed.get(), CellValue::Int(2));
        cells.retire_registry_row_for_test(0);
        assert_eq!(cells.observe_cell(addr).get(), observed.get());
    });
}

#[test]
fn typed_sheet_commits_preserve_variants_without_calling_the_parser() {
    openapp_test_worker::on_main(|| {
        use openapp_grid::{__private::CellWriter, ReactiveSheetModel};
        use openapp_model::CellContent;
        let cells = Rc::new(ReactiveCells::default());
        let sheet = ReactiveSheetModel::new(cells.clone(), |_, _, _| {
            panic!("typed write reached parser")
        })
        .unwrap();
        for value in [
            CellValue::Text("001".into()),
            CellValue::Bool(true),
            CellValue::Float(1.0),
        ] {
            let addr = CellAddr::new(0, 0);
            sheet.set_cell(addr, CellContent::Value(value.clone()));
            SignalRuntime::flush();
            assert_eq!(cells.observe_cell(addr).get(), value);
            assert_eq!(sheet.model().cell(addr), Some(CellContent::Value(value)));
        }
    });
}

#[test]
fn raw_sheet_input_keeps_the_original_source_for_the_application_parser() {
    openapp_test_worker::on_main(|| {
        use openapp_grid::{__private::CellWriter, ReactiveSheetModel};
        use openapp_model::CellContent;
        let cells = Rc::new(ReactiveCells::default());
        let sheet = ReactiveSheetModel::new(cells.clone(), |cells, addr, raw| {
            assert_eq!(raw, "001");
            cells.set_cell(addr, CellValue::Int(raw.parse().unwrap()));
        })
        .unwrap();
        let addr = CellAddr::new(0, 0);
        CellWriter::set_input(
            &sheet,
            addr,
            "001",
            CellContent::Value(CellValue::Text("001".into())),
        );
        assert_eq!(sheet.source(addr).as_deref(), Some("001"));
        assert_eq!(cells.observe_cell(addr).get(), CellValue::Int(1));
    });
}

#[test]
fn sheet_structure_has_one_owner_for_sources_observations_and_render_cells() {
    openapp_test_worker::on_main(|| {
        use openapp_grid::ReactiveSheetModel;
        use openapp_model::CellContent;
        for rows in [true, false] {
            let addr = |index| {
                if rows {
                    CellAddr::new(index, 0)
                } else {
                    CellAddr::new(0, index)
                }
            };
            let cells = Rc::new(ReactiveCells::default());
            let sheet = ReactiveSheetModel::new(cells.clone(), |cells, a, text| {
                cells.set_cell(a, CellValue::from(text))
            })
            .unwrap();
            sheet.set_input(addr(0), "KEEP");
            sheet.set_input(addr(1), "SECOND");
            let held = cells.observe_cell(addr(0));
            SignalRuntime::flush();
            let model = sheet.model();
            if rows {
                model.insert_rows(0, 1);
            } else {
                model.insert_cols(0, 1);
            }
            SignalRuntime::flush();
            assert_eq!(model.cell(addr(0)), None);
            assert_eq!(sheet.source(addr(1)).as_deref(), Some("KEEP"));
            assert_eq!(cells.observe_cell(addr(1)).id(), held.id());
            if rows {
                model.move_rows(1, 3, 1);
            } else {
                model.move_cols(1, 3, 1);
            }
            assert_eq!(sheet.source(addr(3)).as_deref(), Some("KEEP"));
            assert!(if rows {
                model.reorder_rows(&[3, 1, 2, 0])
            } else {
                model.reorder_cols(&[3, 1, 2, 0])
            });
            SignalRuntime::flush();
            assert_eq!(sheet.source(addr(0)).as_deref(), Some("KEEP"));
            assert_eq!(cells.observe_cell(addr(0)).id(), held.id());
            sheet.set_input(addr(0), "UPDATED");
            SignalRuntime::flush();
            assert_eq!(held.peek(), CellValue::from("UPDATED"));
            assert_eq!(
                model.cell(addr(0)),
                Some(CellContent::Value(CellValue::from("UPDATED")))
            );
            if rows {
                model.remove_rows(0, 1);
            } else {
                model.remove_cols(0, 1);
            }
            SignalRuntime::flush();
            assert_eq!(sheet.source(addr(0)).as_deref(), Some("SECOND"));
            assert_eq!(
                model.cell(addr(0)),
                Some(CellContent::Value(CellValue::from("SECOND")))
            );
            // An externally retained deleted observation stays readable, but cannot publish.
            assert_eq!(held.peek(), CellValue::from("UPDATED"));
            assert_eq!(model.cell(addr(2)), None);
        }
    });
}

#[test]
fn nan_formula_results_publish_without_subscribing_to_the_render_model() {
    openapp_test_worker::on_main(|| {
        use openapp_grid::ReactiveSheetModel;
        use openapp_model::CellContent;
        let cells = Rc::new(ReactiveCells::default());
        let sheet = ReactiveSheetModel::new(cells.clone(), |_, _, _| {}).unwrap();
        let source = openapp_signals::Signal::new(1.0_f64);
        let dependency = source.clone();
        let addr = CellAddr::new(0, 0);
        cells.set_derived_cell(addr, move || CellValue::Float(dependency.get()));
        sheet.observe(addr);
        SignalRuntime::flush();
        source.set(f64::NAN);
        SignalRuntime::flush();
        assert!(
            matches!(sheet.model().cell(addr),Some(CellContent::Value(CellValue::Float(v))) if v.is_nan())
        );
        let version = sheet.model().model_version();
        source.set(f64::NAN);
        SignalRuntime::flush();
        assert_eq!(sheet.model().model_version(), version);
        source.set(2.0);
        SignalRuntime::flush();
        assert_eq!(
            sheet.model().cell(addr),
            Some(CellContent::Value(CellValue::Float(2.0)))
        );
    });
}

#[test]
fn admitted_sheet_reorder_handles_independent_dependency_spans() {
    openapp_test_worker::on_main(|| {
        use openapp_grid::ReactiveSheetModel;
        use openapp_model::{CellRect, SparseGridModel};
        let storage = SparseGridModel::new();
        storage.merge(CellRect::new(0, 0, 1, 0)).unwrap();
        let cells = Rc::new(ReactiveCells::from_model(storage));
        let sheet = ReactiveSheetModel::new(cells.clone(), |cells, addr, text| {
            cells.set_cell(addr, CellValue::from(text))
        })
        .unwrap();
        sheet.set_input(CellAddr::new(0, 0), "A");
        sheet.set_input(CellAddr::new(1, 0), "B");
        SignalRuntime::flush();
        assert!(sheet.model().reorder_rows(&[1, 0]));
        SignalRuntime::flush();
        assert_eq!(sheet.source(CellAddr::new(0, 0)).as_deref(), Some("B"));
        assert_eq!(
            cells.observe_cell(CellAddr::new(0, 0)).get(),
            CellValue::from("B")
        );
    });
}
