//! Document workspace doors: recovery goes through the workspace's storage,
//! a damaged recent-files store never makes a clean document ask at close,
//! the close coordinator announces a dropped view, closing a document removes
//! its recovery file whatever happens to the handles, a document moves to the
//! window that shows it, a group of files opens as one request, and the
//! recent-files capacity and the document strings are the application's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openapp::{
    drain_main_thread_queue, install_spawner, tokio_spawner, BytePos, Document,
    DocumentCloseLabels, DocumentCloseTarget, DocumentCodec, DocumentError, DocumentIoError,
    DocumentIoErrorKind, DocumentModel, DocumentOpenRequest, DocumentPhase, DocumentRecord,
    DocumentRecoveryId, DocumentStorage, DocumentWorkspace, DocumentWriteOutcome, FileDialog,
    Loadable, NativeDocumentStorage, Preferences, PreferencesError, TextDocument, WindowId,
};
use openapp_signals::SignalRuntime;

fn pump(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        drain_main_thread_queue();
        SignalRuntime::flush();
        assert!(Instant::now() < deadline, "document operation timed out");
        std::thread::yield_now();
    }
}
fn wait<M: DocumentModel>(document: &Document<M>) {
    pump(|| document.state_signal().peek().phase == DocumentPhase::Idle);
}
fn settle(workspace: &DocumentWorkspace<TextDocument>) {
    pump(|| !workspace.pending_signal().peek());
}
/// A per-test application identity; its data directory is removed on drop.
struct App(String);
impl App {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(format!(
            "openapp.document-doors-{tag}.{}.{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }
    fn data_dir(&self) -> PathBuf {
        openapp_platform_services::app_data_dir(&self.0).unwrap()
    }
    fn recovery_dir(&self) -> PathBuf {
        self.data_dir().join("document-recovery")
    }
    fn recovery_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<_> = std::fs::read_dir(self.recovery_dir())
            .map(|entries| entries.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.sort();
        files
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.data_dir());
    }
}
fn type_into(document: &Document<TextDocument>, text: &str) {
    document
        .model()
        .model()
        .replace(BytePos(0)..BytePos(0), text)
        .unwrap();
}
fn text_of(document: &Document<TextDocument>) -> String {
    let (_, snapshot) = document.model().capture().unwrap();
    snapshot.to_string()
}

/// Keeps every payload in memory, keyed by file name: nothing reaches the
/// native file system.
#[derive(Default)]
struct Memory(Mutex<HashMap<String, Vec<u8>>>);
fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}
impl DocumentStorage for Memory {
    fn read(&self, path: &Path) -> Result<Vec<u8>, DocumentIoError> {
        self.0
            .lock()
            .unwrap()
            .get(&name(path))
            .cloned()
            .ok_or_else(|| DocumentIoError::new(DocumentIoErrorKind::Storage, "no such payload"))
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<DocumentWriteOutcome, DocumentIoError> {
        self.0.lock().unwrap().insert(name(path), bytes.to_vec());
        Ok(DocumentWriteOutcome::Durable)
    }
}
/// Writes every payload to the native file system with its bytes inverted,
/// as an encrypting storage would.
struct Inverted;
fn invert(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(|b| !b).collect()
}
impl DocumentStorage for Inverted {
    fn read(&self, path: &Path) -> Result<Vec<u8>, DocumentIoError> {
        NativeDocumentStorage.read(path).map(|bytes| invert(&bytes))
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<DocumentWriteOutcome, DocumentIoError> {
        NativeDocumentStorage.write(path, &invert(bytes))
    }
}

#[test]
fn a_storage_that_keeps_no_native_files_recovers_through_the_workspace() {
    openapp_test_worker::on_main(|| {
        install_spawner(tokio_spawner());
        let app = App::new("memory");
        let storage = Arc::new(Memory::default());
        let earlier: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), storage.clone(), Some(app.0.clone()));
        let draft = earlier.new_document().unwrap();
        type_into(&draft, "kept in memory");
        draft.write_recovery().unwrap();
        wait(&draft);
        assert_eq!(draft.state_signal().peek().error, None);
        assert!(app.recovery_files().is_empty(), "the storage wrote no file");
        let stored = storage.0.lock().unwrap().keys().next().cloned().unwrap();
        let id = DocumentRecoveryId::new(stored.trim_end_matches(".recovery")).unwrap();
        drop((draft, earlier));

        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), storage, Some(app.0.clone()));
        assert!(workspace.open_recovery(id));
        settle(&workspace);
        assert_eq!(workspace.error_signal().peek(), None);
        let recovered = workspace
            .documents()
            .pop()
            .expect("the draft was recovered");
        assert_eq!(text_of(&recovered), "kept in memory");
        assert!(recovered.is_dirty());
    });
}

