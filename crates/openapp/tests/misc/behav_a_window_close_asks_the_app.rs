//! **Closing a window asks the app first — every window, not only the last.**
//!
//! A document app offers "save before closing" for each of its windows. The
//! window's [`ClosePolicy`](openapp::ClosePolicy) on its `WindowConfig` is asked
//! when the user closes it (the close button, Cmd+W): `Cancel` keeps the window
//! and its widget tree alive, `Allow` closes it. Before, only the last window
//! was asked (as a quit, through `QuitPolicy`) and any other window was torn
//! down without asking. The last window keeps that path: once its own policy
//! allows the close, the app-wide `QuitPolicy` decides the quit.
//!
//! `HeadlessHarness::request_window_close` is the user's close request, routed
//! through the same decision the native close button takes. The Close Window
//! menu role (`MenuRole::CloseWindow`, the Windows menu bar and the drawn menu
//! bar) queues the same user close; `HeadlessHarness::drain_window_closes` is
//! the event loop's drain, where the window's policy decides it. The app's own
//! close (`request_window_close`) is never asked.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Once;

use openapp::{
    button, column, row, CloseDecision, ClosePolicy, MenuRole, QuitDecision, QuitPolicy, WidgetApp,
    WindowConfig, WindowId,
};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::App;
use openapp_test_worker::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(openapp::install_default_factories);
}

fn reset_quit_latch() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
        .expect("register reset owners");
    registry
        .reset_selected(&["openapp_platform::app::quit"])
        .expect("reset the quit latch");
}

/// A policy that answers `answer` and records which window it was asked about.
fn asking(answer: Rc<RefCell<CloseDecision>>, asked: Rc<RefCell<Vec<WindowId>>>) -> ClosePolicy {
    ClosePolicy::Decide(Rc::new(move |window| {
        asked.borrow_mut().push(window);
        *answer.borrow()
    }))
}

fn harness() -> HeadlessHarness<WidgetApp> {
    install_defaults();
    let app = WidgetApp::new(|| WidgetApp::root(column().child(button("Main"))))
        .with_per_window_body(|_| Box::new(row().child(button("Document"))))
        // The app-wide quit policy refuses: the last-window path must reach it.
        .quit_policy(QuitPolicy::Decide(Rc::new(|_| QuitDecision::Cancel)));
    let mut h = openapp_widgets_testkit::MountSpec::new(DEFAULT_SIZE)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    h
}

#[test]
fn a_secondary_window_close_is_vetoed_by_its_policy() {
    on_main(|| {
        reset_quit_latch();
        let mut h = harness();
        let answer = Rc::new(RefCell::new(CloseDecision::Cancel));
        let asked = Rc::new(RefCell::new(Vec::new()));
        let config =
            WindowConfig::default().close_policy(asking(Rc::clone(&answer), Rc::clone(&asked)));
        let doc = h.open_secondary_window();
        let handle = openapp_platform::window::empty_window_handle_for_test_support(doc);
        App::window_created(h.app_mut(), doc, &config, &handle);
        h.apply_window_config(doc, &config);
        assert!(
            h.app().inner().runtime(doc).is_some(),
            "fixture: the document window has its runtime"
        );

        // The user clicks the document window's close button; the app says Cancel.
        assert!(
            !h.request_window_close(doc),
            "a Cancel from the window's close policy must keep the window open"
        );
        assert_eq!(
            *asked.borrow(),
            vec![doc],
            "the policy is asked once, about the window being closed"
        );
        assert!(
            h.app().inner().runtime(doc).is_some(),
            "a vetoed close keeps the window's widget tree alive"
        );
        assert!(
            !openapp_platform::quit_requested(),
            "closing a non-last window is not a quit"
        );

        // After saving, the app allows the close.
        *answer.borrow_mut() = CloseDecision::Allow;
        assert!(h.request_window_close(doc), "an Allow closes the window");
        assert!(
            h.app().inner().runtime(doc).is_none(),
            "the closed window's runtime is retired"
        );
        drop(h);
        reset_quit_latch();
    });
}

#[test]
fn the_last_window_asks_its_policy_before_the_quit_policy() {
    on_main(|| {
        reset_quit_latch();
        let mut h = harness();
        let answer = Rc::new(RefCell::new(CloseDecision::Cancel));
        let asked = Rc::new(RefCell::new(Vec::new()));
        let config =
            WindowConfig::default().close_policy(asking(Rc::clone(&answer), Rc::clone(&asked)));
        h.apply_window_config(WindowId::MAIN, &config);

        assert!(
            !h.request_window_close(WindowId::MAIN),
            "the last window's own Cancel keeps it"
        );
        assert_eq!(
            *asked.borrow(),
            vec![WindowId::MAIN],
            "the last window's policy is asked too"
        );
        assert!(
            !openapp_platform::quit_requested(),
            "a vetoed last-window close starts no quit"
        );

        // Its policy allows: closing the last window is a quit attempt, which
        // the app-wide QuitPolicy decides (here: Cancel), with the window alive.
        *answer.borrow_mut() = CloseDecision::Allow;
        assert!(
            !h.request_window_close(WindowId::MAIN),
            "the last window stays until the quit policy allows the quit"
        );
        assert!(
            openapp_platform::quit_requested(),
            "an allowed last-window close requests the policy-gated quit"
        );
        assert!(
            h.app().inner().runtime(WindowId::MAIN).is_some(),
            "the window is alive while the quit policy decides"
        );
        drop(h);
        reset_quit_latch();
    });
}

