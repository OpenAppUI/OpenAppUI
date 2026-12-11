//! Windows-port Wave 2 (plat-13): the platform-neutral launch routes at the
//! PUBLIC surface — the exact functions the umbrella `WidgetApp` (consumer)
//! and the macOS Apple-Event handlers / Windows argv-pipe producers call.
//! Pins the cold-launch contract end to end on every host: a push before a
//! sink is queued, registering drains oldest-first one delivery per call,
//! later pushes go straight to the sink, a second sink replaces the first.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, plat-13).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_platform::launch_routes::{
    bind_deep_links, bind_opened_documents, push_deep_link, push_open_documents,
    queued_for_test_support,
};
use openapp_signals::{Event, SignalRuntime};
use url::Url;
// Typed Events deliver at flush.

#[test]
fn open_documents_route_queues_then_drains_per_event_into_the_registered_sink() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::launch_routes::routes"])
            .expect("reset after fixture teardown")
    };
    push_open_documents(vec![
        PathBuf::from("/cold/a.cow"),
        PathBuf::from("/cold/b.cow"),
    ]);
    push_open_documents(vec![PathBuf::from("/cold/c.cow")]);
    assert_eq!(
        queued_for_test_support(),
        (0, 2),
        "two events = two queue entries"
    );

    let seen: Rc<RefCell<Vec<Vec<PathBuf>>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let documents = Event::new();
    let _documents =
        documents.subscribe(move |docs: &Vec<PathBuf>| sink.borrow_mut().push(docs.clone()));
    bind_opened_documents(documents);
    SignalRuntime::flush();
    assert_eq!(
        *seen.borrow(),
        vec![
            vec![PathBuf::from("/cold/a.cow"), PathBuf::from("/cold/b.cow")],
            vec![PathBuf::from("/cold/c.cow")],
        ],
        "drained oldest-first, one call per event, event boundaries kept"
    );
    assert_eq!(queued_for_test_support(), (0, 0));

    push_open_documents(vec![PathBuf::from("/warm/d.cow")]);
    SignalRuntime::flush();
    assert_eq!(
        seen.borrow().len(),
        3,
        "a warm push reaches the sink directly"
    );

    // Last-write-wins: a replacement sink takes over.
    let second: Rc<RefCell<Vec<Vec<PathBuf>>>> = Rc::new(RefCell::new(Vec::new()));
    let sink2 = Rc::clone(&second);
    let replacement = Event::new();
    let _replacement =
        replacement.subscribe(move |docs: &Vec<PathBuf>| sink2.borrow_mut().push(docs.clone()));
    bind_opened_documents(replacement);
    push_open_documents(vec![PathBuf::from("/warm/e.cow")]);
    SignalRuntime::flush();
    assert_eq!(seen.borrow().len(), 3, "the replaced sink no longer fires");
    assert_eq!(second.borrow().len(), 1);
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::launch_routes::routes"])
            .expect("reset after fixture teardown")
    };
}

#[test]
fn deep_link_route_queues_then_drains_in_order_into_the_registered_sink() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::launch_routes::routes"])
            .expect("reset after fixture teardown")
    };
    for u in ["myapp://a/1", "myapp://b/2"] {
        push_deep_link(Url::parse(u).unwrap());
    }
    assert_eq!(queued_for_test_support(), (2, 0));
    let seen: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let links = Event::new();
    let _links = links.subscribe(move |url: &Url| sink.borrow_mut().push(url.clone()));
    bind_deep_links(links);
    SignalRuntime::flush();
    assert_eq!(
        seen.borrow().iter().map(|u| u.as_str()).collect::<Vec<_>>(),
        vec!["myapp://a/1", "myapp://b/2"]
    );
    push_deep_link(Url::parse("myapp://c/3").unwrap());
    SignalRuntime::flush();
    assert_eq!(seen.borrow().len(), 3);
    assert_eq!(queued_for_test_support(), (0, 0));
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::launch_routes::routes"])
            .expect("reset after fixture teardown")
    };
}