#[test]
fn a_transforming_storage_lists_its_drafts_as_recoverable() {
    openapp_test_worker::on_main(|| {
        install_spawner(tokio_spawner());
        let app = App::new("inverted");
        let earlier: DocumentWorkspace<TextDocument> = DocumentWorkspace::new(
            DocumentCodec::utf8(),
            Arc::new(Inverted),
            Some(app.0.clone()),
        );
        let draft = earlier.new_document().unwrap();
        type_into(&draft, "inverted on disk");
        draft.write_recovery().unwrap();
        wait(&draft);
        assert_eq!(app.recovery_files().len(), 1);
        drop((draft, earlier));

        let workspace: DocumentWorkspace<TextDocument> = DocumentWorkspace::new(
            DocumentCodec::utf8(),
            Arc::new(Inverted),
            Some(app.0.clone()),
        );
        let records = workspace.records_signal();
        let mut listed = Vec::new();
        pump(|| match records.peek() {
            Loadable::Ready(list) => {
                listed = list;
                true
            }
            Loadable::Failed(error) => panic!("records failed: {error}"),
            _ => false,
        });
        assert!(
            matches!(listed.as_slice(), [DocumentRecord::Recoverable { .. }]),
            "the draft reads back through the storage that wrote it: {listed:?}"
        );
        assert!(workspace.open_record(&listed[0]));
        settle(&workspace);
        assert_eq!(workspace.error_signal().peek(), None);
        assert_eq!(text_of(&workspace.documents()[0]), "inverted on disk");
    });
}

/// Replace the application's preferences store with bytes that do not decode.
fn damage_preferences(app: &App) {
    Preferences::load(&app.0).unwrap().set_str("seed", "value");
    let store = std::fs::read_dir(app.data_dir())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_file())
        .expect("the preferences file");
    std::fs::write(store, b"not a preferences store").unwrap();
    assert!(matches!(
        Preferences::load(&app.0),
        Err(PreferencesError::Corrupt)
    ));
}

#[test]
fn a_damaged_recent_files_store_does_not_make_a_clean_document_ask_at_close() {
    openapp_test_worker::on_main(|| {
        install_spawner(tokio_spawner());
        let app = App::new("damaged");
        let files = tempfile::tempdir().unwrap();
        let file = files.path().join("notes.txt");
        std::fs::write(&file, "hello").unwrap();
        damage_preferences(&app);

        let workspace = DocumentWorkspace::native(app.0.clone(), DocumentCodec::utf8());
        assert!(workspace.open_path(file.clone()));
        settle(&workspace);
        assert_eq!(workspace.error_signal().peek(), None);
        let document = workspace.documents().pop().expect("the file opened");
        assert!(!document.is_dirty());
        assert_eq!(
            document.state_signal().peek().error,
            None,
            "the recent-files failure is not this document's error"
        );
        let close = workspace.close_coordinator();
        assert!(
            close.query(DocumentCloseTarget::Window(WindowId::MAIN)),
            "a clean document closes without a prompt"
        );

        // The same after a save: the file is written, the document is clean,
        // its recovery file is gone, and close does not ask.
        type_into(&document, "more ");
        document.write_recovery().unwrap();
        wait(&document);
        assert_eq!(app.recovery_files().len(), 1);
        document.save().unwrap();
        wait(&document);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "more hello");
        assert!(!document.is_dirty());
        assert_eq!(document.state_signal().peek().error, None);
        assert!(
            app.recovery_files().is_empty(),
            "a save cleans its recovery file whatever the recent list says"
        );
        assert!(close.query(DocumentCloseTarget::Application));

        // The damaged list is reported where the list is read.
        let records = workspace.records_signal();
        let mut failure = None;
        pump(|| match records.peek() {
            Loadable::Failed(error) => {
                failure = Some(error);
                true
            }
            Loadable::Ready(list) => panic!("a damaged store listed {list:?}"),
            _ => false,
        });
        assert_eq!(failure.unwrap().kind(), DocumentIoErrorKind::Preferences);
    });
}

#[test]
fn dropping_a_document_view_fires_the_coordinators_changed_event() {
    openapp_test_worker::on_main(|| {
        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), Arc::new(NativeDocumentStorage), None);
        let document = workspace.new_document().unwrap();
        let close = workspace.close_coordinator();
        let fired = std::rc::Rc::new(std::cell::Cell::new(0));
        let _listener = close.changed().subscribe({
            let fired = fired.clone();
            move |_| fired.set(fired.get() + 1)
        });
        let second = WindowId::from_raw(std::num::NonZeroU64::new(7).unwrap());
        let view = close.attach(second, &document);
        SignalRuntime::flush();
        assert_eq!(fired.get(), 1, "attaching a view is announced");
        drop(view);
        SignalRuntime::flush();
        assert_eq!(fired.get(), 2, "so is dropping one");
    });
}

