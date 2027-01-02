//! Saving a document while its recovery snapshots are written in the background:
//! a snapshot does not hide that the last save failed, and a save the user asks
//! for during a snapshot happens after it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openapp::{
    drain_main_thread_queue, install_spawner, tokio_spawner, BytePos, Document, DocumentCodec,
    DocumentError, DocumentIoError, DocumentIoErrorKind, DocumentPhase, DocumentRecords,
    DocumentRecoveryId, DocumentRecoveryStore, DocumentStorage, DocumentWriteOutcome,
    NativeDocumentStorage, TextDocument, WindowConfig, WindowId,
};
use openapp_platform::App;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{Runtime, WidgetApp};

fn pump(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        drain_main_thread_queue();
        SignalRuntime::flush();
        assert!(Instant::now() < deadline, "document operation timed out");
        std::thread::yield_now();
    }
}

/// The native storage with a full disk for documents, or a slow one for
/// recovery snapshots.
#[derive(Default)]
struct Disk {
    full: AtomicBool,
    hold_recovery: AtomicBool,
}
impl DocumentStorage for Disk {
    fn read(&self, path: &Path) -> Result<Vec<u8>, DocumentIoError> {
        NativeDocumentStorage.read(path)
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<DocumentWriteOutcome, DocumentIoError> {
        let recovery = path.extension().is_some_and(|e| e == "recovery");
        if !recovery && self.full.load(Ordering::SeqCst) {
            return Err(DocumentIoError::new(DocumentIoErrorKind::Io, "disk full"));
        }
        while recovery && self.hold_recovery.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        NativeDocumentStorage.write(path, bytes)
    }
}

/// An edited document whose recovery files go to its own folder.
fn edited(folder: &Path, disk: &Arc<Disk>) -> (Document<TextDocument>, PathBuf) {
    install_spawner(tokio_spawner());
    let recovery = DocumentRecoveryStore::at(folder.join("recovery")).unwrap();
    let id = DocumentRecoveryId::new("draft").unwrap();
    let snapshot = recovery.path(&id);
    let document = Document::new(
        TextDocument::empty(),
        Some(folder.join("letter.txt")),
        DocumentCodec::utf8(),
        disk.clone(),
        Some(DocumentRecords::new(
            format!("openapp.save-beside-recovery.{}", std::process::id()),
            recovery,
            id,
        )),
    );
    document
        .model()
        .model()
        .replace(BytePos(0)..BytePos(0), "Dear all")
        .unwrap();
    (document, snapshot)
}
fn idle(document: &Document<TextDocument>) -> bool {
    document.state_signal().peek().phase == DocumentPhase::Idle
}

#[test]
fn a_background_snapshot_keeps_the_failed_save_reported() {
    openapp_test_worker::on_main(|| {
        let folder = tempfile::tempdir().unwrap();
        let disk = Arc::new(Disk::default());
        let (document, snapshot) = edited(folder.path(), &disk);
        disk.full.store(true, Ordering::SeqCst);
        document.save().unwrap();
        pump(|| idle(&document));
        let failed = Some(DocumentError::Failed("disk full".into()));
        assert_eq!(document.state_signal().peek().error, failed);

        let runtime = Runtime::new(WindowId::MAIN);
        let period = Duration::from_secs(10);
        let _timer = runtime.scope_run(|| document.auto_recovery(period));
        let _ = runtime.advance_intervals_at(Instant::now() + period * 2);
        assert_eq!(
            document.state_signal().peek().phase,
            DocumentPhase::Recovering
        );
        pump(|| idle(&document));
        assert!(snapshot.exists(), "the snapshot was written");
        assert_eq!(
            document.state_signal().peek().error,
            failed,
            "the user still sees that the file was not saved"
        );

        // Acting on it clears it.
        disk.full.store(false, Ordering::SeqCst);
        document.save().unwrap();
        pump(|| idle(&document));
        assert_eq!(document.state_signal().peek().error, None);
        assert!(!document.is_dirty());
    });
}

#[test]
fn a_save_asked_for_during_a_snapshot_happens_after_it() {
    openapp_test_worker::on_main(|| {
        let folder = tempfile::tempdir().unwrap();
        let disk = Arc::new(Disk::default());
        let (document, _) = edited(folder.path(), &disk);
        let scope = SignalScope::new();
        let actions = scope.run(|| document.actions("test.document"));
        SignalRuntime::flush();
        disk.hold_recovery.store(true, Ordering::SeqCst);
        document.write_recovery().unwrap();
        SignalRuntime::flush();
        // The Save command stays available, so the menu item and Ctrl+S work.
        assert!(actions.save.invoke_in(WindowId::MAIN));
        SignalRuntime::flush();
        disk.hold_recovery.store(false, Ordering::SeqCst);
        pump(|| idle(&document) && !document.is_dirty());
        assert_eq!(
            std::fs::read_to_string(folder.path().join("letter.txt")).unwrap(),
            "Dear all"
        );
        assert_eq!(document.state_signal().peek().error, None);

        // A snapshot nobody saved during is only a snapshot.
        document
            .model()
            .model()
            .replace(BytePos(0)..BytePos(0), "PS ")
            .unwrap();
        document.write_recovery().unwrap();
        pump(|| idle(&document));
        assert!(document.is_dirty());
    });
}

/// The snapshots belong to the document, not to the window whose New or Open
/// command made it: they go on when that window closes or is minimized.
#[test]
fn snapshots_go_on_when_the_window_that_opened_the_document_is_gone() {
    openapp_test_worker::on_main(|| {
        let folder = tempfile::tempdir().unwrap();
        let (document, snapshot) = edited(folder.path(), &Arc::new(Disk::default()));
        let mut app = WidgetApp::new(|| WidgetApp::root(openapp::text("Editor")));
        let editor = App::create_window(&mut app, WindowConfig::default());
        let period = Duration::from_secs(10);
        let _timer = app
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .scope_run(|| document.auto_recovery(period));
        let start = Instant::now();
        let snapshot_after = |app: &mut WidgetApp, periods: u32| {
            let _ = app
                .runtime_mut(editor)
                .unwrap()
                .advance_intervals_at(start + period * periods);
            pump(|| idle(&document));
            snapshot.exists()
        };
        assert!(
            !snapshot_after(&mut app, 2),
            "the first window runs the timer"
        );
        App::on_window_minimized(&mut app, WindowId::MAIN, true);
        assert!(
            snapshot_after(&mut app, 4),
            "the window the user sees goes on with the snapshots"
        );
        App::on_window_minimized(&mut app, WindowId::MAIN, false);
        App::on_window_minimized(&mut app, editor, true);
        App::on_window_minimized(&mut app, editor, false);
        std::fs::remove_file(&snapshot).unwrap();
        assert!(
            !snapshot_after(&mut app, 6),
            "the first window took it back"
        );
        assert!(App::on_window_close(&mut app, WindowId::MAIN));
        assert!(
            snapshot_after(&mut app, 8),
            "a document whose first window closed still gets its snapshots"
        );
    });
}
