//! Versioned recovery envelopes and bounded recent locations. No live model is stored here.
use crate::document_storage::{io, malformed, too_large, DocumentIoError, DocumentIoErrorKind};
use std::path::{Path, PathBuf};
static RECENTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
const LIMIT: usize = 64 * 1024 * 1024;
fn put(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&(value.len() as u64).to_le_bytes());
    out.extend_from_slice(value);
}
fn take<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], DocumentIoError> {
    let len = bytes
        .get(..8)
        .ok_or_else(|| malformed("truncated document record"))?;
    let len = usize::try_from(u64::from_le_bytes(len.try_into().unwrap()))
        .map_err(|_| too_large("record too large"))?;
    *bytes = &bytes[8..];
    if len > LIMIT {
        return Err(too_large("record too large"));
    }
    let value = bytes
        .get(..len)
        .ok_or_else(|| malformed("truncated document record"))?;
    *bytes = &bytes[len..];
    Ok(value)
}
fn path_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let mut out = vec![1];
        out.extend_from_slice(path.as_os_str().as_bytes());
        out
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let mut out = vec![2];
        for c in path.as_os_str().encode_wide() {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out
    }
    #[cfg(not(any(unix, windows)))]
    {
        let mut out = vec![3];
        out.extend_from_slice(path.to_string_lossy().as_bytes());
        out
    }
}
fn path_from(bytes: &[u8]) -> Result<PathBuf, DocumentIoError> {
    let (&tag, bytes) = bytes
        .split_first()
        .ok_or_else(|| malformed("missing path encoding"))?;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        if tag != 1 {
            return Err(malformed("foreign path encoding"));
        }
        Ok(std::ffi::OsString::from_vec(bytes.to_vec()).into())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        if tag != 2 || bytes.len() % 2 != 0 {
            return Err(malformed("foreign path encoding"));
        }
        let chars: Vec<_> = bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        Ok(std::ffi::OsString::from_wide(&chars).into())
    }
    #[cfg(not(any(unix, windows)))]
    {
        if tag != 3 {
            return Err(malformed("foreign path encoding"));
        }
        Ok(std::str::from_utf8(bytes)
            .map_err(|e| malformed(e.to_string()))?
            .into())
    }
}
/// Exact recovery content. Codec identity includes its recovery format version.
/// One versioned envelope per recovery identity, stored by [`DocumentRecoveryStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocumentRecovery {
    /// Application codec and version, e.g. `my-document/v2`.
    pub codec: String,
    /// Original file, if any. Recovery never writes this path automatically.
    pub location: Option<PathBuf>,
    /// Immutable encoded persistent content.
    pub payload: Vec<u8>,
}
impl DocumentRecovery {
    /// A recovery envelope for `payload`, encoded by the codec named `codec`,
    /// for the document at `location` (`None` for a never-saved document).
    pub fn new(codec: impl Into<String>, location: Option<PathBuf>, payload: Vec<u8>) -> Self {
        Self {
            codec: codec.into(),
            location,
            payload,
        }
    }
    /// Encode one atomic envelope. Bounds apply before allocation/writing.
    pub fn to_bytes(&self) -> Result<Vec<u8>, DocumentIoError> {
        let path = self.location.as_deref().map(path_bytes).unwrap_or_default();
        if self
            .payload
            .len()
            .saturating_add(path.len())
            .saturating_add(self.codec.len())
            > LIMIT - 32
        {
            return Err(too_large("recovery exceeds 64 MiB limit"));
        }
        let mut out = b"OADR\x01".to_vec();
        put(&mut out, self.codec.as_bytes());
        put(&mut out, &path);
        put(&mut out, &self.payload);
        Ok(out)
    }
    /// Decode without accepting unknown versions, trailing data or truncated fields.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DocumentIoError> {
        if bytes.len() > LIMIT {
            return Err(too_large("oversized recovery record"));
        }
        if !bytes.starts_with(b"OADR\x01") {
            return Err(malformed("unsupported recovery record"));
        }
        let mut bytes = &bytes[5..];
        let codec =
            String::from_utf8(take(&mut bytes)?.to_vec()).map_err(|e| malformed(e.to_string()))?;
        let path = take(&mut bytes)?;
        let location = if path.is_empty() {
            None
        } else {
            Some(path_from(path)?)
        };
        let payload = take(&mut bytes)?.to_vec();
        if !bytes.is_empty() {
            return Err(malformed("trailing recovery data"));
        }
        Ok(Self {
            codec,
            location,
            payload,
        })
    }
}
/// Application-scoped location of recovery envelopes. Records are preserved until
/// explicitly discarded; incompatible/corrupt entries are returned as errors.
#[derive(Clone, Debug)]
pub struct DocumentRecoveryStore {
    root: PathBuf,
}
impl DocumentRecoveryStore {
    /// Use the existing application data directory.
    pub fn for_app(app_id: &str) -> Result<Self, DocumentIoError> {
        Self::at(
            crate::app_data_dir(app_id)
                .map_err(io)?
                .join("document-recovery"),
        )
    }
    /// Explicit root for portable applications and deterministic tests.
    pub fn at(root: PathBuf) -> Result<Self, DocumentIoError> {
        std::fs::create_dir_all(&root).map_err(io)?;
        Ok(Self { root })
    }
    /// The file holding the recovery envelope of `id`.
    pub fn path(&self, id: &DocumentRecoveryId) -> PathBuf {
        self.root.join(format!("{}.recovery", id.as_str()))
    }
    /// Read and decode the envelope of `id` through `storage`: pass the
    /// storage the document wrote it with, so an envelope a custom
    /// [`DocumentStorage`](crate::DocumentStorage) transformed or keeps
    /// elsewhere reads back the same way.
    ///
    /// # Errors
    /// The storage's own read failure, [`DocumentIoErrorKind::TooLarge`] for
    /// an envelope over 64 MiB, [`DocumentIoErrorKind::Malformed`] for one
    /// that does not decode.
    pub fn read(
        &self,
        id: &DocumentRecoveryId,
        storage: &dyn crate::DocumentStorage,
    ) -> Result<DocumentRecovery, DocumentIoError> {
        read_envelope(&self.path(id), storage)
    }
    /// [`Self::list_with`] through [`NativeDocumentStorage`](crate::NativeDocumentStorage):
    /// the listing for documents that write with the native storage.
    pub fn list(&self) -> Result<Vec<DocumentRecoveryEntry>, DocumentIoError> {
        self.list_with(&crate::NativeDocumentStorage)
    }
    /// Enumerate at most 256 records, reading each through `storage` (the
    /// storage the documents wrote them with). A corrupt record is preserved
    /// and reported through its entry's `record`; a file the store did not
    /// name (its name is no recovery identity) is reported with `id: None`.
    ///
    /// The files are found by listing the store's directory on the native
    /// file system: an envelope a storage keeps somewhere else is not listed,
    /// though [`Self::read`] reaches it by identity.
    pub fn list_with(
        &self,
        storage: &dyn crate::DocumentStorage,
    ) -> Result<Vec<DocumentRecoveryEntry>, DocumentIoError> {
        let mut paths = std::fs::read_dir(&self.root)
            .map_err(io)?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(io)?;
        paths.retain(|p| is_recovery_file(p));
        paths.sort();
        if paths.len() > 256 {
            return Err(too_large(
                "recovery catalog exceeds 256 entries; explicit cleanup required",
            ));
        }
        Ok(paths
            .into_iter()
            .map(|path| {
                let id = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(|stem| DocumentRecoveryId::new(stem).ok());
                let record = read_envelope(&path, storage);
                DocumentRecoveryEntry { id, path, record }
            })
            .collect())
    }
    /// Explicit deletion. Reserve the same path so cleanup cannot race a writer.
    pub fn discard(&self, id: &DocumentRecoveryId) -> Result<(), DocumentIoError> {
        remove(&self.path(id))
    }
    /// Delete a listed file by its path: the door for an entry
    /// [`Self::list`] reports with `id: None` (its name is no recovery
    /// identity, so [`Self::discard`] cannot name it) or whose envelope does
    /// not decode. A missing file is already discarded.
    ///
    /// # Errors
    /// [`DocumentIoErrorKind::DestinationRefused`] unless `path` is a
    /// `.recovery` file directly inside this store's directory, as
    /// [`DocumentRecoveryEntry::path`] is; the file system's own refusal
    /// otherwise.
    pub fn discard_file(&self, path: &Path) -> Result<(), DocumentIoError> {
        if path.parent() != Some(self.root.as_path()) || !is_recovery_file(path) {
            return Err(DocumentIoError::new(
                DocumentIoErrorKind::DestinationRefused,
                "not a recovery file of this store",
            ));
        }
        remove(path)
    }
}
/// Whether `path` has the name [`DocumentRecoveryStore::path`] gives.
pub(crate) fn is_recovery_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "recovery")
}
/// A native file is bounded before it is read; the decoder bounds the bytes
/// of any other storage.
fn read_envelope(
    path: &Path,
    storage: &dyn crate::DocumentStorage,
) -> Result<DocumentRecovery, DocumentIoError> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > LIMIT as u64) {
        return Err(too_large("oversized recovery record"));
    }
    DocumentRecovery::from_bytes(&storage.read(path)?)
}
fn remove(path: &Path) -> Result<(), DocumentIoError> {
    let lease = crate::DocumentWriteLease::acquire(path)?;
    match std::fs::remove_file(lease.path()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io(e)),
    }
}
/// One file of a [`DocumentRecoveryStore`] listing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocumentRecoveryEntry {
    /// The recovery identity the file is stored under; `None` for a file
    /// whose name is no recovery identity (the store never writes one).
    pub id: Option<DocumentRecoveryId>,
    /// The file itself.
    pub path: PathBuf,
    /// Its decoded envelope, or why it could not be read.
    pub record: Result<DocumentRecovery, DocumentIoError>,
}
/// A stable opaque recovery identity: 1–128 ASCII letters, digits, `-` or
/// `_`. Never derived from an untrusted filename or path; a
/// [`DocumentRecoveryStore`] files each envelope under its identity.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocumentRecoveryId(String);
impl DocumentRecoveryId {
    /// Admit `id` as a recovery identity.
    ///
    /// # Errors
    /// [`DocumentIoErrorKind::InvalidIdentity`] for an empty or over-long
    /// identity, or one with characters outside letters, digits, `-` and `_`.
    pub fn new(id: impl Into<String>) -> Result<Self, DocumentIoError> {
        let id = id.into();
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            return Err(DocumentIoError::new(
                DocumentIoErrorKind::InvalidIdentity,
                "invalid recovery identity",
            ));
        }
        Ok(Self(id))
    }
    /// The identity's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Display for DocumentRecoveryId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
