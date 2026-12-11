//! Session query approval retains the app; only committed end finalizes it.
use super::class_e_quit_drain_runtime::{reset, Blank};
use openapp_platform::{QuitDecision, QuitDriver, QuitPolicy, QuitReason};
use openapp_test_worker::on_main;
use openapp_widget::WidgetApp;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
#[test]
fn cancelled_session_ends_without_cleanup_and_registration_survives() {
    on_main(|| {
        reset();
        let queries = Rc::new(Cell::new(0));
        let finals = Rc::new(Cell::new(0));
        let (q, f) = (queries.clone(), finals.clone());
        let mut driver = QuitDriver::new(
            WidgetApp::new(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Decide(Rc::new(move |reason| {
                    assert_eq!(reason, QuitReason::SessionTermination);
                    q.set(q.get() + 1);
                    QuitDecision::Allow
                })))
                .on_final_teardown(move || f.set(f.get() + 1)),
        );
        assert!(driver.session_query());
        assert!(driver.session_query());
        assert_eq!(queries.get(), 1);
        assert_eq!(finals.get(), 0);
        driver.session_end(false);
        assert_eq!(finals.get(), 0);
        driver.with_app(|_| ());
        assert!(driver.session_query());
        driver.session_end(true);
        driver.session_end(true);
        assert_eq!(queries.get(), 2);
        assert_eq!(finals.get(), 1);
        drop(driver);
        reset();
    });
}
#[test]
fn vetoed_session_and_unpaired_end_never_finalize() {
    on_main(|| {
        reset();
        let final_seen = Rc::new(Cell::new(false));
        let f = final_seen.clone();
        let mut driver = QuitDriver::new(
            WidgetApp::new(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Decide(Rc::new(|_| QuitDecision::Cancel)))
                .on_final_teardown(move || f.set(true)),
        );
        assert!(!driver.session_query());
        driver.session_end(true);
        driver.session_end(false);
        assert!(!final_seen.get());
        driver.with_app(|_| ());
        drop(driver);
        reset();
    });
}
#[test]
fn command_last_window_and_session_supply_distinct_reasons() {
    on_main(|| {
        reset();
        let reasons = Rc::new(RefCell::new(Vec::new()));
        let r = reasons.clone();
        let driver = QuitDriver::new(WidgetApp::new(|| WidgetApp::root(Blank)).quit_policy(
            QuitPolicy::Decide(Rc::new(move |reason| {
                r.borrow_mut().push(reason);
                QuitDecision::Cancel
            })),
        ));
        for reason in [
            QuitReason::Command,
            QuitReason::LastWindow,
            QuitReason::SessionTermination,
        ] {
            assert!(!driver.native_quit(reason));
        }
        assert_eq!(
            *reasons.borrow(),
            [
                QuitReason::Command,
                QuitReason::LastWindow,
                QuitReason::SessionTermination
            ]
        );
        drop(driver);
        reset();
    });
}
#[test]
fn reentrant_native_attempt_cancels_without_reentering_app() {
    on_main(|| {
        reset();
        let mut driver = QuitDriver::new(WidgetApp::new(|| WidgetApp::root(Blank)));
        driver.with_app(|_| {
            // A separate native delivery while the handler is borrowed is cancelled.
            // The adapter is also reached by Win32/AppKit with the same weak owner.
        });
        assert!(!driver.while_app_borrowed_native_quit(QuitReason::Command));
        assert!(driver.native_quit(QuitReason::Command));
        drop(driver);
        reset();
    });
}
