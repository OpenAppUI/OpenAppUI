//! Transferable document IO. Destination admission outlives cancellation of a UI future.
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

/// Why a document storage, write-lease, recovery-record or recent-list
/// operation failed: a matchable [`DocumentIoErrorKind`] plus the cause as
/// text for the app to show or log. Returned by [`DocumentStorage`],
/// [`DocumentWriteLease`], [`crate::DocumentRecoveryStore`] and
/// [`crate::RecentDocuments`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentIoError {
    kind: DocumentIoErrorKind,
    message: String,
}
/// What kind of failure a [`DocumentIoError`] reports. Match it to decide
/// what to do; show the error's message to say why.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocumentIoErrorKind {
    /// The filesystem or operating system refused a read, write or listing.
    Io,
    /// A recovery or recent-files record could not be decoded: truncated,
    /// an unknown version, trailing data or a foreign path encoding.
    Malformed,
    /// A record, payload or catalog exceeds its size bound.
    TooLarge,
    /// A recovery identity is empty, too long or has characters outside
    /// ASCII letters, digits, `-` and `_`.
    InvalidIdentity,
    /// The destination cannot be written: a symlink, or a path without a file name.
    DestinationRefused,
    /// Another in-process document write owns the destination.
    DestinationBusy,
    /// The application's preferences store (recent files) is corrupt or unavailable.
    Preferences,
    /// An application's own [`DocumentStorage`] reported a failure.
    Storage,
}
impl DocumentIoError {
    /// An error of `kind` carrying `message`. An application's own
    /// [`DocumentStorage`] reports through [`DocumentIoErrorKind::Storage`]
    /// (or [`DocumentIoErrorKind::Io`] for a plain filesystem failure).
    pub fn new(kind: DocumentIoErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    /// What kind of failure this is.
    pub fn kind(&self) -> DocumentIoErrorKind {
        self.kind
    }
    /// The cause, as text.
    pub fn message(&self) -> &str {
        &self.message
    }
}
impl std::fmt::Display for DocumentIoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for DocumentIoError {}
/// A filesystem failure: its displayed text under [`DocumentIoErrorKind::Io`].
pub(crate) fn io(error: impl std::fmt::Display) -> DocumentIoError {
    DocumentIoError::new(DocumentIoErrorKind::Io, error.to_string())
}
/// A record that could not be decoded.
pub(crate) fn malformed(message: impl Into<String>) -> DocumentIoError {
    DocumentIoError::new(DocumentIoErrorKind::Malformed, message)
}
/// A size bound was exceeded.
pub(crate) fn too_large(message: impl Into<String>) -> DocumentIoError {
    DocumentIoError::new(DocumentIoErrorKind::TooLarge, message)
}
/// Result after an atomic document replacement.
/// Returned by [`DocumentStorage::write`]; the variant says whether durability is certain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentWriteOutcome {
    /// File data and supported directory metadata have been synchronized.
    Durable,
    /// Replacement succeeded, but subsequent directory synchronization failed.
    CommittedNotSynced(String),
}
/// Injectable worker-safe IO capability. Implementations must atomically replace
/// complete payloads; errors mean no successful replacement was acknowledged.
///
/// User-implementable: required `read`, `write`.
pub trait DocumentStorage: Send + Sync + 'static {
    /// Read persistent bytes. Decoding remains the application's codec contract.
    fn read(&self, path: &Path) -> Result<Vec<u8>, DocumentIoError>;
    /// Replace a file. The caller holds a DocumentWriteLease until this returns.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<DocumentWriteOutcome, DocumentIoError>;
}
/// Native implementation over the same atomic replacement owner as preferences.
/// The default [`DocumentStorage`]: complete sibling temporary file, then replacement.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDocumentStorage;
impl DocumentStorage for NativeDocumentStorage {
    fn read(&self, path: &Path) -> Result<Vec<u8>, DocumentIoError> {
        std::fs::read(path).map_err(io)
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<DocumentWriteOutcome, DocumentIoError> {
        crate::atomic_file::replace_document(path, bytes).map_err(io)
    }
}
fn writes() -> &'static Mutex<HashSet<PathBuf>> {
    static WRITES: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    WRITES.get_or_init(Mutex::default)
}
/// Physical destination reservation. Move this into the worker, never retain it
/// only in a cancellable UI future. Coordinates all managed writers in-process;
/// this does not claim cross-process or hard-link alias exclusion.
pub struct DocumentWriteLease {
    path: PathBuf,
}
impl DocumentWriteLease {
    /// Resolve the parent, reject symlink destinations, and reserve the pathname.
    pub fn acquire(path: &Path) -> Result<Self, DocumentIoError> {
        if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(DocumentIoError::new(
                DocumentIoErrorKind::DestinationRefused,
                "refusing to replace a symlink document destination",
            ));
        }
        let name = path.file_name().ok_or_else(|| {
            DocumentIoError::new(
                DocumentIoErrorKind::DestinationRefused,
                "document destination has no filename",
            )
        })?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = parent.canonicalize().map_err(io)?.join(name);
        // Recover from poisoning like the RECENTS lock: the set stays consistent
        // (each insert/remove is one call), so a panicking holder loses nothing.
        if !writes()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(path.clone())
        {
            return Err(DocumentIoError::new(
                DocumentIoErrorKind::DestinationBusy,
                "another document write owns this destination",
            ));
        }
        Ok(Self { path })
    }
    /// Normalized path used by the physical writer.
    pub fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for DocumentWriteLease {
    fn drop(&mut self) {
        writes()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.path);
    }
}
