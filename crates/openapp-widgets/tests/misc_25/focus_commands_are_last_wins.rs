//! Compound focus commands queued for one window in one frame are last-wins:
//! only the later request moves focus and runs its command, and every dropped
//! request that carried a command is traced instead of vanishing silently.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_trace::TestSubscriber;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text_field_bound};
use openapp_widgets_testkit::{main_runtime, MountSpec};
use std::{cell::RefCell, rc::Rc};

#[test]
fn two_focus_and_select_all_in_one_frame_run_only_the_later_and_trace_the_drop() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let handles = Rc::new(RefCell::new(Vec::new()));
        let captured = handles.clone();
        let app = WidgetApp::new(move || {
            let first = text_field_bound(Signal::new("first".to_owned()));
            let second = text_field_bound(Signal::new("second".to_owned()));
            captured
                .borrow_mut()
                .extend([first.handle(), second.handle()]);
            WidgetApp::root(column().child(first.build()).child(second.build()))
        });
        let mut h = MountSpec::new(Size {
            width: 400.0,
            height: 200.0,
        })
        .install(app);
        h.tick_until_idle();
        let (first, second) = {
            let handles = handles.borrow();
            (handles[0].clone(), handles[1].clone())
        };
        assert!(first.widget_id().is_some() && second.widget_id().is_some());
        let first_before = first.selection_signal().peek();

        let installed = TestSubscriber::install();
        first.focus_and_select_all();
        second.focus_and_select_all();
        h.tick_until_idle();

        assert_eq!(
            main_runtime(&h).focus().focused().map(|f| f.id()),
            second.widget_id(),
            "the later request of the frame wins focus"
        );
        assert_eq!(
            second.selection_signal().peek(),
            Some(0.."second".len()),
            "the winner's command ran after focus was accepted"
        );
        assert_eq!(
            first.selection_signal().peek(),
            first_before,
            "the dropped request's command never ran"
        );
        let dropped = installed
            .subscriber()
            .count_events_named("focus::command_dropped");
        assert_eq!(
            dropped, 1,
            "exactly one dropped focus command is traced (the earlier request)"
        );
    });
}

#[test]
fn a_plain_focus_dropped_by_a_later_request_is_not_traced_as_a_lost_command() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let handles = Rc::new(RefCell::new(Vec::new()));
        let captured = handles.clone();
        let app = WidgetApp::new(move || {
            let first = text_field_bound(Signal::new("first".to_owned()));
            let second = text_field_bound(Signal::new("second".to_owned()));
            captured
                .borrow_mut()
                .extend([first.handle(), second.handle()]);
            WidgetApp::root(column().child(first.build()).child(second.build()))
        });
        let mut h = MountSpec::new(Size {
            width: 400.0,
            height: 200.0,
        })
        .install(app);
        h.tick_until_idle();
        let (first, second) = {
            let handles = handles.borrow();
            (handles[0].clone(), handles[1].clone())
        };
        let installed = TestSubscriber::install();
        first.focus();
        second.focus_and_select_all();
        h.tick_until_idle();
        assert_eq!(
            main_runtime(&h).focus().focused().map(|f| f.id()),
            second.widget_id()
        );
        assert_eq!(
            installed
                .subscriber()
                .count_events_named("focus::command_dropped"),
            0,
            "a superseded plain focus carried no command, so nothing was lost"
        );
    });
}