/// Preferences-backed recent files. Missing files remain visible and removable;
/// listing never performs filesystem metadata scans.
///
/// Every operation loads the application's preferences store. A corrupt or
/// unreadable store is an error ([`crate::PreferencesError::Corrupt`] /
/// `Unavailable`), not an empty history: `list`, `record` and `remove` keep
/// failing until the application calls [`crate::Preferences::reset`], so a
/// damaged store is never silently overwritten with a one-entry list.
///
/// A store that loads but whose recent-files record does not decode (another
/// build's format, a truncated value) fails the same three operations with
/// [`DocumentIoErrorKind::Malformed`] / `TooLarge`; [`Self::clear`] replaces
/// that one record and leaves every other preference alone.
pub struct RecentDocuments {
    app_id: String,
    capacity: usize,
}
impl RecentDocuments {
    /// Bound history to at most 100 locations.
    pub fn new(app_id: impl Into<String>, capacity: usize) -> Self {
        Self {
            app_id: app_id.into(),
            capacity: capacity.min(100),
        }
    }
    /// Read current preferences, preserving unknown versions rather than replacing them.
    pub fn list(&self) -> Result<Vec<PathBuf>, DocumentIoError> {
        let prefs = crate::Preferences::load(&self.app_id).map_err(preferences)?;
        let Some(data) = prefs.get_bytes("documents.recent") else {
            return Ok(Vec::new());
        };
        if !data.starts_with(b"OARE\x01") || data.len() > LIMIT {
            return Err(malformed("unsupported recent-file record"));
        }
        let mut bytes = &data[5..];
        let mut paths = Vec::new();
        while !bytes.is_empty() {
            if paths.len() >= 100 {
                return Err(too_large("oversized recent-file list"));
            }
            paths.push(path_from(take(&mut bytes)?)?);
        }
        Ok(paths)
    }
    fn store(&self, paths: &[PathBuf]) -> Result<(), DocumentIoError> {
        let mut bytes = b"OARE\x01".to_vec();
        for p in paths.iter().take(self.capacity) {
            put(&mut bytes, &path_bytes(p));
        }
        let mut prefs = crate::Preferences::load(&self.app_id).map_err(preferences)?;
        prefs
            .try_set_bytes("documents.recent", &bytes)
            .map_err(preferences)
    }
    /// Record only an actual successful open/save; normalize existing paths where possible.
    pub fn record(&self, path: &Path) -> Result<(), DocumentIoError> {
        let _lock = RECENTS.lock().unwrap_or_else(|e| e.into_inner());
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let mut paths = self.list()?;
        paths.retain(|p| p != &path);
        paths.insert(0, path);
        self.store(&paths)
    }
    /// Forget every recent location, replacing the stored record whether or
    /// not it decodes. No file is opened or deleted, and no other preference
    /// of the application changes.
    pub fn clear(&self) -> Result<(), DocumentIoError> {
        let _lock = RECENTS.lock().unwrap_or_else(|e| e.into_inner());
        self.store(&[])
    }
    /// Remove a user-dismissed entry without opening/deleting its file.
    /// Accepts the spelling the entry was recorded under: [`Self::record`]
    /// stores canonical paths, so the argument is canonicalized the same way.
    pub fn remove(&self, path: &Path) -> Result<(), DocumentIoError> {
        let _lock = RECENTS.lock().unwrap_or_else(|e| e.into_inner());
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let mut paths = self.list()?;
        paths.retain(|p| p != path && p != &canonical);
        self.store(&paths)
    }
}
/// The preferences store refused: its displayed text.
fn preferences(error: impl std::fmt::Display) -> DocumentIoError {
    DocumentIoError::new(DocumentIoErrorKind::Preferences, error.to_string())
}
