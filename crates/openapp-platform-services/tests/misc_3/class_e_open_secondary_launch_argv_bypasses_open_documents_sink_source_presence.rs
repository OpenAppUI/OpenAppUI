//! **CLASS E (lifecycle sweep) — OPEN concept: a second launch's argv (single
//! instance) never reaches the ONE `on_open_documents` sink.**
//!
//! # The class
//!
//! OPEN is one concept reached by N routes — argv, `kAEOpenDocuments` (odoc),
//! deep-link (`kAEGetURL`), drag-drop. The framework's app-level document sink
//! is `WidgetApp::on_open_documents(impl Fn(Vec<PathBuf>))`, wired to the odoc
//! Apple-Event handler (`register_open_documents_sink`) and to the deep-link
//! signal (`on_deep_link`). Every OPEN route should converge there.
//!
//! # The instance this pins
//!
//! `openapp-platform-services` runs the single-instance guard: a SECOND launch
//! of the app forwards its argv to the already-running primary over the
//! single-instance socket, surfaced as `secondary_launches()`
//! (`src/single_instance.rs` / `src/unix_socket.rs`). When a user does `open MyApp --args
//! /path/to/doc.cow` (or the OS coalesces a re-open onto the running instance),
//! those document paths arrive on `secondary_launches` as argv — NOT on the
//! odoc route.
//!
//! But NOTHING bridges `secondary_launches` into `on_open_documents`: the
//! `openapp` / `openapp-widget` app layers wire `register_open_documents_sink`
//! (odoc) and `register_deep_link_sink` (GetURL) and offer no
//! `on_secondary_launch` / argv→sink bridge. So an app that registers
//! `on_open_documents` and is asked (via a warm second launch) to open a
//! document silently drops it — the same user-visible symptom as consumer G61
//! (`kAEOpenDocuments` never reaching the sink), on a different route.
//!
//! # RED means
//!
//! `secondary_launch_argv_must_bridge_into_the_open_documents_sink` is RED at
//! HEAD: `secondary_launches` has a producer in `openapp-platform-services`
//! but no consumer in the app layer bridges it to the open-documents sink.
//! GREEN only when the app layer subscribes to `secondary_launches` and
//! forwards the launch's document argv into the same sink odoc feeds — the
//! general fix (one Open drain that every route feeds).
//!
//! # Why source-presence (AP#15)
//!
//! Nothing headless can drive a real warm second launch / Apple Event
//! (consumer G61 §"No automated acceptance is possible"). The routing fact —
//! producer present, consumer absent — is read from the production source on
//! every OS. What remains untestable headlessly: a real warm second launch
//! delivering argv; an AppKit smoke (two `open` invocations against a bundle,
//! sidecar-probe as in G61) is the only live cover.
//!
//! Dependency-free (std-only), ungated. DO NOT `#[ignore]`.

use std::fs;
use std::path::{Path, PathBuf};

fn ps_src(rel: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Read a `src/`-relative file of the sibling `openapp` umbrella crate, which
/// owns the app-level OPEN sink bridges (`register_open_documents_sink_once`,
/// `register_deep_link_sink_once`). A moved file panics loudly.
fn openapp_src(rel: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp/src")
        .join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "../openapp/src/{rel} must be readable at {}: {e}",
            path.display()
        )
    })
}

/// FIXTURE: the single-instance layer really does surface a second launch's argv
/// as a signal — so there IS a route whose documents currently go nowhere.
#[test]
fn secondary_launches_producer_exists() {
    let code = ps_src("single_instance.rs");
    assert!(
        code.contains("secondary_launches") || code.contains("secondary_launch"),
        "fixture guard: openapp-platform-services must surface a second launch's \
         argv (secondary_launches). If this moved, re-derive the OPEN-route map."
    );
}

/// The app layer must bridge the second-launch argv into the SAME
/// `on_open_documents` sink the odoc route feeds — otherwise a warm second
/// launch asked to open a document drops it (G61-shaped, different route).
///
/// RED at HEAD: `register_open_documents_sink_once` + `register_deep_link_sink_once`
/// exist, but no `secondary_launch`/argv consumer bridges into the open-docs sink.
#[test]
fn secondary_launch_argv_must_bridge_into_the_open_documents_sink() {
    let code = openapp_src("widget_app.rs");

    // The odoc sink bridge is present (the OPEN drain exists) ...
    assert!(
        code.contains("bind_opened_documents"),
        "fixture guard: the odoc→on_open_documents bridge must exist in \
         openapp/src/widget_app.rs (the OPEN drain the argv route should also feed)."
    );

    // ... but no consumer bridges the single-instance second-launch argv into it.
    let bridges_secondary_launch = code.contains("secondary_launch");
    assert!(
        bridges_secondary_launch,
        "CLASS E (OPEN): a second launch's argv is surfaced by \
         openapp-platform-services as `secondary_launches`, but the app layer \
         (openapp/src/widget_app.rs) wires only the odoc \
         (register_open_documents_sink) and deep-link (register_deep_link_sink) \
         routes — nothing subscribes to `secondary_launches` to forward the \
         launch's document argv into `on_open_documents`. So `open MyApp --args \
         doc.cow` against a RUNNING instance silently drops the document (the G61 \
         symptom on the argv route). The OPEN concept needs ONE drain every route \
         feeds: bridge secondary_launch → the open-documents sink. Untestable \
         headlessly (no real warm second launch); an AppKit smoke \
         (two `open` calls + G61 sidecar probe) is the live cover."
    );
}
