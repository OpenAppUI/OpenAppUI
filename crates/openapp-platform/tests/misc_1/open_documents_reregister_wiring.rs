//! K10 diagnostic (AP#15 source-presence) — the `kAEOpenDocuments` handler must
//! be RE-REGISTERED with the `NSAppleEventManager` AFTER AppKit's launch-time
//! default registration, or the odoc event never reaches OpenApp's handler.
//!
//! # The empirical breakage (G61, CoWriter-on-OpenApp)
//!
//! In a real ad-hoc-signed `.app` bundle, `open doc.cow` (cold + warm) fronts
//! the app but `WidgetApp::on_open_documents` never fires — while
//! `open CoWriter.app --args doc.cow` (argv) works. Root cause: `NSApplication`
//! installs its OWN `kAEOpenDocuments` Apple-Event handler during
//! `applicationDidFinishLaunching:`, and `-[NSAppleEventManager
//! setEventHandler:andSelector:forEventClass:andEventID:]` is **last-write-wins**
//! per `(class, id)`. OpenApp's install (in `run_app`, BEFORE the event loop
//! takes the main thread) lands FIRST, so AppKit's registration lands AFTER and
//! silently replaces it. `kAEGetURL` escapes this because AppKit registers no
//! competing handler for it — which is why the sibling route this was modelled
//! on never surfaced the defect.
//!
//! # What this pins (headless-honest)
//!
//! A live Apple-Event fire needs a booted AppKit app on the main thread — out of
//! reach for a cargo-test worker thread (and full live verification of the real
//! bundle is the consumer's job, per the K10 card). What IS verifiable headlessly
//! is the REGISTRATION MECHANISM + its WIRING into the post-launch hook — encoded
//! here as real source assertions (the house AP#15 idiom, not a comment):
//!
//! 1. a `reregister_open_documents_apple_event_handler` public entry point exists
//!    (the post-launch re-registration the fix adds);
//! 2. the manager registration is FACTORED into a shared helper
//!    (`register_handler_with_manager`) + a get-or-create-then-register core
//!    (`ensure_handler_and_register`) that BOTH `install_…` and `reregister_…`
//!    go through — so a repeat call RE-APPLIES the registration (it is no longer
//!    the old first-install-wins no-op that skipped re-registration);
//! 3. the re-registration is WIRED into `OpenAppHandler::resumed` under a macOS
//!    cfg — the winit hook that fires at/after `applicationDidFinishLaunching:`,
//!    i.e. AFTER AppKit's own registration (last-write-wins in OpenApp's favor).
//!
//! This file references NO crate symbols, so it always COMPILES; it FAILS on disk
//! at HEAD (the fn + wiring are absent) and GREENS when K10 lands. It is the AP#18
//! revert-replay witness: reverting the production diff removes these source
//! strings → RED again. The state-preservation half of the contract (a re-register
//! REUSES the handler, so its sink + launch-queue survive) is pinned behaviorally
//! by `reregister_reuses_handler_but_reapplies_registration` in the module's own
//! `#[cfg(test)]` unit tests.
//!
//! Greens when: K10 (openapp-platform kAEOpenDocuments re-registration) lands.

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
const APP_SRC: &str = "src/app.rs";

#[test]
fn reregister_entry_point_exists() {
    let norm = code_only_ws(&read_crate_source(OPEN_DOCS_SRC));
    assert!(
        norm.contains("pub fn reregister_open_documents_apple_event_handler()"),
        "K10: `pub fn reregister_open_documents_apple_event_handler()` must exist \
         — the post-launch re-registration entry point that makes OpenApp's \
         kAEOpenDocuments handler win last over AppKit's applicationDidFinishLaunching \
         default registration. Absent at HEAD; greens when K10 lands."
    );
}

#[test]
fn manager_registration_is_factored_and_reused() {
    let norm = code_only_ws(&read_crate_source(OPEN_DOCS_SRC));

    // The raw `setEventHandler:…forEventClass:…andEventID:` registration must be
    // factored into a shared helper, so BOTH the initial install and the
    // post-launch re-register re-apply the SAME registration to the SAME handler.
    assert!(
        norm.contains("fn register_handler_with_manager(") && norm.contains("setEventHandler:"),
        "K10: the NSAppleEventManager registration must be factored into a shared \
         `register_handler_with_manager(...)` helper (reused by install + reregister)."
    );

    // The get-or-create-then-register core: first call creates + stashes the
    // process-lifetime handler; EVERY call re-applies the manager registration
    // (this is what replaces the old first-install-wins no-op that skipped
    // re-registration on the second call — the bug).
    assert!(
        norm.contains("fn ensure_handler_and_register("),
        "K10: install + reregister must both route through a shared \
         `ensure_handler_and_register(...)` that ALWAYS re-applies the manager \
         registration (no longer a first-install-wins no-op that skips it)."
    );

    // Both public entry points must delegate to that core (so both re-apply the
    // registration rather than one of them short-circuiting).
    let install_body = norm
        .split("pub fn install_open_documents_apple_event_handler()")
        .nth(1)
        .expect("install fn present");
    let install_body = install_body
        .split("pub fn ")
        .next()
        .expect("install fn body");
    assert!(
        install_body.contains("ensure_handler_and_register("),
        "K10: install_open_documents_apple_event_handler must delegate to \
         ensure_handler_and_register (always (re-)registers with the manager)."
    );

    let rereg_body = norm
        .split("pub fn reregister_open_documents_apple_event_handler()")
        .nth(1)
        .expect("reregister fn present");
    let rereg_body = rereg_body.split("pub fn ").next().expect("reregister body");
    assert!(
        rereg_body.contains("ensure_handler_and_register("),
        "K10: reregister_open_documents_apple_event_handler must delegate to \
         ensure_handler_and_register (re-applies the manager registration)."
    );
}

#[test]
fn reregister_is_wired_into_post_launch_resumed_hook() {
    let src = read_crate_source(APP_SRC);
    let norm = code_only_ws(&src);

    // The call must be present at all (comments stripped — a doc mention does not
    // count).
    assert!(
        norm.contains("reregister_open_documents_apple_event_handler("),
        "K10: run_app's post-launch hook must CALL \
         reregister_open_documents_apple_event_handler — the re-registration that \
         beats AppKit's applicationDidFinishLaunching default (last-write-wins)."
    );

    // And it must live inside the `resumed` fn — the winit hook that fires at/after
    // applicationDidFinishLaunching: (i.e. AFTER AppKit's own registration), not in
    // the early `run_app` install site (which lands BEFORE AppKit and loses).
    let resumed_body = norm
        .split("fn resumed(")
        .nth(1)
        .expect("resumed fn present");
    // Bound the slice to the resumed fn by cutting at the next fn boundary that
    // starts a sibling handler method.
    let resumed_body = resumed_body
        .split("fn window_event(")
        .next()
        .expect("resumed fn body");
    assert!(
        resumed_body.contains("reregister_open_documents_apple_event_handler("),
        "K10: the reregister call must be wired INSIDE OpenAppHandler::resumed (the \
         post-applicationDidFinishLaunching hook), so our handler re-registers AFTER \
         AppKit's launch-time registration."
    );

    // It must be macOS-gated (the whole route is AppKit-only).
    assert!(
        norm.contains("cfg (target_os = \"macos\")") || norm.contains("cfg(target_os = \"macos\")"),
        "K10: the reregister call must be behind a macOS cfg."
    );
}
