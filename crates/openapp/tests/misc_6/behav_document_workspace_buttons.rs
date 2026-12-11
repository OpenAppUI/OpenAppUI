//! A document workspace is a button target: `.submits(&workspace, request)`
//! serves the request through the workspace's one open door and is disabled
//! while a request is served (the binding's default busy state, as with a
//! scoped task), and `.refreshes(&workspace)` re-reads its records.

use std::cell::RefCell;
use std::sync::Arc;

use openapp::prelude::*;
use openapp::{DocumentOpenRequest, DocumentWorkspace, NativeDocumentStorage, WidgetApp};
use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_signals::SignalRuntime;

thread_local! {
    static SPAWNED: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}
/// Holds spawned work without polling it: an accepted request stays pending,
/// and every accepted request or re-read is one spawn.
struct Hold;
impl Spawner for Hold {
    fn spawn_local(&self, future: LocalBoxFuture<'static, ()>) {
        SPAWNED.with(|s| s.borrow_mut().push(future));
    }
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send>) {}
}
fn spawned() -> usize {
    SPAWNED.with(|s| s.borrow().len())
}

#[test]
fn workspace_buttons_serve_open_requests_and_re_read_records() {
    openapp_widgets_testkit::on_main(|| {
        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), Arc::new(NativeDocumentStorage), None);
        let app = {
            let workspace = workspace.clone();
            WidgetApp::new(move || {
                WidgetApp::root(
                    column()
                        .child(button("Open notes").submits(
                            &workspace,
                            DocumentOpenRequest::Path("/nonexistent/notes.txt".into()),
                        ))
                        // The holding spawner never finishes the records read, so the
                        // refresh button would stay loading; the door is pinned
                        // with the busy look opted out.
                        .child(
                            button("Refresh records")
                                .refreshes(&workspace)
                                .while_busy(openapp::WhileBusy::Clickable),
                        ),
                )
            })
        };
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 200.0,
        })
        .unpainted()
        .install(app);
        install_spawner(Arc::new(Hold));
        let _ = h.tick();
        let _ = workspace.records_signal();
        SignalRuntime::flush();

        // Open: the click reaches request_open, which accepts and goes pending.
        assert!(!workspace.pending_signal().peek(), "nothing requested yet");
        let before = spawned();
        h.click_label("Open notes");
        SignalRuntime::flush();
        assert!(
            workspace.pending_signal().peek(),
            "the click served the request through the workspace's open door"
        );
        assert_eq!(spawned(), before + 1, "one accepted request");

        // Pending: the button follows the workspace and a second click does nothing.
        let _ = h.tick();
        h.click_label("Open notes");
        SignalRuntime::flush();
        assert_eq!(
            spawned(),
            before + 1,
            "no second request while one is served"
        );

        // Refresh: the click re-reads the records.
        let before = spawned();
        h.click_label("Refresh records");
        SignalRuntime::flush();
        assert!(
            spawned() > before,
            "the click re-read the workspace's records"
        );
    });
}
