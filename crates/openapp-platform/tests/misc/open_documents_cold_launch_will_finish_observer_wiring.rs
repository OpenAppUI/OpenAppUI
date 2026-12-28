//! C8 diagnostic (AP#15 source-presence) — the `kAEOpenDocuments` handler must
//! be (re-)registered with the `NSAppleEventManager` from a
//! `NSApplicationWillFinishLaunchingNotification` observer, or a COLD
//! double-click's odoc event is eaten by AppKit before OpenApp ever wins the
//! handler slot.
//!
//! # The empirical breakage (G61 cold leg, CoWriter-on-OpenApp)
//!
//! K10 (`1e24492d3`) fixed the WARM case by re-registering OpenApp's odoc handler
//! from `OpenAppHandler::resumed` (the winit hook at/after
//! `applicationDidFinishLaunching:`), so OpenApp wins last-write-wins over
//! AppKit's launch-time default. But `resumed` runs AFTER
//! `applicationDidFinishLaunching:`, and a COLD double-click's `'odoc'` is
//! dispatched by AppKit DURING `finishLaunching` — between the
//! `WillFinishLaunching` and `DidFinishLaunching` notifications — so AppKit's own
//! handler eats it before `resumed` ever re-registers. Measured against the real
//! ad-hoc-signed bundle: cold sidecar untouched through 30s (twice); warm sidecar
//! adopted <3s; argv control green.
//!
//! # The fix this pins (Apple-documented remedy)
//!
//! Apple's Apple-Event Programming Guide says handlers must be installed in
//! `applicationWillFinishLaunching:` (or earlier), precisely because the app may
//! receive the launch Apple Event before `applicationDidFinishLaunching:`.
//! `WillFinishLaunching` is posted BEFORE AppKit dispatches the launch odoc, so
//! re-applying our registration there wins the slot in time. winit owns the
//! single NSApp delegate slot, so OpenApp cannot implement
//! `applicationWillFinishLaunching:` on the delegate — instead it observes the
//! `NSApplicationWillFinishLaunchingNotification` on the default
//! `NSNotificationCenter` (delegate-slot independent, exactly as the odoc handler
//! itself registers on the manager rather than the delegate) and re-registers
//! there. The observer is installed at handler-CREATION time (from
//! `install_open_documents_apple_event_handler`, in `run_app`, BEFORE the event
//! loop takes the main thread and BEFORE any event is pumped), so it is live when
//! `WillFinishLaunching` fires.
//!
//! # What this pins (headless-honest)
//!
//! A live Apple-Event fire (and the real cold-launch interleave of AppKit's
//! registration vs its odoc dispatch) needs a booted AppKit `.app` bundle on the
//! main thread — out of reach for a cargo-test worker thread, and the real-bundle
//! cold repro is the consumer's live leg (`packaging/README.md`). What IS
//! verifiable headlessly is the WIRING — encoded here as real source assertions
//! (the house AP#15 idiom):
//!
//! 1. the handler class carries a `handleWillFinishLaunching:` selector whose body
//!    re-applies the manager registration (`register_handler_with_manager`);
//! 2. a `install_will_finish_launching_observer` helper registers that selector as
//!    an observer of `NSApplicationWillFinishLaunchingNotification` on the default
//!    `NSNotificationCenter` (`addObserver_selector_name_object`);
//! 3. the observer install is wired into the handler-CREATION path
//!    (`ensure_handler_and_register`), so it lands at the early
//!    `install_open_documents_apple_event_handler` site — before the event loop is
//!    pumped — and exactly once (rides on the once-only creation, not on every
//!    re-registration).
//!
//! This file references NO crate symbols, so it always COMPILES; it FAILS on disk
//! at HEAD (the fn + selector + wiring are absent) and GREENS when C8 lands. It is
//! the AP#18 revert-replay witness: reverting the production diff removes these
//! source strings → RED again. The once-only-creation half of the contract is
//! pinned behaviorally by `will_finish_observer_rides_on_handler_creation_once` in
//! the module's own `#[cfg(test)]` unit tests.

