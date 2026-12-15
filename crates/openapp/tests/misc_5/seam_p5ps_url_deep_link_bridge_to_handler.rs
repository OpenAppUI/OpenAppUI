//! Inbound Event listeners receive each occurrence once, without replay.
//! The one inbound door is `WidgetApp::deep_links`, fed by
//! `launch_routes`; this seam drives that.
use openapp::{App, WidgetApp, WindowConfig, WindowId};
use openapp_platform::{launch_routes as routes, window::empty_window_handle_for_test_support};
use openapp_platform_services::Url;
use openapp_signals::{SignalRuntime, SignalScope};
use std::{cell::RefCell, rc::Rc};

#[test]
fn deep_link_bridge_forwards_each_some_url_to_app_handler_in_order() {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform::__test_resets(),
        )
        .expect("reset owners");
        registry
            .reset_selected(&["openapp_platform::launch_routes::routes"])
            .expect("reset fixture routes");
        let mut source = WidgetApp::new(|| WidgetApp::root(openapp::button("Inbound")));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let _sub = source
            .deep_links()
            .subscribe(move |url| sink.borrow_mut().push(url.clone()));
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        source.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
        SignalRuntime::flush();
        assert!(seen.borrow().is_empty());
        let payloads: Vec<Url> = ["myapp://a/1", "myapp://b/2"]
            .into_iter()
            .map(|s| s.parse().unwrap())
            .collect();
        for url in &payloads {
            routes::push_deep_link(url.clone());
        }
        SignalRuntime::flush();
        assert_eq!(*seen.borrow(), payloads);
        let late = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&late);
        let _late = source
            .deep_links()
            .subscribe(move |url| sink.borrow_mut().push(url.clone()));
        SignalRuntime::flush();
        assert!(
            late.borrow().is_empty(),
            "new listeners never replay prior fires"
        );
        routes::push_deep_link(payloads[0].clone());
        SignalRuntime::flush();
        assert_eq!(*late.borrow(), vec![payloads[0].clone()]);
        assert_eq!(
            seen.borrow().len(),
            3,
            "independent listeners each receive the fresh occurrence"
        );
    });
}