#[test]
fn closing_a_document_removes_its_recovery_file_once_every_handle_is_gone() {
    openapp_test_worker::on_main(|| {
        install_spawner(tokio_spawner());
        let app = App::new("close");
        let workspace = DocumentWorkspace::native(app.0.clone(), DocumentCodec::utf8());
        let document = workspace.new_document().unwrap();
        type_into(&document, "unsaved");
        document.write_recovery().unwrap();
        wait(&document);
        assert_eq!(app.recovery_files().len(), 1);

        // The caller decided to discard; it closes and lets go at once.
        workspace.close(&document);
        assert!(workspace.documents().is_empty(), "closing releases");
        assert_eq!(
            document.write_recovery(),
            Err(DocumentError::Retired),
            "a closed document writes no further recovery"
        );
        drop(document);
        pump(|| app.recovery_files().is_empty());

        // The listing follows: the closed draft is not offered again.
        let records = workspace.records_signal();
        pump(|| matches!(records.peek(), Loadable::Ready(list) if list.is_empty()));
    });
}

/// Native storage whose writes wait until the test lets them through.
#[derive(Default)]
struct Held {
    entered: Mutex<bool>,
    open: Mutex<bool>,
    opened: std::sync::Condvar,
    written: std::sync::atomic::AtomicUsize,
}
impl DocumentStorage for Held {
    fn read(&self, path: &Path) -> Result<Vec<u8>, DocumentIoError> {
        NativeDocumentStorage.read(path)
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<DocumentWriteOutcome, DocumentIoError> {
        *self.entered.lock().unwrap() = true;
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
        drop(open);
        let outcome = NativeDocumentStorage.write(path, bytes);
        self.written
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        outcome
    }
}

#[test]
fn closing_during_a_recovery_write_removes_the_file_that_write_leaves() {
    openapp_test_worker::on_main(|| {
        install_spawner(tokio_spawner());
        let app = App::new("close-in-flight");
        let storage = Arc::new(Held::default());
        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), storage.clone(), Some(app.0.clone()));
        let document = workspace.new_document().unwrap();
        type_into(&document, "unsaved");
        document.write_recovery().unwrap();
        pump(|| *storage.entered.lock().unwrap());

        // The write is on its worker; the document is closed and dropped under it.
        workspace.close(&document);
        drop(document);
        *storage.open.lock().unwrap() = true;
        storage.opened.notify_all();
        pump(|| {
            storage.written.load(std::sync::atomic::Ordering::SeqCst) == 1
                && app.recovery_files().is_empty()
        });
        // The deletion ran after the write, not before it.
        for _ in 0..50 {
            drain_main_thread_queue();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.recovery_files().is_empty());
    });
}

#[test]
fn a_document_moves_to_the_window_that_shows_it() {
    openapp_test_worker::on_main(|| {
        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), Arc::new(NativeDocumentStorage), None);
        let document = workspace.new_document().unwrap();
        let close = workspace.close_coordinator();
        let second = WindowId::from_raw(std::num::NonZeroU64::new(7).unwrap());

        // A new untitled document nobody edited is clean and closes unasked.
        assert!(!document.is_dirty());
        assert!(close.query(DocumentCloseTarget::Window(WindowId::MAIN)));

        type_into(&document, "unsaved");
        assert!(close.query(DocumentCloseTarget::Window(second)));
        assert!(!close.query(DocumentCloseTarget::Window(WindowId::MAIN)));
        close.cancel();

        assert!(workspace.move_to_window(&document, second));
        assert!(
            close.query(DocumentCloseTarget::Window(WindowId::MAIN)),
            "the former window no longer asks about it"
        );
        assert!(
            !close.query(DocumentCloseTarget::Window(second)),
            "the window that shows it does"
        );
        close.cancel();

        let other: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), Arc::new(NativeDocumentStorage), None);
        let foreign = other.new_document().unwrap();
        assert!(!workspace.move_to_window(&foreign, second));
    });
}

