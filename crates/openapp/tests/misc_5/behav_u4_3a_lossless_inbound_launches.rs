//! U4-3 A RED-first witnesses. Drive the shipped routes before changing them.
//! Each assertion compares the pushed payloads, not a hardcoded URL string.

use openapp::{App, WidgetApp, WindowConfig, WindowId};
use std::{cell::RefCell, path::PathBuf, rc::Rc};
// api-plumbing-drop: the drain pair is umbrella plumbing, reached through the
// test-support-only `openapp::__private`.
use openapp::__private::{build_secondary_launch_bridge, OpenDocsDrain};
use openapp_platform::{launch_routes as routes, window::empty_window_handle_for_test_support};
use openapp_platform_services::{MockSingleInstanceService, Url};
use openapp_signals::{SignalRuntime, SignalScope};

fn reset_routes() {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())
        .expect("reset owners");
    registry
        .reset_selected(&["openapp_platform::launch_routes::routes"])
        .expect("reset fixture routes");
}

fn first_window(app: &mut WidgetApp) {
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
}

fn links() -> Vec<Url> {
    (0..4)
        .map(|n| Url::parse(&format!("u4-inbound://launch/{n}")).unwrap())
        .collect()
}

#[test]
fn two_cold_links_survive_one_register_and_one_flush() {
    let scope = SignalScope::new();
    scope.run(|| {
        reset_routes();
        let payloads = links();
        for link in &payloads[..2] {
            routes::push_deep_link(link.clone());
        }
        assert_eq!(routes::queued_for_test_support().0, 2);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let mut app = WidgetApp::new_once(|| WidgetApp::root(openapp::button("Inbound")));
        let _listener = app
            .deep_links()
            .subscribe(move |url| sink.borrow_mut().push(url.clone()));
        first_window(&mut app);
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            payloads[..2],
            "U4-3 A: each cold payload must survive the register/drain burst"
        );
        assert_eq!(routes::queued_for_test_support().0, 0);
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            payloads[..2],
            "no cold replay on a later flush"
        );
    });
}

#[test]
fn two_warm_links_survive_one_flush_including_identical_payloads() {
    let scope = SignalScope::new();
    scope.run(|| {
        reset_routes();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let mut app = WidgetApp::new_once(|| WidgetApp::root(openapp::button("Inbound")));
        let _listener = app
            .deep_links()
            .subscribe(move |url| sink.borrow_mut().push(url.clone()));
        first_window(&mut app);
        let payloads = links();
        for link in &payloads[2..] {
            routes::push_deep_link(link.clone());
        }
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            payloads[2..],
            "U4-3 A: warm payloads must not merge before the same flush"
        );
        seen.borrow_mut().clear();
        for _ in 0..2 {
            routes::push_deep_link(payloads[0].clone());
        }
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            vec![payloads[0].clone(); 2],
            "two occurrences with the same URL are still two events"
        );
    });
}

#[test]
fn two_document_events_queued_before_registration_keep_their_boundaries() {
    let scope = SignalScope::new();
    scope.run(|| {
        let drain = OpenDocsDrain::new();
        let batches = vec![
            vec![PathBuf::from("/u4/cold/a")],
            vec![PathBuf::from("/u4/cold/b"), PathBuf::from("/u4/cold/c")],
        ];
        for batch in &batches {
            drain.deliver(batch.clone());
        }
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let _listener = drain
            .opened_documents()
            .subscribe(move |paths| sink.borrow_mut().push(paths.clone()));
        drain.drain_pending();
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            batches,
            "U4-3 A: buffered document events must remain separate ordered lists"
        );
    });
}

