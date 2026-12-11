//! `form_error_summary` is a Tab stop only while it shows a message: an
//! empty selectable `Text` has nothing to select and publishes no node.
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::form_error_summary;

#[test]
fn the_summary_takes_focus_only_while_it_shows_a_message() {
    crate::common::on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let message = Signal::new(String::new());
            let summary = form_error_summary(message.clone());
            assert!(!summary.is_focusable(), "empty");
            message.set("   ".into());
            assert!(!summary.is_focusable(), "only whitespace");
            message.set("Name is required".into());
            assert!(summary.is_focusable(), "a message");
        });
    });
}