#[test]
fn a_group_of_files_opens_as_one_request() {
    openapp_test_worker::on_main(|| {
        install_spawner(tokio_spawner());
        let files = tempfile::tempdir().unwrap();
        let (first, missing, last) = (
            files.path().join("first.txt"),
            files.path().join("missing.txt"),
            files.path().join("last.txt"),
        );
        std::fs::write(&first, "one").unwrap();
        std::fs::write(&last, "three").unwrap();
        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), Arc::new(NativeDocumentStorage), None);

        assert!(workspace.open_paths([&first, &missing, &last]));
        assert!(
            !workspace.request_open(DocumentOpenRequest::Path(first.clone())),
            "one request at a time: the group is the request"
        );
        settle(&workspace);
        let opened: Vec<_> = workspace.documents().iter().map(text_of).collect();
        assert_eq!(
            opened,
            ["one", "three"],
            "the file after the failure still opened"
        );
        assert!(
            matches!(
                workspace.error_signal().peek(),
                Some(DocumentError::Failed(_))
            ),
            "the request reports the file that failed"
        );
    });
}

#[test]
fn the_recent_files_capacity_is_the_workspaces() {
    openapp_test_worker::on_main(|| {
        install_spawner(tokio_spawner());
        let app = App::new("capacity");
        let files = tempfile::tempdir().unwrap();
        let workspace =
            DocumentWorkspace::native(app.0.clone(), DocumentCodec::utf8()).with_recent_capacity(2);
        let mut paths = Vec::new();
        for name in ["a.txt", "b.txt", "c.txt"] {
            let path = files.path().join(name);
            std::fs::write(&path, name).unwrap();
            assert!(workspace.open_path(path.clone()));
            settle(&workspace);
            paths.push(path.canonicalize().unwrap());
        }
        assert_eq!(workspace.error_signal().peek(), None);
        let expected = vec![
            DocumentRecord::Recent(paths[2].clone()),
            DocumentRecord::Recent(paths[1].clone()),
        ];
        let records = workspace.records_signal();
        workspace.refresh_records();
        pump(|| matches!(records.peek(), Loadable::Ready(list) if list == expected));
        assert_eq!(
            openapp::RecentDocuments::new(app.0.clone(), 100)
                .list()
                .unwrap()
                .len(),
            2,
            "the store keeps the workspace's capacity, not the default"
        );
    });
}

#[test]
fn the_pickers_are_the_applications_to_configure() {
    openapp_test_worker::on_main(|| {
        // The native pickers cannot be driven here; the doors exist and take
        // a configured dialog for the workspace's open and each document's
        // Save As.
        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), Arc::new(NativeDocumentStorage), None)
                .with_open_dialog(FileDialog::new().add_filter("Text", &["txt"]))
                .with_save_dialog(FileDialog::new().default_name("Untitled.txt"));
        let document = workspace.new_document().unwrap();
        document.set_save_dialog(FileDialog::new().title("Save a copy"));
    });
}

#[test]
fn the_document_strings_follow_the_active_language() {
    use openapp::{column, Locale, WidgetApp, BUNDLED_WIDGET_CATALOGS};
    openapp_test_worker::on_main(|| {
        let app =
            WidgetApp::new(|| WidgetApp::root(column())).translations(&[BUNDLED_WIDGET_CATALOGS]);
        let language = app.locale_service();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 200.0,
            height: 100.0,
        })
        .unpainted()
        .install(app);
        let english: Locale = "en-US".parse().unwrap();
        let german: Locale = "de".parse().unwrap();
        h.env().set_system_locales(vec![english.clone()]);
        let settle = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let _ = h.now();
            for _ in 0..3 {
                let _ = h.tick();
            }
        };
        settle(&mut h);

        let workspace: DocumentWorkspace<TextDocument> =
            DocumentWorkspace::new(DocumentCodec::utf8(), Arc::new(NativeDocumentStorage), None);
        let document = workspace.new_document().unwrap();
        let scope = openapp_signals::SignalScope::new();
        let actions = scope.run(|| document.actions("doors-test"));
        let title = |handle: &openapp::ActionHandle| {
            handle
                .definition()
                .expect("the action is registered")
                .title
                .peek()
        };
        let labels = DocumentCloseLabels::default();
        assert_eq!(
            (title(&actions.save), title(&actions.save_as)),
            ("Save".to_owned(), "Save As…".to_owned())
        );
        assert_eq!(
            (labels.title.as_str(), labels.untitled.as_str()),
            ("Save changes before closing?", "Untitled")
        );

        language.set_locale(german);
        settle(&mut h);
        let labels = DocumentCloseLabels::default();
        assert_eq!(
            (title(&actions.save), title(&actions.save_as)),
            ("Sichern".to_owned(), "Sichern unter …".to_owned())
        );
        assert_eq!(
            (
                labels.save.as_str(),
                labels.discard.as_str(),
                labels.cancel.as_str(),
                labels.untitled.as_str()
            ),
            (
                "Änderungen sichern",
                "Änderungen verwerfen",
                "Weiter bearbeiten",
                "Ohne Titel"
            )
        );
        language.set_locale(english);
        settle(&mut h);
    });
}
