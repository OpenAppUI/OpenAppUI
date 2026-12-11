//! Projected sheet writes retain the existing source owner and transaction.
use openapp_grid::{ReactiveCells, ReactiveSheetModel};
use openapp_model::{CellAddr, CellContent, CellValue, ModelChannels, SparseGridModel};
use openapp_platform::{query::Query, Key};
use openapp_widget::WidgetApp;
use openapp_widgets::SheetView;
use std::{cell::Cell, rc::Rc};

#[test]
fn projected_paste_publishes_one_complete_batch() {
    crate::common::on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            let model = Rc::new(SparseGridModel::new());
            let a = CellAddr::new(0, 0);
            let b = CellAddr::new(0, 1);
            let calls = Rc::new(Cell::new(0));
            let seen = calls.clone();
            let weak = Rc::downgrade(&model);
            let _subscription = model.subscribe(move |_| {
                let model = weak.upgrade().unwrap();
                assert_eq!(
                    model.cell(a),
                    Some(CellContent::Value(CellValue::Text("first".into())))
                );
                assert_eq!(
                    model.cell(b),
                    Some(CellContent::Value(CellValue::Text("second".into())))
                );
                seen.set(seen.get() + 1);
            });
            let view = SheetView::from_shared_model(model).paste_content(move |anchor, _| {
                assert_eq!(anchor, a);
                Some(vec![(a, "first".into()), (b, "second".into())])
            });
            openapp_platform::Clipboard::set_text("application-owned source").unwrap();
            assert!(matches!(
                view.paste_at(a),
                openapp_widgets::PasteOutcome::Applied { cells: 2 }
            ));
            assert_eq!(calls.get(), 1, "no observer sees a half-written paste");
        })
    });
}

#[test]
fn delete_uses_formula_source_owner_and_recomputes_dependents() {
    crate::common::on_main(|| {
        let cells = Rc::new(ReactiveCells::default());
        let a = CellAddr::new(0, 0);
        let b = CellAddr::new(0, 1);
        // This tiny app fixture owns input interpretation; the framework does
        // not introduce a formula language or a second dependency engine.
        let model = Rc::new(
            ReactiveSheetModel::new(cells.clone(), |cells, addr, raw| {
                cells.set_cell(addr, CellValue::Text(raw.to_owned()));
            })
            .unwrap(),
        );
        model.set_input(a, "7");
        let precedent = cells.observe_cell(a);
        cells.set_derived_cell(b, move || CellValue::Text(format!("<{}>", precedent.get())));
        model.observe(b);
        let data = model.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(SheetView::new(data.clone()).clear_content(move |_| vec![a]))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 420.,
            height: 220.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let target = h
            .find(Query::role(openapp_a11y::AxRole::Cell, Some("7")))
            .unique_ax()
            .unwrap();
        h.click_hit(&target);
        h.press_key(Key::Delete);
        h.tick_until_idle();
        assert_eq!(
            model.source(a).as_deref(),
            Some(""),
            "clear is a source edit, not a calculated-cache write"
        );
        assert_eq!(
            model.model().cell(b),
            Some(CellContent::Value(CellValue::Text("<>".into())))
        );
        model.set_input(a, "9");
        h.tick_until_idle();
        assert_eq!(
            model.model().cell(b),
            Some(CellContent::Value(CellValue::Text("<9>".into())))
        );
    });
}

#[test]
fn formula_bar_and_live_session_commit_through_the_retained_source_owner() {
    crate::common::on_main(|| {
        let cells = Rc::new(ReactiveCells::default());
        let a = CellAddr::new(0, 0);
        let b = CellAddr::new(0, 1);
        let model = Rc::new(
            ReactiveSheetModel::new(cells.clone(), |cells, addr, raw| {
                cells.set_cell(addr, CellValue::Text(raw.to_owned()));
            })
            .unwrap(),
        );
        model.set_input(a, "7");
        let precedent = cells.observe_cell(a);
        cells.set_derived_cell(b, move || CellValue::Text(format!("<{}>", precedent.get())));
        model.observe(b);
        let slot = Rc::new(std::cell::RefCell::new(None));
        let store = slot.clone();
        let data = model.clone();
        let mut h = openapp_widgets_testkit::mount(
            openapp_geo::Size {
                width: 420.,
                height: 220.,
            },
            move || {
                let view = SheetView::new(data);
                view.commit_formula_bar("8".into());
                *store.borrow_mut() = Some(view.edit_session());
                view
            },
        );
        assert_eq!(model.source(a).as_deref(), Some("8"));
        assert_eq!(
            model.model().cell(b),
            Some(CellContent::Value(CellValue::Text("<8>".into())))
        );
        let target = h
            .find(Query::role(openapp_a11y::AxRole::Cell, Some("8")))
            .unique_ax()
            .unwrap();
        h.click_hit(&target);
        h.press_key(Key::F2);
        h.tick_until_idle();
        let session = slot.borrow().clone().unwrap();
        assert!(session.is_editing());
        h.chord(
            openapp_platform::Modifiers::ACCELERATOR,
            Key::Character("a".into()),
        );
        h.type_str("9");
        h.tick_until_idle();
        assert_eq!(session.text(), "9");
        assert!(session.commit());
        h.tick_until_idle();
        assert!(!session.is_editing());
        assert_eq!(
            model.source(a).as_deref(),
            Some("9"),
            "session commit edits source, not the calculated cache"
        );
        assert_eq!(
            model.model().cell(b),
            Some(CellContent::Value(CellValue::Text("<9>".into())))
        );
        model.set_input(a, "10");
        h.tick_until_idle();
        assert_eq!(
            model.model().cell(b),
            Some(CellContent::Value(CellValue::Text("<10>".into())))
        );
    });
}
