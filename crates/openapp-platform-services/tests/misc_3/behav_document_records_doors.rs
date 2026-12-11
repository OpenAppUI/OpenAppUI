//! The per-record ways out of a damaged store: one preference key is removed
//! without resetting the others, an undecodable recent-files record is
//! cleared in place, and a recovery file no identity names is deleted by its
//! path, from this store only.

#![cfg(any(target_os = "macos", windows, target_os = "linux"))]

use openapp_platform_services::{
    app_data_dir, DocumentIoErrorKind, DocumentRecovery, DocumentRecoveryId, DocumentRecoveryStore,
    NativeDocumentStorage, Preferences, RecentDocuments,
};

/// A per-test application identity; its data directory is removed on drop.
struct App(String);
impl App {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(format!(
            "openapp.records-doors-{tag}.{}.{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if let Ok(dir) = app_data_dir(&self.0) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[test]
fn one_preference_key_is_removed_and_the_others_stay() {
    let app = App::new("remove");
    let mut prefs = Preferences::load(&app.0).unwrap();
    prefs.try_set_bytes("layout", b"damaged").unwrap();
    prefs.try_set_bytes("theme", b"dark").unwrap();

    prefs.try_remove("layout").unwrap();
    assert_eq!(prefs.get_bytes("layout"), None);
    let reloaded = Preferences::load(&app.0).unwrap();
    assert_eq!(
        reloaded.get_bytes("layout"),
        None,
        "the removal reached disk"
    );
    assert_eq!(reloaded.get_bytes("theme"), Some(b"dark".to_vec()));

    prefs.try_remove("never-stored").unwrap();
}

#[test]
fn an_undecodable_recent_files_record_is_cleared_in_place() {
    let app = App::new("clear");
    let mut prefs = Preferences::load(&app.0).unwrap();
    prefs.try_set_bytes("theme", b"dark").unwrap();
    prefs
        .try_set_bytes("documents.recent", b"another build's record")
        .unwrap();
    let recent = RecentDocuments::new(app.0.clone(), 20);
    assert_eq!(
        recent.list().unwrap_err().kind(),
        DocumentIoErrorKind::Malformed
    );
    assert_eq!(
        recent
            .record(std::path::Path::new("/tmp/a.txt"))
            .unwrap_err()
            .kind(),
        DocumentIoErrorKind::Malformed,
        "recording cannot repair the record"
    );

    recent.clear().unwrap();
    assert_eq!(recent.list().unwrap(), Vec::<std::path::PathBuf>::new());
    recent.record(std::path::Path::new("/tmp/a.txt")).unwrap();
    assert_eq!(recent.list().unwrap().len(), 1);
    assert_eq!(
        Preferences::load(&app.0).unwrap().get_bytes("theme"),
        Some(b"dark".to_vec()),
        "no other preference changed"
    );
}

#[test]
fn a_recovery_file_no_identity_names_is_discarded_by_its_path() {
    let root = tempfile::tempdir().unwrap();
    let store = DocumentRecoveryStore::at(root.path().join("recovery")).unwrap();
    let unnamed = root
        .path()
        .join("recovery")
        .join("not an identity.recovery");
    std::fs::write(&unnamed, b"garbage").unwrap();
    let listed = store.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, None);
    assert!(listed[0].record.is_err());

    // Only a recovery file of this store.
    let outside = root.path().join("notes.recovery");
    std::fs::write(&outside, b"elsewhere").unwrap();
    let other_kind = root.path().join("recovery").join("notes.txt");
    std::fs::write(&other_kind, b"not a recovery file").unwrap();
    for refused in [&outside, &other_kind] {
        assert_eq!(
            store.discard_file(refused).unwrap_err().kind(),
            DocumentIoErrorKind::DestinationRefused
        );
        assert!(refused.exists(), "a refused path is left alone");
    }

    store.discard_file(&listed[0].path).unwrap();
    assert!(!unnamed.exists());
    assert!(store.list().unwrap().is_empty());
    store
        .discard_file(&unnamed)
        .expect("a missing file is already discarded");
}

#[test]
fn an_envelope_reads_back_by_identity_through_its_storage() {
    let root = tempfile::tempdir().unwrap();
    let store = DocumentRecoveryStore::at(root.path().to_path_buf()).unwrap();
    let id = DocumentRecoveryId::new("draft-1").unwrap();
    let envelope = DocumentRecovery::new("test/v1", None, b"payload".to_vec());
    std::fs::write(store.path(&id), envelope.to_bytes().unwrap()).unwrap();

    let read = store.read(&id, &NativeDocumentStorage).unwrap();
    assert_eq!(read.payload, b"payload");
    let missing = DocumentRecoveryId::new("draft-2").unwrap();
    assert!(store.read(&missing, &NativeDocumentStorage).is_err());
}
