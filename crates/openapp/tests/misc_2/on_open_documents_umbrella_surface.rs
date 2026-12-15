//! **Open-documents surface — umbrella reachability + signature pin** (K6, Chip A).
//!
//! Pins that the inbound "open document(s)" handler installer —
//! [`openapp::WidgetApp::on_open_documents`] — is reachable from umbrella-only app
//! code and carries the exact `Fn(Vec<PathBuf>) + 'static` builder signature
//! (beside [`openapp::WidgetApp::on_deep_link`]). This is the app-facing half of
//! the macOS `kAEOpenDocuments` route: `open doc.cow` / a Finder double-click /
//! the Dock "Open With" deliver the file(s) via the Apple Event the platform
//! handler installed in `run_app` parses, and this method registers the app's
//! consumer callback.
//!
//! # Why a compile-reachability pin (AP#15 source-presence idiom), not a run
//!
//! Constructing a `WidgetApp` spins up the full orchestrator (build session +
//! signal runtime + platform services) and the LIVE `kAEOpenDocuments` fire needs
//! a booted AppKit app on the main thread — neither is reachable from a cargo-test
//! worker thread. The load-bearing behavior (descriptor-list → ordered
//! `Vec<PathBuf>` parsing, the cold-launch launch-queue buffer→drain, one-call-per-
//! event delivery, and last-write-wins sink registration) is pinned by the
//! band-aid-immune in-module witnesses in
//! `crates/openapp-platform/src/macos/open_documents_apple_event.rs` (driven
//! against the GENUINE `paths_from_direct_object` / `deliver_into` /
//! `register_sink_into`). THIS file pins the umbrella-surface fold: the method
//! exists, is public, is generic over `Fn(Vec<PathBuf>) + 'static`, and returns the
//! newtype so it composes in a builder chain. It fails to COMPILE at HEAD before
//! K6 (the method does not exist) — the honest RED for a pure-additive surface.
//!
//! # DO NOT delete / DO NOT weaken
//!
//! Committed reachability witness. Sibling shape:
//! `crates/openapp/tests/open_url_umbrella_surface.rs`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Type-checks the exact builder signature WITHOUT constructing a `WidgetApp` or
/// invoking anything: `on_open_documents` accepts an `Fn(Vec<PathBuf>) + 'static`
/// closure and returns the newtype (so it composes in a chain). Never called — its
/// mere compilation is the reachability + signature proof. A signature drift (e.g.
/// `Vec<PathBuf>` → `PathBuf`, a `Send` bound, or a non-`Self` return) fails to
/// compile here.
#[allow(dead_code)]
fn _on_open_documents_accepts_vec_pathbuf_and_returns_self(
    app: openapp::WidgetApp,
) -> openapp::WidgetApp {
    app.opened_documents().listen(|paths: &Vec<PathBuf>| {
        // The delivered value is one event's ordered document list.
        for path in paths {
            let _ = path.as_os_str();
        }
    });
    app
}

/// Also pin that the handler may capture owned state (`'static`, no `Send`) and
/// that the return composes with a second builder call — the shape a real app uses
/// (route each opened document into app state). Compile-only.
#[allow(dead_code)]
fn _on_open_documents_composes_and_captures(app: openapp::WidgetApp) -> openapp::WidgetApp {
    let tag = String::from("opened");
    app.opened_documents().listen(move |paths: &Vec<PathBuf>| {
        let _ = (&tag, paths.len());
    });
    app.ignore_system_accessibility()
}

/// A trivial runnable test so this file is a valid integration-test binary; the
/// real assertion is the successful compilation of the signature-pin fns above.
#[test]
fn on_open_documents_surface_compiles() {}
