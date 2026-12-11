//! Heat 1 lane D — hunt U6-14 residue (RED-first, AP#15 source-presence idiom).
//!
//! Inbound deep links have ONE door, `openapp::WidgetApp::deep_links`: the
//! occurrence stream is owned by the installed service bundle, not by any
//! handle an app can construct.
//!
//! 1. The exported `UrlService` trait has no `fn deep_links`.
//! 2. No `pub fn emit_deep_link` anywhere in openapp-platform-services:
//! inbound occurrences enter through `launch_routes`.
//! 3. No `pub fn new_on_main_thread` (`new()` is the one
//!    constructor and derives the main-thread proof itself).
//! 4. The umbrella re-exports no main-thread proof type (`MainThreadMarker`,
//!    `MainThread`): no umbrella-reachable signature takes one once the
//!    wrappers are gone.
//!
//! The behavioural arm (preservation, green at base by design) pins that a
//! link pushed through `launch_routes` reaches a `WidgetApp::deep_links`
//! subscriber.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};
use std::{cell::RefCell, rc::Rc};

use openapp::{App, WidgetApp, WindowConfig, WindowId};
use openapp_platform::{launch_routes as routes, window::empty_window_handle_for_test_support};
use openapp_platform_services::Url;
use openapp_signals::{SignalRuntime, SignalScope};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

#[test]
fn url_service_has_no_inbound_method_and_no_handle_injects_or_wraps() {
    let mut found = Vec::new();
    // (1) the trait body.
    let url =
        std::fs::read_to_string(crates().join("openapp-platform-services/src/url.rs")).unwrap();
    let url_lexed = xtask::walk::lex(&url).expect("source-presence input must lex");
    let lines: Vec<&str> = url_lexed.without_comments().lines().collect();
    if let Some(start) = lines
        .iter()
        .position(|l| l.starts_with("pub trait UrlService"))
    {
        for (n, line) in lines.iter().enumerate().skip(start) {
            let t = line.trim_start();
            if t.starts_with("fn deep_links") {
                found.push(format!("openapp-platform-services/src/url.rs:{} — `UrlService::deep_links` on the app-constructible trait", n + 1));
            }
            if *line == "}" {
                break;
            }
        }
    }
    // (2) + (3) every source file of the services crate.
    let mut files = Vec::new();
    rust_files(&crates().join("openapp-platform-services/src"), &mut files);
    files.sort();
    for file in files {
        let rel = file.strip_prefix(crates()).unwrap().display().to_string();
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in xtask::walk::lex(&text)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            let t = line.trim_start();
            if t.starts_with("pub fn emit_deep_link(") {
                found.push(format!(
                    "{rel}:{} — public inbound injector `emit_deep_link`",
                    n + 1
                ));
            }
            if t.starts_with("pub fn new_on_main_thread(") {
                found.push(format!(
                    "{rel}:{} — public `new_on_main_thread` beside `new()`",
                    n + 1
                ));
            }
        }
    }
    // (4) the umbrella.
    let lib = std::fs::read_to_string(crates().join("openapp/src/lib.rs")).unwrap();
    for (n, line) in lib.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("pub use ")
            && (t.contains("MainThreadMarker")
                || t.contains("::MainThread;")
                || t.contains("::MainThread,")
                || t.ends_with(" MainThread;"))
        {
            found.push(format!(
                "openapp/src/lib.rs:{} — main-thread proof re-exported on the umbrella: {t}",
                n + 1
            ));
        }
    }
    assert!(
        found.is_empty(),
        "{} finding(s) — `WidgetApp::deep_links` is the one inbound door; no constructible handle carries, injects \
         or wraps it (hunt U6-14):\n  {}",
        found.len(),
        found.join("\n  ")
    );
}

#[test]
fn a_link_pushed_through_launch_routes_reaches_the_widget_app_door() {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform::__test_resets(),
        )
        .expect("reset owners");
        registry
            .reset_selected(&["openapp_platform::launch_routes::routes"])
            .expect("reset fixture routes");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let mut app = WidgetApp::new(|| WidgetApp::root(openapp::button("Inbound")));
        let _listener = app
            .deep_links()
            .subscribe(move |url| sink.borrow_mut().push(url.clone()));
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
        let link = Url::parse("h1-lane-d://inbound/1").unwrap();
        routes::push_deep_link(link.clone());
        SignalRuntime::flush();
        assert_eq!(
            *seen.borrow(),
            vec![link],
            "the one inbound door hears the routed link"
        );
    });
}