#[test]
fn two_secondary_launches_before_one_flush_both_reach_the_open_drain() {
    let scope = SignalScope::new();
    scope.run(|| {
        let drain = Rc::new(OpenDocsDrain::new());
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let _listener = drain
            .opened_documents()
            .subscribe(move |paths| sink.borrow_mut().push(paths.clone()));
        drain.drain_pending();
        let source = MockSingleInstanceService::new();
        let _bridge = build_secondary_launch_bridge(&source, drain);
        let base = std::env::temp_dir().join("u4-3a-secondary-burst");
        let batches = vec![vec![base.join("a")], vec![base.join("b"), base.join("c")]];
        for batch in &batches {
            let args: Vec<String> = batch
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            let args = {
                let mut args = args;
                args.insert(0, "openapp".into());
                args
            };
            source.trigger_secondary_launch(args);
        }
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            batches,
            "U4-3 A: secondary launches must not merge before the same flush"
        );
        SignalRuntime::flush();
        assert_eq!(*seen.borrow(), batches, "no secondary-launch replay");
    });
}

// Added after the typed API landed; covered by the combined AP#18 run.
#[test]
fn late_listeners_keep_cold_batches_and_app_subscriptions_outlive_build_scope() {
    let scope = SignalScope::new();
    scope.run(|| {
        reset_routes();
        let payloads = links();
        let batches = vec![
            vec![PathBuf::from("/u4/late/a")],
            vec![PathBuf::from("/u4/late/b")],
        ];
        for url in &payloads[..2] {
            routes::push_deep_link(url.clone());
        }
        for batch in &batches {
            routes::push_open_documents(batch.clone());
        }
        let creation = SignalScope::new();
        let mut app =
            creation.run(|| WidgetApp::new_once(|| WidgetApp::root(openapp::button("Inbound"))));
        first_window(&mut app);
        SignalRuntime::flush();
        assert_eq!(
            routes::queued_for_test_support(),
            (2, 2),
            "no listener means no cold drain"
        );
        drop(creation);
        let seen_urls = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen_urls);
        let _urls = app
            .deep_links()
            .subscribe(move |url| sink.borrow_mut().push(url.clone()));
        let seen_docs = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen_docs);
        let _docs = app
            .opened_documents()
            .subscribe(move |paths| sink.borrow_mut().push(paths.clone()));
        app.about_to_wait();
        SignalRuntime::flush();
        assert_eq!(*seen_urls.borrow(), payloads[..2]);
        assert_eq!(
            *seen_docs.borrow(),
            batches,
            "internal subscribers survive the creation scope"
        );
        let second = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        let handle = empty_window_handle_for_test_support(second);
        app.window_created(second, &WindowConfig::default(), &handle);
        SignalRuntime::flush();
        assert_eq!(
            *seen_urls.borrow(),
            payloads[..2],
            "a second window cannot replay cold links"
        );
        assert_eq!(
            *seen_docs.borrow(),
            batches,
            "a second window cannot replay document events"
        );
        routes::push_open_documents(batches[0].clone());
        app.about_to_wait();
        SignalRuntime::flush();
        let mut reopened = batches.clone();
        reopened.push(batches[0].clone());
        assert_eq!(
            *seen_docs.borrow(),
            reopened,
            "a later turn may reopen the same document"
        );
    });
}

#[test]
fn mounted_launch_events_update_the_visible_app_once_per_payload() {
    openapp_test_worker::on_main(|| {
        reset_routes();
        let payloads = links();
        for url in &payloads[..2] {
            routes::push_deep_link(url.clone());
        }
        let label = openapp_signals::Signal::new(String::from("Waiting for launch events"));
        let app = WidgetApp::new_once(|| WidgetApp::root(openapp::text(label.clone())));
        let count = Rc::new(std::cell::Cell::new(0));
        let sink = Rc::clone(&count);
        let _sub = app.deep_links().subscribe(move |_| {
            let n = sink.get() + 1;
            sink.set(n);
            label.set(format!("Received {n} launch events"));
        });
        let mut harness = openapp_widgets_testkit::MountSpec::new(openapp::Size {
            width: 360.0,
            height: 120.0,
        })
        .unpainted()
        .install(app);
        for url in &payloads[2..] {
            routes::push_deep_link(url.clone());
        }
        for _ in 0..3 {
            harness.tick();
        }
        assert_eq!(count.get(), payloads.len());
        let directory = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/u4-3a/mounted-launch");
        openapp_widgets_testkit::dump::dump_with_traces(&mut harness, &directory, None)
            .expect("captured pixels and publications");
    });
}

