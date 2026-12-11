//! api-leftovers-5 (policy P11): an app observes window closes through the
//! `openapp::window_closed()` Event door — the replacement for the retired
//! fn-pointer registry `register_window_close_observer`.
//!
//! A headless multi-window session opens two windows on one `WidgetApp`,
//! closes both through the recorded `closed` steps (the production fan-out the
//! platform teardown runs), and the door delivers exactly two events, in close
//! order, on the signal flush — and never again.
//!
//! RED before api-leftovers-5: `openapp::window_closed` did not exist.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp::{text, WidgetApp};
use openapp_platform::{
    headless_session::SessionHarness, input_session::InputSession, WindowConfig,
};
use openapp_signals::SignalRuntime;
use openapp_test_worker::on_main;

// SEAM-TEST-TAXONOMY: cell=D8 × L7; kind=behavioural; mechanism=two headless windows close through the production fan-out and the umbrella's window_closed Event delivers exactly two ids in close order on the flush
#[test]
fn two_windows_close_and_the_door_sees_two_events_in_order() {
    on_main(|| {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = seen.clone();
        let _closes = openapp::window_closed().subscribe(move |id: &openapp::WindowId| {
            sink.borrow_mut().push(id.raw().get());
        });

        let app = WidgetApp::new(|| WidgetApp::root(text("Two windows")));
        let session = InputSession::parse(
            "input-session 1\n+0 open 1 320 180 scale 1\n+0 open 42 320 180 scale 1\n\
             +0 close-request 42\n+0 closed 42\n+0 close-request 1\n+0 closed 1\n",
        )
        .expect("valid two-window lifetime session");
        let mut harness = SessionHarness::new(app);
        harness
            .replay(&session, |_| WindowConfig::default())
            .expect("replay two closes");
        assert!(
            harness.physical_size(openapp::WindowId::MAIN).is_none(),
            "MAIN surface closed"
        );

        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            [42, 1],
            "exactly two closes, in close order"
        );

        SignalRuntime::flush();
        assert_eq!(*seen.borrow(), [42, 1], "no close is delivered twice");
    });
}
