//! svc-11: real pipe argv reaches the exact umbrella URL and document bridges.
// api-plumbing-drop: the drain pair is umbrella plumbing, reached through the
// test-support-only `openapp::__private`.
use openapp::__private::{build_secondary_launch_bridge, OpenDocsDrain};
use openapp_platform_services::{PlatformSingleInstanceService, SingleInstanceService};
use openapp_signals::SignalRuntime;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[test]
fn native_forwarded_argv_reaches_real_app_url_and_document_handlers() {
    openapp_test_worker::on_main(run_native_forwarded_argv);
}

fn reset_launch_routes() {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())
        .expect("reset owners");
    registry
        .reset_selected(&["openapp_platform::launch_routes::routes"])
        .expect("reset launch fixtures");
}

fn run_native_forwarded_argv() {
    const CHILD: &str = "OPENAPP_WIN_ROUTE_CHILD";
    let document_name = "native document 空 🦀.txt";
    if let Some(id) = std::env::var_os(CHILD) {
        let service = PlatformSingleInstanceService::new();
        assert!(service.try_acquire(id.to_str().unwrap()).is_none());
        service
            .forward_args_to_primary(&[
                "app".into(),
                "--flag".into(),
                document_name.into(),
                "openapp-native-route://warm/空".into(),
                "openapp-native-route://warm/second".into(),
                "unregistered-native-route://delivered".into(),
            ])
            .unwrap();
        return;
    }
    use openapp_platform::launch_routes as routes;
    reset_launch_routes();
    let links = Rc::new(RefCell::new(Vec::new()));
    let seen = links.clone();
    let link_events = openapp_signals::Event::new();
    let _links = link_events.subscribe(move |url: &openapp_platform_services::Url| {
        seen.borrow_mut().push(url.clone());
    });
    routes::bind_deep_links(link_events);
    let drain = Rc::new(OpenDocsDrain::new());
    let documents = Rc::new(RefCell::new(Vec::new()));
    let seen = documents.clone();
    let _documents = drain.opened_documents().subscribe(move |docs| {
        seen.borrow_mut().push(docs.clone());
    });
    let service = PlatformSingleInstanceService::new();
    let id = format!("com.openapp.win-route-native-{}", std::process::id());
    let lock = service.try_acquire(&id).unwrap();
    let _secondary_bridge = build_secondary_launch_bridge(&service, drain);
    SignalRuntime::flush();
    let directory = tempfile::tempdir().unwrap();
    let document = directory.path().join(document_name);
    std::fs::write(&document, "native launch document").unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "seam_win_warm_launch_native::native_forwarded_argv_reaches_real_app_url_and_document_handlers", "--nocapture"])
        .env(CHILD, &id).current_dir(directory.path()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("owned route child exceeded deadline")
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(status.success());
    assert_eq!(openapp_platform_services::pump_secondary_launches(), 1);
    SignalRuntime::flush();
    assert_eq!(
        links.borrow().as_slice(),
        [
            openapp_platform_services::Url::parse("openapp-native-route://warm/空").unwrap(),
            openapp_platform_services::Url::parse("openapp-native-route://warm/second").unwrap(),
            openapp_platform_services::Url::parse("unregistered-native-route://delivered").unwrap()
        ]
    );
    assert_eq!(documents.borrow().as_slice(), [vec![document]]);
    let secondary = PlatformSingleInstanceService::new();
    assert!(secondary.try_acquire(&id).is_none());
    secondary
        .forward_args_to_primary(&["app".into(), "openapp-native-route://later/third".into()])
        .unwrap();
    assert_eq!(openapp_platform_services::pump_secondary_launches(), 1);
    SignalRuntime::flush();
    assert_eq!(
        links.borrow().last().unwrap(),
        &openapp_platform_services::Url::parse("openapp-native-route://later/third").unwrap()
    );
    assert_eq!(links.borrow().len(), 4);
    drop(lock);
    reset_launch_routes();
}