/// A secondary document window under `policy`, with its runtime built.
fn document_window(h: &mut HeadlessHarness<WidgetApp>, policy: ClosePolicy) -> WindowId {
    let config = WindowConfig::default().close_policy(policy);
    let doc = h.open_secondary_window();
    let handle = openapp_platform::window::empty_window_handle_for_test_support(doc);
    App::window_created(h.app_mut(), doc, &config, &handle);
    h.apply_window_config(doc, &config);
    assert!(
        h.app().inner().runtime(doc).is_some(),
        "fixture: the document window has its runtime"
    );
    doc
}

#[test]
fn the_close_window_menu_role_asks_the_window_policy() {
    on_main(|| {
        reset_quit_latch();
        let _ = openapp_platform::window::drain_close_queue_for_test_support();
        let mut h = harness();
        let answer = Rc::new(RefCell::new(CloseDecision::Cancel));
        let asked = Rc::new(RefCell::new(Vec::new()));
        let doc = document_window(&mut h, asking(Rc::clone(&answer), Rc::clone(&asked)));

        // The user picks Close Window in the menu; the app says Cancel.
        assert!(
            MenuRole::CloseWindow.perform_window_role(doc),
            "Close Window is a window role"
        );
        assert!(
            h.drain_window_closes().is_empty(),
            "a Cancel from the window's close policy must keep the window open"
        );
        assert_eq!(
            *asked.borrow(),
            vec![doc],
            "the menu close asks the policy once, about the window being closed"
        );
        assert!(
            h.app().inner().runtime(doc).is_some(),
            "a vetoed menu close keeps the window's widget tree alive"
        );
        assert!(
            !openapp_platform::quit_requested(),
            "closing a non-last window is not a quit"
        );

        // After saving, the app allows the close.
        *answer.borrow_mut() = CloseDecision::Allow;
        assert!(MenuRole::CloseWindow.perform_window_role(doc));
        assert_eq!(
            h.drain_window_closes(),
            vec![doc],
            "an Allow closes the window"
        );
        assert_eq!(
            asked.borrow().len(),
            2,
            "the second menu close was asked too"
        );
        assert!(
            h.app().inner().runtime(doc).is_none(),
            "the closed window's runtime is retired"
        );
        drop(h);
        reset_quit_latch();
    });
}

#[test]
fn the_close_window_menu_role_on_the_last_window_asks_before_the_quit_policy() {
    on_main(|| {
        reset_quit_latch();
        let _ = openapp_platform::window::drain_close_queue_for_test_support();
        let mut h = harness();
        let answer = Rc::new(RefCell::new(CloseDecision::Cancel));
        let asked = Rc::new(RefCell::new(Vec::new()));
        let config =
            WindowConfig::default().close_policy(asking(Rc::clone(&answer), Rc::clone(&asked)));
        h.apply_window_config(WindowId::MAIN, &config);

        assert!(MenuRole::CloseWindow.perform_window_role(WindowId::MAIN));
        assert!(
            h.drain_window_closes().is_empty(),
            "the last window's own Cancel keeps it"
        );
        assert_eq!(
            *asked.borrow(),
            vec![WindowId::MAIN],
            "the last window's policy is asked"
        );
        assert!(
            !openapp_platform::quit_requested(),
            "a vetoed menu close starts no quit"
        );

        *answer.borrow_mut() = CloseDecision::Allow;
        assert!(MenuRole::CloseWindow.perform_window_role(WindowId::MAIN));
        assert!(
            h.drain_window_closes().is_empty(),
            "the last window stays until the quit policy allows the quit"
        );
        assert!(
            openapp_platform::quit_requested(),
            "an allowed menu close of the last window requests the policy-gated quit"
        );
        assert!(
            h.app().inner().runtime(WindowId::MAIN).is_some(),
            "the window is alive while the quit policy decides"
        );
        drop(h);
        reset_quit_latch();
    });
}

#[test]
fn the_apps_own_close_is_not_asked() {
    on_main(|| {
        reset_quit_latch();
        let _ = openapp_platform::window::drain_close_queue_for_test_support();
        let mut h = harness();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let doc = document_window(
            &mut h,
            asking(
                Rc::new(RefCell::new(CloseDecision::Cancel)),
                Rc::clone(&asked),
            ),
        );

        openapp::request_window_close(doc);
        assert_eq!(
            h.drain_window_closes(),
            vec![doc],
            "the app's own close is authoritative"
        );
        assert!(
            asked.borrow().is_empty(),
            "the window's close policy is not asked about the app's own close"
        );
        assert!(
            h.app().inner().runtime(doc).is_none(),
            "the closed window's runtime is retired"
        );
        drop(h);
        reset_quit_latch();
    });
}
