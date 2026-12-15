//! Tier 2 — rebuild the UI while keeping app state, with no opt-in. RED until:
//! - the engine takes rebuild requests from any thread
//!   (`openapp_async::hot_reload::{request_rebuild, take_rebuild_request}`);
//! - a window body is a re-callable closure the window keeps: `WidgetApp::new`
//!   and `new_as` take `impl Fn() -> Child + 'static`, and `WidgetApp::build`
//!   takes the state once and a body that borrows it;
//! - the runtime's per-turn drain turns a request into a rebuild of every
//!   window body (`Runtime::rebuild_body`);
//! - the opt-in `hot_rebuild` wrapper is gone (one door, not two);
//! - `watched_style` requests a rebuild when a save changes its declared fields;
//! - `request_rebuild` reaches apps through the umbrella.
//! Greens with `behav_hot_rebuild_reruns_window_bodies` and
//! `seam_hot_reload_watched_style::a_save_that_changes_the_declared_fields_requests_a_rebuild`.

fn code(rel: &str) -> String {
    let root = xtask::walk::resolve_workspace_root();
    let path = root.join(rel);
    let text = xtask::walk::read_source(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .without_comments()
        .to_owned();
    // One line per signature whatever the layout: rustfmt splits a long one
    // after `(` and leaves a trailing comma before `)`.
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(", )", ")")
        .replace("( ", "(")
        .replace(" )", ")")
}

#[test]
fn window_bodies_rebuild_on_request() {
    let mut findings = Vec::new();
    let engine = code("crates/openapp-async/src/hot_reload.rs");
    for door in [
        "pub fn request_rebuild()",
        "pub fn take_rebuild_request() -> bool",
    ] {
        if !engine.contains(door) {
            findings.push(format!("openapp_async::hot_reload: `{door}`"));
        }
    }
    let app = code("crates/openapp-widget/src/app.rs");
    for door in [
        "pub fn new(build: impl Fn() -> Child + 'static) -> Self",
        "pub fn new_as(window: WindowId, build: impl Fn() -> Child + 'static) -> Self",
        "pub fn build<S: Clone + 'static>(state: impl FnOnce() -> S, body: impl Fn(&S) -> Child + 'static) -> (Self, S)",
    ] {
        if !app.contains(door) {
            findings.push(format!("openapp_widget::WidgetApp: `{door}`"));
        }
    }
    if !app.contains("openapp_async::hot_reload::take_rebuild_request()")
        || !app.contains(".rebuild_body()")
    {
        findings.push(
            "the runtime's per-turn drain rebuilds every window body on a request".to_string(),
        );
    }
    let runtime = code("crates/openapp-widget/src/runtime.rs");
    if !runtime.contains("fn rebuild_body(&mut self)") {
        findings.push("Runtime::rebuild_body(&mut self)".to_string());
    }
    let reactive = code("crates/openapp-widget/src/reactive.rs");
    if reactive.contains("pub fn hot_rebuild") {
        findings.push("the opt-in `hot_rebuild` wrapper still exists".to_string());
    }
    let sheet = code("crates/openapp-style/src/hot_reload/style_sheet.rs");
    if !sheet.contains("request_rebuild()") {
        findings
            .push("watched_style requests a rebuild when its declared fields change".to_string());
    }
    let umbrella = code("crates/openapp/src/lib.rs");
    if !umbrella.contains("pub use openapp_async::hot_reload::request_rebuild;") {
        findings
            .push("umbrella: `pub use openapp_async::hot_reload::request_rebuild;`".to_string());
    }
    if umbrella.contains("hot_rebuild") {
        findings.push("umbrella still re-exports `hot_rebuild`".to_string());
    }
    let umbrella_app = code("crates/openapp/src/widget_app.rs");
    for door in [
        "pub fn new(build: impl Fn() -> openapp_widget::build_arena::Child + 'static) -> Self",
        "pub fn build<S: Clone + 'static>(state: impl FnOnce() -> S, body: impl Fn(&S) -> openapp_widget::build_arena::Child + 'static) -> (Self, S)",
    ] {
        if !umbrella_app.contains(door) {
            findings.push(format!("openapp::WidgetApp: `{door}`"));
        }
    }
    assert!(
        findings.is_empty(),
        "{} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}
