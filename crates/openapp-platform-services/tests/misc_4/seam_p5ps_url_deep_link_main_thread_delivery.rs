//! GREEN acceptance witness (greenfield, compile-then-behave) —
//! Phase 5.0-platform-services card **p5ps-11** (Url service, main-thread
//! delivery LOCK).
//!
//! **Authored at execution** (the `MockUrlService` symbol did not exist before
//! p5ps-11). This witness LOCKS the property that the inbound deep-link stream is
//! delivered on the **main thread**: a spy `Event::subscribe()` on `deep_links()`
//! captures `std::thread::current().id()` each time it observes a `Some(url)`,
//! and the test asserts the captured `ThreadId` == the test (main) thread's id
//! AND the URL value matches.
//!
//! # Why this greens trivially-correctly today, and what it LOCKS
//!
//! `Signal<T>` is `!Send` / main-thread-pinned by construction
//! (`Signal::new` / `get` / `set` all `assert_main_thread`; the type carries
//! `PhantomData<*const T>` — `crates/openapp-signals/src/signal.rs`), so the
//! current `MockUrlService::emit_deep_link` → `Event::fire` → effect path is
//! main-thread by type. The witness exists to LOCK that: a future channel-poll
//! or off-main producer refactor of the deep-link producer (e.g. delivering
//! `application:openURLs:` via a worker thread that `Event::fire`s from off-main)
//! would write the signal from another thread and re-RED the `ThreadId`
//! assertion below — the AP#18 revert-replay arm.
//!
//! # Band-aid-immune (AP#15)
//!
//! The observable is the genuine *producing* thread id captured INSIDE the
//! production effect after a real `Event::fire` → `flush` round-trip — not a
//! return value, getter, or trace. A decoupled `deep_links()` (returning a
//! different signal than `emit_deep_link` writes) leaves the spy cell `None` →
//! the URL-matched assertion FAILS.
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken the assertion
//!
//! Committed AP#15 acceptance witness on `main`. See
//! `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-11) +
//! `DECISIONS.md` §Url (D2).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::thread::ThreadId;

use openapp_platform_services::{install_platform_defaults, PlatformServices, Url};
use openapp_signals::{SignalRuntime, SignalScope};

/// The installed bundle, its inbound stream bound to the production producer
/// route (`launch_routes`) — hunt U6-14: the ONE inbound stream is the
/// bundle's.
fn inbound() -> PlatformServices {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())
        .expect("reset owners");
    registry
        .reset_selected(&["openapp_platform::launch_routes::routes"])
        .expect("reset routes");
    install_platform_defaults()
}

/// One inbound occurrence through `launch_routes::push_deep_link`.
fn push(services: &PlatformServices, url: Url) {
    openapp_platform::launch_routes::bind_deep_links(services.deep_links());
    openapp_platform::launch_routes::push_deep_link(url);
}

/// The inbound deep link is delivered on the MAIN thread: a spy `Event::subscribe()` on
/// `deep_links()` captures `thread::current().id()` (and the URL) each
/// time it observes a `Some(url)`; after `emit_deep_link(url)` + flush the
/// captured `ThreadId` equals the test (main) thread's id and the URL matches.
#[test]
fn mock_url_service_deep_link_is_delivered_on_the_main_thread() {
    let scope = SignalScope::new();
    scope.run(|| {
        let link: Url = "myapp://open/main-thread"
            .parse()
            .expect("myapp://open/main-thread is a valid URL");

        // The thread the test (and the signals runtime) run on — the main
        // thread under `cargo test`'s `#[test]` harness for a bare test.
        let test_thread = std::thread::current().id();

        let service = inbound();

        // --- Spy effect: capture the PRODUCING thread id + the observed URL
        // INSIDE the production effect, each time it sees a `Some(url)`.
        let seen_thread: Rc<Cell<Option<ThreadId>>> = Rc::new(Cell::new(None));
        let seen_url: Rc<Cell<Option<Url>>> = Rc::new(Cell::new(None));
        let seen_thread_eff = Rc::clone(&seen_thread);
        let seen_url_eff = Rc::clone(&seen_url);
        let deep_link = service.deep_links();
        let _eff = deep_link.subscribe(move |url| {
            seen_thread_eff.set(Some(std::thread::current().id()));
            seen_url_eff.set(Some(url.clone()));
        });

        // Registration run fired on the absence of a fired occurrence — nothing captured yet.
        SignalRuntime::flush();
        assert!(
            seen_thread.get().is_none(),
            "before any emit, the effect observes the absence of a fired occurrence and captures \
             no thread id"
        );

        // === The production trigger under test ===
        push(&service, link.clone());
        SignalRuntime::flush();

        // The seam assertion — the deep link was DELIVERED (the effect fired
        // with the genuine URL) ON the main thread (the captured producing
        // thread id == the test/main thread). A decoupled signal leaves both
        // cells None; an off-main producer would capture a different ThreadId.
        assert_eq!(
            seen_url.take(),
            Some(link),
            "after emit_deep_link(url)+flush, the subscribed effect must observe \
             the EXACT url through the production signal path (deep_links() \
             is the same signal emit_deep_link writes); a decoupled / unset \
             signal leaves this None"
        );
        assert_eq!(
            seen_thread.get(),
            Some(test_thread),
            "the inbound deep link must be DELIVERED on the main thread — the \
             producing thread id captured INSIDE the effect must equal the test \
             (main) thread's id. Signal<T> is main-thread-pinned by \
             construction; a future off-main / channel-poll producer would \
             capture a different ThreadId and re-RED this assertion (the AP#18 \
             revert-replay LOCK)."
        );
    });
}
