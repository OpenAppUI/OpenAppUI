//! GREEN acceptance witness (greenfield, compile-then-behave) —
//! Phase 5.0-platform-services card **p5ps-11** (Url service).
//!
//! **Authored at execution** (the `MockUrlService` symbol did not exist before
//! p5ps-11), shaped to GREEN against the freshly-landed real API and to re-RED
//! if the wiring is reverted (AP#18). This is the band-aid-immune (AP#15)
//! behavioral acceptance for the inbound deep-link signal path.
//!
//! # The genuine downstream observable (AP#15)
//!
//! The load-bearing observable is the ordered `Rc<RefCell<Vec<Url>>>` a
//! PRODUCTION `Event::subscribe()` subscribed to `MockUrlService::deep_links()`
//! APPENDS each observed `Some(url)` into — never a return value, a getter on the
//! source, a trace, or a `NextWake` proxy. The production path under test:
//!
//!   `emit_deep_link("myapp://a/1")`
//!     → `Event::fire(Some(a/1))` on the INNER signal  (one set per call)
//!   `SignalRuntime::flush()`
//!     → the subscribed effect re-runs, reads `Some(a/1)`, pushes `a/1`
//!   `emit_deep_link("myapp://b/2")` → set → flush → pushes `b/2`
//!
//! The Vec must equal EXACTLY `[a/1, b/2]` in order.
//!
//! # The mutations that flip this seam RED (AP#18 revert-replay)
//!
//! This GREEN seam is falsifiable against each wiring sub-step independently —
//! reverting any of these MUST re-RED the ordered-Vec assertion:
//!
//!   1. **Coalescing producer** — if `emit_deep_link` batched both URLs before a
//!      single flush (set only the LAST), `Event::fire` coalesces to the latest
//!      value before flush (`crates/openapp-signals/src/signal.rs`), so the
//!      subscribed effect would fire ONCE with `Some(b/2)` → the Vec is `[b/2]`
//!      ≠ `[a/1, b/2]` → FAILS. This pins the **one-occurrence-per-fire** contract.
//!   2. **Decoupled signal** — if `deep_links()` returned a different /
//!      fresh signal than the one `emit_deep_link` writes, the effect subscribes
//!      to a signal that never receives the writes → the Vec stays EMPTY → FAILS.
//!   3. **Dropped `Event::fire`** — if `emit_deep_link` merely stored the URL in
//!      a plain field (no `Event::fire`), the effect never re-fires → the Vec
//!      stays EMPTY → FAILS.
//!
//! A `emit_deep_link` that does the genuine per-call `Event::fire(Some(url))`
//! and a `deep_links()` that returns the same signal it writes are the
//! ONLY wiring that satisfies the ordered-Vec assertion.
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken the assertion
//!
//! Committed AP#15 acceptance witness on `main`. See
//! `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-11) +
//! `DECISIONS.md` §Url (D1/D2/D8). Sibling shape: the shipped locale seam
//! `tests/seam_p5i18n_locale_source_mock_to_signal.rs` (the only differences: an
//! `Option<Url>` payload + a `Vec` accumulator instead of a single-value cell,
//! since the discrete-event stream fires N times).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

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

/// The ordered inbound deep-link stream flows through the PRODUCTION signal
/// path: a spy `Event::subscribe()` on `MockUrlService::deep_links()` APPENDS each
/// observed `Some(url)` into a real `Rc<RefCell<Vec<Url>>>`; after
/// `emit_deep_link(a/1)` + flush then `emit_deep_link(b/2)` + flush, the Vec
/// equals EXACTLY `[a/1, b/2]` in order.
///
/// Mirrors the shipped locale `MockLocaleSource` → effect → `Signal<Vec<Locale>>`
/// shape, but accumulates a discrete-event Vec (the stream fires once per emit)
/// rather than overwriting a single-value cell.
#[test]
fn mock_url_service_emit_deep_link_propagates_ordered_links_to_subscribed_effect() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`. The
    // default-scope thread is the test thread here (bare test, no cross-thread
    // worker), so the scope binds correctly.
    let scope = SignalScope::new();
    scope.run(|| {
        let a1: Url = "myapp://a/1".parse().expect("myapp://a/1 is a valid URL");
        let b2: Url = "myapp://b/2".parse().expect("myapp://b/2 is a valid URL");

        // Production Url service mock, seeded to `None` (no link delivered yet)
        // per `MockUrlService::new()`.
        let service = inbound();

        // --- Spy effect: append each Some(url) observed INSIDE a production
        // effect into a genuine ordered Vec. Reading the signal subscribes the
        // effect to it (signals dep-tracking).
        let seen: Rc<RefCell<Vec<Url>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_eff = Rc::clone(&seen);
        let deep_link = service.deep_links();
        let _eff = deep_link.subscribe(move |url| {
            seen_eff.borrow_mut().push(url.clone());
        });

        // The registration run already fired once on the absence of a fired occurrence — assert
        // the Vec is still empty so the post-emit appends are real (and not a
        // pre-existing seed leaking in).
        SignalRuntime::flush();
        assert!(
            seen.borrow().is_empty(),
            "before any emit, the subscribed effect must observe the seeded \
             `None` and push nothing (MockUrlService::new seeds the deep-link \
             signal to None); the spy Vec is {:?}",
            seen.borrow()
        );

        // === The production trigger under test — ONE set per flush ===
        // First inbound deep link: emit + flush so the effect re-fires once.
        push(&service, a1.clone());
        SignalRuntime::flush();
        // Second inbound deep link: emit + flush so the effect re-fires again.
        push(&service, b2.clone());
        SignalRuntime::flush();

        // The seam assertion — the EXACT ordered sequence of links observed
        // INSIDE the effect after each real `Event::fire` → `flush` round-trip.
        // A coalescing producer (batch both before one flush) drops `a/1`
        // (Vec == [b/2]); a decoupled signal / dropped `Event::fire` leaves the
        // Vec empty — either fails here (see the file rustdoc's revert-replay
        // section).
        assert_eq!(
            *seen.borrow(),
            vec![a1, b2],
            "after emit_deep_link(a/1)+flush then emit_deep_link(b/2)+flush, the \
             subscribed effect must observe the EXACT ordered sequence \
             [myapp://a/1, myapp://b/2] through the production signal path \
             (one Event::fire per emit, flush re-runs the effect, \
             deep_links() is the same signal emit_deep_link writes). A \
             coalescing producer drops all-but-last; a decoupled / unset signal \
             leaves the Vec empty — either fails this assertion."
        );
    });
}
