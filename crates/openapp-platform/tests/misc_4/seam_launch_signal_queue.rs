//! svc-11: typed URL Events preserve bursts, duplicates and subscriber boundaries.
use openapp_platform::launch_routes::{
    bind_deep_links, drain_launch_events, push_deep_link, queued_for_test_support,
};
use openapp_signals::{Event, SignalRuntime};
use std::cell::RefCell;
use std::rc::Rc;

fn reset_routes() {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())
        .expect("register launch-route owner");
    registry
        .reset_selected(&["openapp_platform::launch_routes::routes"])
        .expect("reset launch routes after fixture teardown");
}

#[test]
fn url_bursts_are_discrete_events_without_replay_or_coalescing() {
    openapp_test_worker::on_main(|| {
        reset_routes();
        {
            let urls = ["myapp://first", "myapp://second", "myapp://second"]
                .map(|text| url::Url::parse(text).unwrap());
            for url in &urls {
                push_deep_link(url.clone());
            }
            assert_eq!(queued_for_test_support(), (3, 0));
            let event = Event::new();
            bind_deep_links(event.clone());
            assert_eq!(
                queued_for_test_support(),
                (3, 0),
                "binding alone cannot lose cold payloads"
            );
            let seen = Rc::new(RefCell::new(Vec::new()));
            let values = seen.clone();
            let _subscription = event.subscribe(move |url: &url::Url| {
                // Re-entering route drainage from a subscriber preserves every occurrence.
                drain_launch_events();
                values.borrow_mut().push(url.clone());
            });
            drain_launch_events();
            assert_eq!(queued_for_test_support(), (0, 0));
            assert!(
                seen.borrow().is_empty(),
                "typed delivery occurs at the reactive flush"
            );
            SignalRuntime::flush();
            assert_eq!(seen.borrow().as_slice(), urls);

            let late = Rc::new(RefCell::new(Vec::new()));
            let values = late.clone();
            let _late_subscription = event.subscribe(move |url: &url::Url| {
                values.borrow_mut().push(url.clone());
            });
            SignalRuntime::flush();
            assert!(
                late.borrow().is_empty(),
                "Events do not replay earlier URLs"
            );
            let warm = url::Url::parse("myapp://warm").unwrap();
            push_deep_link(warm.clone());
            SignalRuntime::flush();
            assert_eq!(seen.borrow().len(), 4);
            assert_eq!(late.borrow().as_slice(), &[warm]);

            let replacement = Event::new();
            let replacement_seen = Rc::new(RefCell::new(Vec::new()));
            let values = replacement_seen.clone();
            let _replacement_subscription = replacement.subscribe(move |url: &url::Url| {
                values.borrow_mut().push(url.clone());
            });
            bind_deep_links(replacement);
            let replaced = url::Url::parse("myapp://replacement").unwrap();
            push_deep_link(replaced.clone());
            SignalRuntime::flush();
            assert_eq!(replacement_seen.borrow().as_slice(), &[replaced]);
            assert_eq!(
                seen.borrow().len(),
                4,
                "the replaced route no longer receives URLs"
            );
            assert_eq!(late.borrow().len(), 1);
        }
        reset_routes();
    });
}
