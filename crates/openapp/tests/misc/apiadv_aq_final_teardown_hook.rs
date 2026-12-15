//! Umbrella builder forwarding reaches the run-owned synchronous lifecycle.
use openapp::{QuitDecision, QuitPolicy, QuitReason, WidgetApp};
use openapp_platform::QuitDriver;
use openapp_test_worker::on_main;
use std::cell::Cell;
use std::rc::Rc;
#[test]
fn umbrella_policy_and_final_teardown_forward_cancel_retry_once() {
    on_main(|| {
        let permit = Rc::new(Cell::new(false));
        let p = permit.clone();
        let seen = Rc::new(Cell::new(0));
        let f = seen.clone();
        let driver = QuitDriver::new(
            WidgetApp::new(|| WidgetApp::root(openapp::column()))
                .quit_policy(QuitPolicy::Decide(Rc::new(move |_| {
                    if p.get() {
                        QuitDecision::Allow
                    } else {
                        QuitDecision::Cancel
                    }
                })))
                .on_final_teardown(move || f.set(f.get() + 1)),
        );
        assert!(!driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 0);
        permit.set(true);
        assert!(driver.native_quit(QuitReason::Command));
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(seen.get(), 1);
        drop(driver);
    });
}
