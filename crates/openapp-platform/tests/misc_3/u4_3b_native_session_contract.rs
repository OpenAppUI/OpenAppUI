//! Source arms pair the portable controller witnesses with actual native producers.
use std::path::Path;
fn code(path: &str) -> String {
    let source =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(path))
            .unwrap();
    openapp_test_source::walk::lex(&source)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn windows_session_windowproc_handles_query_and_commit_before_reactive_callbacks() {
    let source = code("windows/message_window.rs");
    let dispatch = &source
        [source.find("fn dispatch(").unwrap()..source.find("impl Drop for MessageWindow").unwrap()];
    let query = dispatch
        .find("NativeRequest::SessionQuery")
        .expect("synchronous native query");
    let end = dispatch
        .find("NativeRequest::SessionEnd(wparam != 0)")
        .expect("committed/cancelled native end");
    let events = dispatch.find("self.raw.fire").unwrap();
    assert!(query < events && end < events);
    let wndproc = &source[source
        .find(r#"unsafe extern "system" fn wnd_proc"#)
        .unwrap()..];
    assert!(
        wndproc.contains("let mw = slot.borrow().clone()?"),
        "release thread-local borrow before app code"
    );
    // One line whatever rustfmt's layout of the `if` block.
    let flat = wndproc.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("if msg == super::msg_decode::WM_QUERYENDSESSION { return LRESULT(0); }"),
        "policy panic must veto rather than approve without reservation"
    );
    assert!(source.contains("assert!(d::WM_QUERYENDSESSION == w::WM_QUERYENDSESSION)"));
    assert!(source.contains("assert!(d::WM_ENDSESSION == w::WM_ENDSESSION)"));
}
#[test]
fn registration_precedes_native_startup_and_message_window_failure_is_fatal() {
    let source = code("app.rs");
    let run = &source[source.find("pub fn run_app<A:").unwrap()
        ..source.find("pub fn run_app_pumped<A:").unwrap()];
    assert!(
        run.find("QuitHandler::new(app, config)").unwrap()
            < run
                .find("builder.build()")
                .unwrap_or_else(|| run.find(".build()").unwrap())
    );
    let init = &source[source.find("fn windows_main_thread_init").unwrap()
        ..source.find("pub fn run_app<A:").unwrap()];
    assert!(
        init.contains("message_window::install()?"),
        "session handler cannot silently degrade"
    );
}
#[test]
fn last_content_and_chrome_only_exit_gates_run_before_close_and_preserve_replacement_interlock() {
    let source = code("app.rs");
    assert!(source
        .contains("self.is_last_app_content_window(id) || !self.any_app_content_windows_remain()"));
    let close = &source[source.find("fn drain_pending_closes").unwrap()
        ..source.find("fn drain_quit_request").unwrap()];
    assert!(
        close.find("is_app_ending_close").unwrap()
            < close.find("self.app.on_window_close").unwrap()
    );
    assert!(close.contains("!self.any_app_content_open_pending()"));
}
