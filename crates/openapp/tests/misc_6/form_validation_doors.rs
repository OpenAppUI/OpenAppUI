#![cfg(feature = "ui-testing")]
//! The form validation doors through the umbrella: the summary lists the
//! issues as rows, a row prepares its field before focusing it, and the
//! first-invalid request skips warnings.
use openapp::{
    prelude::*,
    testing::{role, run, Ui},
    AxRole,
};
use std::{cell::Cell, rc::Rc};

fn size() -> Size {
    Size {
        width: 600.0,
        height: 320.0,
    }
}

#[test]
fn the_first_error_prepares_its_field_then_takes_focus_and_the_summary_lists_both_issues() {
    run(|| {
        use std::future::Future;
        let prepared = Rc::new(Cell::new(false));
        let ran = prepared.clone();
        let advisory = FieldTarget::new();
        // A field in a pane that must be shown first: its preparation runs
        // before the focus request.
        let required = FieldTarget::new().with_prepare(move || {
            let ran = ran.clone();
            async move { ran.set(true) }
        });
        let issues = Signal::new_shared_payload(vec![
            FormIssue::error("advisory", "Advisory", "Optional", advisory.clone()).warning(),
            FormIssue::error("required", "Required", "Missing", required.clone()),
        ]);
        let app = WidgetApp::new(clone_capture!([advisory, required, issues], move || {
            let input = || text_field_bound(Signal::new(String::new())).build();
            let validation = |target| {
                FieldValidation::new(Signal::new(String::new()).read_only()).target(target)
            };
            WidgetApp::root(
                column()
                    .child(form_field(
                        "Advisory",
                        None,
                        validation(advisory.clone()),
                        input(),
                    ))
                    .child(form_field(
                        "Required",
                        None,
                        validation(required.clone()),
                        input(),
                    ))
                    .child(form_validation_summary(issues.read_only())),
            )
        }));
        let mut ui = Ui::new(app, size());
        // Every issue is a row a keyboard or AT user can activate.
        ui.expect(role(AxRole::Button).named("Advisory: Optional"))
            .exists();
        ui.expect(role(AxRole::Button).named("Required: Missing"))
            .exists();

        let mut request = Box::pin(focus_first_invalid(issues.read_only()));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let mut outcome = request.as_mut().poll(&mut context);
        for _ in 0..3 {
            if outcome.is_ready() {
                break;
            }
            ui.settle();
            outcome = request.as_mut().poll(&mut context);
        }
        assert_eq!(outcome, std::task::Poll::Ready(ValidationFocus::Requested));
        assert!(
            prepared.get(),
            "the field's preparation runs before its focus request"
        );
        ui.settle();
        // The warning is skipped: the first ERROR takes focus.
        ui.expect(role(AxRole::TextField).named("Required"))
            .focused();
    });
}
