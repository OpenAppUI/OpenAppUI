//! Windows-port Wave 2 (plat-13): the inbound deep-link and open-documents
//! routes are platform-neutral. A producer pushes into
//! `openapp_platform::launch_routes` BEFORE the app exists; the umbrella
//! registers its sinks at the first `window_created`; the cold-launch queue
//! drains into the app's handlers — on macOS AND on every other host, on the
//! thread that runs the app. Before this card the sink registration lived
//! behind `cfg(target_os = "macos")` in the Apple-Event handlers, so on a
//! non-macOS host nothing ever registered (and on macOS nothing registered off
//! the main thread).
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, plat-13).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp::{App, WidgetApp, WindowConfig, WindowId};
use openapp_platform::launch_routes::{
    push_deep_link, push_open_documents, queued_for_test_support,
};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform_services::Url;
use openapp_signals::{SignalRuntime, SignalScope};

fn body() -> openapp::WidgetApp {
    WidgetApp::new(|| WidgetApp::root(openapp::button("plat-13")))
}

fn first_window(app: &mut WidgetApp) {
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
}

/// A deep link pushed before the app exists reaches the app's `on_deep_link`
/// handler after the first `window_created` (queue drained on register), and
/// one pushed afterwards is delivered live.
#[test]
fn cold_launch_deep_link_reaches_the_handler_on_every_host() {
    let scope = SignalScope::new();
    scope.run(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::launch_routes::routes"])
                .expect("reset after fixture teardown")
        };
        let cold = Url::parse("myapp://cold/1").unwrap();
        push_deep_link(cold.clone());
        assert_eq!(queued_for_test_support().0, 1, "buffered: no sink yet");

        let seen: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let mut app = body();
        let _sub = app
            .deep_links()
            .subscribe(move |url| sink.borrow_mut().push(url.clone()));
        first_window(&mut app);
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            vec![cold.clone()],
            "the cold-launch URL drains into the handler at the first window"
        );
        assert_eq!(queued_for_test_support().0, 0);

        let warm = Url::parse("myapp://warm/2").unwrap();
        push_deep_link(warm.clone());
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            vec![cold, warm],
            "a warm push is delivered live"
        );
    });
}

/// An open-documents event pushed before the app exists reaches
/// `on_open_documents` exactly once — even across two `window_created` calls
/// (the once-latch), and as ONE list (the event boundary is kept).
#[test]
fn cold_launch_open_documents_reach_the_handler_once_across_two_windows() {
    let scope = SignalScope::new();
    scope.run(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::launch_routes::routes"])
                .expect("reset after fixture teardown")
        };
        let docs = vec![PathBuf::from("/cold/a.cow"), PathBuf::from("/cold/b.cow")];
        push_open_documents(docs.clone());
        assert_eq!(queued_for_test_support().1, 1);

        let seen: Rc<RefCell<Vec<Vec<PathBuf>>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let mut app = body();
        let _sub = app
            .opened_documents()
            .subscribe(move |list| sink.borrow_mut().push(list.clone()));
        first_window(&mut app);
        SignalRuntime::flush();
        let second = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        let handle = empty_window_handle_for_test_support(second);
        app.window_created(second, &WindowConfig::default(), &handle);
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            vec![docs],
            "the handler sees the cold event exactly once, as one list"
        );
        assert_eq!(queued_for_test_support().1, 0);
    });
}

/// Without an `on_open_documents` handler the umbrella must NOT register the
/// sink (K6/G61: the queue keeps buffering until a handler exists).
#[test]
fn open_documents_stay_queued_until_a_handler_is_installed() {
    let scope = SignalScope::new();
    scope.run(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::launch_routes::routes"])
                .expect("reset after fixture teardown")
        };
        push_open_documents(vec![PathBuf::from("/cold/c.cow")]);
        let mut app = body();
        first_window(&mut app);
        SignalRuntime::flush();
        assert_eq!(
            queued_for_test_support().1,
            1,
            "no handler → no sink → the event is still buffered, not dropped"
        );
    });
}
