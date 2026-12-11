//! An app that stays alive keeps its own locale published after another app
//! on the same thread was built and dropped.
//!
//! The thread publishes one locale service: the one of the app built last.
//! When that app drops, the publication goes back to what it replaced. Left
//! on the dropped app's signals, a window that stays mounted subscribes to
//! them, and once they are reclaimed its mapping can never be served again:
//! no later window on the thread settles.

#![forbid(unsafe_code)]

use openapp::{button, column, WidgetApp};
use openapp_test_worker::on_main;

fn published() -> Option<openapp_signals::SignalId> {
    Some(openapp_i18n::strings_locale_signal()?.id())
}

fn of(app: &WidgetApp) -> Option<openapp_signals::SignalId> {
    Some(app.locale_service().strings_locale_signal().id())
}

#[test]
fn a_dropped_second_app_hands_the_published_locale_back() {
    on_main(|| {
        let first = WidgetApp::new(|| WidgetApp::root(column().child(button("Alpha"))));
        assert_eq!(published(), of(&first), "an app publishes its own service");
        let second = WidgetApp::new(|| WidgetApp::root(column().child(button("Beta"))));
        assert_eq!(
            published(),
            of(&second),
            "the app built last is the published one while it lives"
        );
        drop(second);
        assert_eq!(
            published(),
            of(&first),
            "a dropped app hands the publication back to the app it replaced"
        );
        let own = openapp::app_locale_service().map(|service| service.strings_locale_signal().id());
        assert_eq!(
            own,
            of(&first),
            "and `app_locale_service` names the surviving app's service again"
        );
    });
}

fn app_service() -> Option<openapp_signals::SignalId> {
    openapp::app_locale_service().map(|service| service.strings_locale_signal().id())
}

/// Apps end in any order. One that ended is never published again: the
/// publication goes to the app built last among those still alive, and to
/// what the thread published before any of them once none is left.
#[test]
fn an_app_dropped_out_of_order_is_never_published_again() {
    on_main(|| {
        let before = published();
        let first = WidgetApp::new(|| WidgetApp::root(column().child(button("Alpha"))));
        let second = WidgetApp::new(|| WidgetApp::root(column().child(button("Beta"))));
        let second_id = of(&second);
        // The older app ends first: the newer one stays published.
        drop(first);
        assert_eq!(published(), second_id, "the app built last stays published");
        assert_eq!(app_service(), second_id);
        drop(second);
        assert_eq!(
            published(),
            before,
            "with both apps gone the thread publishes what it did before them, \
             not the handles of the app that ended first"
        );
        assert_eq!(app_service(), None, "no app is left to name");
    });
}

#[test]
fn the_publication_skips_an_app_that_ended_in_the_middle() {
    on_main(|| {
        let first = WidgetApp::new(|| WidgetApp::root(column().child(button("Alpha"))));
        let second = WidgetApp::new(|| WidgetApp::root(column().child(button("Beta"))));
        let third = WidgetApp::new(|| WidgetApp::root(column().child(button("Gamma"))));
        drop(second);
        assert_eq!(
            published(),
            of(&third),
            "the app built last stays published"
        );
        drop(third);
        assert_eq!(
            published(),
            of(&first),
            "the publication goes to the newest app still alive, past the one that ended"
        );
        assert_eq!(app_service(), of(&first));
    });
}
