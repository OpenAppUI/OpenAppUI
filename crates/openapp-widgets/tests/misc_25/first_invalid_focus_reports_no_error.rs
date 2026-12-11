//! `focus_first_invalid` tells "nothing to fix" from a request that went
//! stale: an issue list with no error answers `NoError`, not `Obsolete`.
use openapp_signals::Signal;
use openapp_widgets::{focus_first_invalid, FieldTarget, FormIssue, ValidationFocus};
use std::{future::Future, task::Poll};

fn first_poll(issues: Vec<FormIssue<&'static str>>) -> Poll<ValidationFocus> {
    let issues = Signal::new_shared_payload(issues);
    let mut request = Box::pin(focus_first_invalid(issues.read_only()));
    request
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
}

#[test]
fn a_list_without_an_error_answers_no_error() {
    crate::common::on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            assert_eq!(
                first_poll(Vec::new()),
                Poll::Ready(ValidationFocus::NoError)
            );
            let advisory =
                FormIssue::error("phone", "Phone", "Optional", FieldTarget::new()).warning();
            assert_eq!(
                first_poll(vec![advisory.clone()]),
                Poll::Ready(ValidationFocus::NoError),
                "warnings are skipped"
            );
            // An error is still reported as itself: its field is not mounted.
            let missing = FormIssue::error("name", "Name", "Required", FieldTarget::new());
            assert_eq!(
                first_poll(vec![advisory, missing]),
                Poll::Ready(ValidationFocus::Unavailable)
            );
        });
    });
}