use std::fs;

fn read_crate_source(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

/// Strip `//` line comments (so a mention inside a doc/line comment cannot
/// false-green a `contains` against real code) and collapse all runs of
/// whitespace to single spaces (so line-wrapping / indentation does not defeat a
/// signature match).
fn code_only_ws(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const OPEN_DOCS_SRC: &str = "src/macos/open_documents_apple_event.rs";

#[test]
fn will_finish_launching_selector_exists_and_reregisters() {
    let norm = code_only_ws(&read_crate_source(OPEN_DOCS_SRC));

    assert!(
        norm.contains("handleWillFinishLaunching:"),
        "C8: the handler class must carry a `handleWillFinishLaunching:` selector — \
         the NSApplicationWillFinishLaunchingNotification observer callback that \
         re-registers OpenApp's odoc handler BEFORE AppKit dispatches the \
         cold-launch odoc. Absent at HEAD; greens when C8 lands."
    );

    // The selector body must re-apply the manager registration (the whole point:
    // win the (aevt,odoc) slot before AppKit's finishLaunching dispatch).
    let sel_body = norm
        .split("fn handle_will_finish_launching")
        .nth(1)
        .expect("handle_will_finish_launching fn present");
    let sel_body = sel_body.split("fn ").next().expect("selector fn body");
    assert!(
        sel_body.contains("register_handler_with_manager"),
        "C8: handle_will_finish_launching must call register_handler_with_manager — \
         re-applying our registration so we win the odoc slot before AppKit's \
         finishLaunching dispatch."
    );
}

#[test]
fn will_finish_observer_is_installed_on_default_notification_center() {
    let norm = code_only_ws(&read_crate_source(OPEN_DOCS_SRC));

    assert!(
        norm.contains("fn install_will_finish_launching_observer("),
        "C8: a `install_will_finish_launching_observer(...)` helper must register \
         the handler as an NSApplicationWillFinishLaunchingNotification observer."
    );

    let helper_body = norm
        .split("fn install_will_finish_launching_observer(")
        .nth(1)
        .expect("observer-install fn present");
    let helper_body = helper_body.split("\nfn ").next().unwrap_or(helper_body);
    // Bound roughly by the next top-level fn keyword after ws-collapse.
    let helper_body = helper_body.split(" fn ").next().unwrap_or(helper_body);

    assert!(
        helper_body.contains("addObserver_selector_name_object"),
        "C8: install_will_finish_launching_observer must register via \
         addObserver:selector:name:object: on the default NSNotificationCenter."
    );
    assert!(
        helper_body.contains("NSApplicationWillFinishLaunchingNotification"),
        "C8: the observer must be keyed on NSApplicationWillFinishLaunchingNotification \
         — the notification AppKit posts BEFORE it dispatches the launch odoc \
         (whereas resumed / DidFinishLaunching is too late for the cold event)."
    );
    assert!(
        helper_body.contains("handleWillFinishLaunching:"),
        "C8: the observer registration must name the handleWillFinishLaunching: \
         selector."
    );
}

#[test]
fn observer_install_is_wired_into_handler_creation() {
    let norm = code_only_ws(&read_crate_source(OPEN_DOCS_SRC));

    // The observer install must ride on the handler-CREATION path
    // (`ensure_handler_and_register`), so it lands at the early
    // `install_open_documents_apple_event_handler` site (before the event loop is
    // pumped) and exactly once — NOT on every re-registration, which would re-add
    // the observer on each `resumed`.
    let ensure_body = norm
        .split("fn ensure_handler_and_register(")
        .nth(1)
        .expect("ensure_handler_and_register fn present");
    let ensure_body = ensure_body.split(" fn ").next().expect("ensure fn body");
    assert!(
        ensure_body.contains("install_will_finish_launching_observer"),
        "C8: ensure_handler_and_register must install the WillFinishLaunching \
         observer on the (once-only) handler-creation path, so it is live before \
         the event loop pumps the cold-launch odoc, and is not re-added on every \
         resumed re-registration."
    );
}
