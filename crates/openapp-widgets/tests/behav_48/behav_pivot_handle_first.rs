//! A pivot view's handle exists before the view: made with
//! `PivotViewHandle::new()`, given with `.with_handle(&h)`, inert until the
//! view mounts. Its signal accessors mint nothing per call: unattached they
//! return one cached signal per accessor, attached the view's own.
use openapp_geo::Size;
use openapp_model::*;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::SignalRuntime;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{PivotView, PivotViewHandle};
use std::{cell::RefCell, rc::Rc};

type Row = (u64, String, i64);
fn model() -> PivotModel<u64> {
    let mut fields = PivotFields::new();
    let team = fields.field("Team", |r: &Row| r.1.clone());
    let amount = fields.field("Amount", |r: &Row| r.2);
    PivotModel::from_fields(
        Rc::new(VecModel::from(vec![
            (1u64, "Support".to_owned(), 25i64),
            (2, "Sales".to_owned(), 40),
        ])),
        fields,
        |r| r.0,
        PivotSpec::grouped(vec![team], vec![]).measure("Amount", PivotAggregate::Sum, amount),
    )
    .unwrap()
}
fn mount(handle: &PivotViewHandle<u64>) -> HeadlessHarness<WidgetApp> {
    let handle = handle.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(PivotView::new(model()).with_handle(&handle).fill())
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 900.0,
        height: 700.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    SignalRuntime::flush();
    h
}

#[test]
fn pivot_handle_signal_accessors_return_one_signal_attached_or_not() {
    openapp_test_worker::on_main(|| {
        let handle: PivotViewHandle<u64> = PivotViewHandle::new();
        assert_eq!(
            handle.selection_signal().id(),
            handle.selection_signal().id()
        );
        assert_eq!(handle.sort_signal().id(), handle.sort_signal().id());
        assert_eq!(
            handle.expanded_signal().id(),
            handle.clone().expanded_signal().id(),
            "clones are the same handle, so the same signal"
        );
        let _h = mount(&handle);
        assert!(handle.model().is_some(), "the mounted view attached");
        assert_eq!(
            handle.selection_signal().id(),
            handle.selection_signal().id()
        );
        assert_eq!(handle.sort_signal().id(), handle.sort_signal().id());
        assert_eq!(handle.expanded_signal().id(), handle.expanded_signal().id());
    });
}

#[test]
fn a_pivot_view_is_driven_through_a_handle_made_before_it() {
    openapp_test_worker::on_main(|| {
        let handle: PivotViewHandle<u64> = PivotViewHandle::new();
        let selection = handle.selection_signal();
        let controller = handle.controller();
        let drilled = Rc::new(RefCell::new(Vec::new()));
        let sink = drilled.clone();
        handle
            .drilled()
            .listen(move |keys| sink.borrow_mut().push(keys.clone()));
        assert!(handle.model().is_none(), "no view yet");
        assert!(handle.configuration().is_none());
        assert!(handle.apply_configuration().is_err(), "commands refuse");
        let root = PivotNodeId::GRAND_TOTAL;
        assert!(!handle.select(root));

        let mut h = mount(&handle);
        let model = handle.model().expect("attached");
        let support = model.child_untracked(root, 0).expect("a group row");
        assert!(handle.select(support));
        SignalRuntime::flush();
        assert_eq!(
            selection.get().first().copied(),
            Some(support),
            "the signal taken before mount follows the view"
        );
        assert!(
            controller.viewport_size_signal().get().height > 0.0,
            "the view scrolls with the controller taken before mount"
        );
        h.click_label("Show source records");
        SignalRuntime::flush();
        assert_eq!(
            drilled.borrow().len(),
            1,
            "an event subscribed before mount fires"
        );
        assert!(handle.configuration().is_some());
    });
}