// RED-first after the owner chose one full-argv contract for every platform.
#[test]
fn secondary_full_argv_routes_mixed_url_and_document_bursts_on_every_host() {
    let scope = SignalScope::new();
    scope.run(|| {
        reset_routes();
        let payloads = links();
        let base = std::env::temp_dir().join("u4-3a-secondary");
        let first = base.join("first document.txt");
        let second = base.join("second document.txt");
        assert!(
            first.is_absolute() && second.is_absolute(),
            "host-valid absolute fixtures"
        );
        let urls = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&urls);
        let url_event = openapp_signals::Event::new();
        let _urls = url_event.subscribe(move |url: &Url| sink.borrow_mut().push(url.clone()));
        routes::bind_deep_links(url_event);
        let drain = Rc::new(OpenDocsDrain::new());
        let documents = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&documents);
        let _documents = drain
            .opened_documents()
            .subscribe(move |paths| sink.borrow_mut().push(paths.clone()));
        let source = MockSingleInstanceService::new();
        let _bridge = build_secondary_launch_bridge(&source, drain);
        source.trigger_secondary_launch(vec![
            "u4-app".into(),
            payloads[0].to_string(),
            first.to_string_lossy().into_owned(),
            payloads[1].to_string(),
            "--ignored".into(),
            "unregistered://delivered".into(),
        ]);
        source.trigger_secondary_launch(vec![
            "u4-app".into(),
            payloads[2].to_string(),
            second.to_string_lossy().into_owned(),
        ]);
        SignalRuntime::flush();
        let unregistered = Url::parse("unregistered://delivered").unwrap();
        assert_eq!(
            *urls.borrow(),
            [
                payloads[0].clone(),
                payloads[1].clone(),
                unregistered,
                payloads[2].clone()
            ],
            "full argv delivers every URL, registered in-process or not, on every host"
        );
        assert_eq!(
            *documents.borrow(),
            vec![vec![first], vec![second]],
            "argv[0], flags and URLs never become document paths"
        );
    });
}

#[test]
fn a_later_launch_brings_the_running_app_to_the_foreground() {
    use openapp_platform::window::{
        set_focused_window_for_test_support, take_pending_window_ops_for_test_support,
    };
    use openapp_platform::WindowOp;
    let scope = SignalScope::new();
    scope.run(|| {
        reset_routes();
        let _ = take_pending_window_ops_for_test_support();
        let source = MockSingleInstanceService::new();
        let _bridge = build_secondary_launch_bridge(&source, Rc::new(OpenDocsDrain::new()));

        // Nothing to open: the user started an app that is already running.
        source.trigger_secondary_launch(vec!["u4-app".into()]);
        SignalRuntime::flush();
        assert_eq!(
            take_pending_window_ops_for_test_support(),
            [(WindowId::MAIN, WindowOp::Foreground)]
        );

        // A document to open: the window that shows it comes forward as well.
        let document = std::env::temp_dir().join("u4-3a-foreground.txt");
        source.trigger_secondary_launch(vec![
            "u4-app".into(),
            document.to_string_lossy().into_owned(),
        ]);
        let second = WindowId::from_raw(std::num::NonZeroU64::new(7).unwrap());
        set_focused_window_for_test_support(Some(second));
        SignalRuntime::flush();
        set_focused_window_for_test_support(None);
        assert_eq!(
            take_pending_window_ops_for_test_support(),
            [(second, WindowOp::Foreground)],
            "the window in use keeps the front"
        );
    });
}
